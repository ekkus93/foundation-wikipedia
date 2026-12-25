@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material.icons.filled.Delete
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.foundationlibrary.reader.rust.RustOnDeviceModels
import uniffi.wiki_ffi.ModelTaskPhase
import uniffi.wiki_ffi.OnDeviceModelException
import uniffi.wiki_ffi.OnDeviceModelInfo
import uniffi.wiki_ffi.OnDeviceModelState
import uniffi.wiki_ffi.OnDeviceProblem

/** One set of on-device models per process. */
object OnDeviceModelsHolder {
    private val lock = Mutex()
    private var models: RustOnDeviceModels? = null

    suspend fun get(context: Context): RustOnDeviceModels = lock.withLock {
        models ?: RustOnDeviceModels.open(context).also { models = it }
    }

    /** Drop the handle so the next [get] opens at the library's new place. */
    suspend fun forget() = lock.withLock { models = null }
}

/** Persisted acceptance of the model download disclosure (off until accepted). */
internal object OnDeviceModelPreference {
    const val FILE = "foundation_on_device_model"
    const val DISCLOSURE_KEY = "download_disclosure"
    private const val ACCEPTED = "v1:accepted"

    fun disclosureAccepted(value: String?): Boolean = value == ACCEPTED
    fun encodeDisclosure(): String = ACCEPTED
}

/** Shown before the first model download (spec §15, §21; ADR 0011). */
const val ON_DEVICE_MODEL_DISCLOSURE =
    "On-device models are downloaded from Hugging Face (huggingface.co and hf.co). " +
        "Hugging Face sees your IP address and which file you download. Nothing else about " +
        "you or your reading is sent. The file is checked against a fingerprint built into " +
        "the app before it is used. Once installed, questions and article passages stay on " +
        "this phone: the model needs no network."

/** Why a model cannot run on this phone, in plain words. */
fun onDeviceProblemText(problem: OnDeviceProblem): String = when (problem) {
    is OnDeviceProblem.NotArm64 -> "This phone's processor type is not supported."
    is OnDeviceProblem.NoDotProduct ->
        "This phone's processor lacks the instructions that make answers fast enough " +
            "(ARMv8.2 dot product); answers would take minutes."
    is OnDeviceProblem.TooLittleMemory ->
        "This model needs a phone with at least ${ramClass(problem.neededBytes.toLong())} of memory."
    is OnDeviceProblem.TooLittleFreeMemory ->
        "Too little memory is free right now (needs ${formatStorage(problem.neededBytes.toLong())}). " +
            "Close other apps and try again."
    is OnDeviceProblem.TooLittleStorage ->
        "Not enough free storage: this needs ${formatStorage(problem.neededBytes.toLong())}."
    is OnDeviceProblem.TooHot -> "The phone is too hot right now. Try again once it has cooled down."
}

/** The RAM a phone is sold with for a threshold Android reports (ADR 0011). */
private fun ramClass(reportedBytes: Long): String {
    val gib = reportedBytes / (1L shl 30)
    return when {
        gib >= 7 -> "8 GB"
        gib >= 5 -> "6 GB"
        else -> formatStorage(reportedBytes)
    }
}

/** User-facing text for a failed model task. */
fun onDeviceModelErrorMessage(error: Throwable): String = when (error) {
    is OnDeviceModelException.Unqualified -> error.problems.joinToString(" ") { onDeviceProblemText(it) }
    is OnDeviceModelException.Network ->
        "The download stopped. What arrived is kept; try again to continue."
    is OnDeviceModelException.Cancelled -> "Stopped. What arrived is kept for later."
    is OnDeviceModelException.VerificationFailed ->
        "The downloaded file did not match the model's fingerprint, so it was deleted."
    is OnDeviceModelException.NotInstalled -> "The model is not installed."
    is OnDeviceModelException.LoadFailed -> "The model could not be started."
    is OnDeviceModelException.Storage -> "The model could not be saved on this phone."
    is OnDeviceModelException.NotReady -> "Secure connections are not available on this device yet."
    is OnDeviceModelException.InvalidInput -> "This model is not offered by the app."
    is LinkageError -> "On-device models are not available in this build."
    else -> "Something went wrong with the on-device model."
}

/** A short status line for a model. */
fun onDeviceModelStatus(model: OnDeviceModelInfo): String = when (val state = model.state) {
    is OnDeviceModelState.NotDownloaded -> "Not downloaded · ${formatStorage(model.bytes.toLong())}"
    is OnDeviceModelState.Partial ->
        "Partly downloaded: ${formatStorage(state.downloadedBytes.toLong())} of " +
            formatStorage(model.bytes.toLong())
    is OnDeviceModelState.Installed ->
        if (model.selected) "Installed · used for chat" else "Installed · ${formatStorage(model.bytes.toLong())}"
    is OnDeviceModelState.NeedsCheck -> "Changed since it was checked: verify or remove it"
}

private data class TaskProgress(val id: String, val phase: ModelTaskPhase, val done: Long, val total: Long)

/**
 * LOCAL-002 on-device models in Settings › AI Assistant. Each model the app
 * offers is listed with its size, licence and whether this phone qualifies.
 * Downloading is opt-in (after a one-time disclosure), Wi-Fi only unless
 * mobile data is allowed for downloads, resumable, and installs only after
 * the file's fingerprint matched. An installed model can be chosen for chat,
 * verified again, or removed. Chat with it never uses the network.
 */
@Composable
fun OnDeviceModelSection() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val prefs = remember { context.getSharedPreferences(OnDeviceModelPreference.FILE, Context.MODE_PRIVATE) }
    val offlinePrefs = remember {
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    }
    var models by remember { mutableStateOf<RustOnDeviceModels?>(null) }
    var listed by remember { mutableStateOf<List<OnDeviceModelInfo>?>(null) }
    var unavailable by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    var progress by remember { mutableStateOf<TaskProgress?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    var askDisclosure by remember { mutableStateOf<(() -> Unit)?>(null) }
    var confirmRemove by remember { mutableStateOf<OnDeviceModelInfo?>(null) }

    suspend fun refresh(handle: RustOnDeviceModels) {
        listed = handle.list()
    }

    LaunchedEffect(Unit) {
        try {
            val handle = OnDeviceModelsHolder.get(context)
            models = handle
            refresh(handle)
        } catch (error: LinkageError) {
            unavailable = true
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = onDeviceModelErrorMessage(error)
        }
    }

    fun task(model: OnDeviceModelInfo, work: suspend (RustOnDeviceModels) -> String?) {
        val handle = models ?: return
        job = scope.launch {
            message = null
            try {
                message = work(handle)
            } catch (error: CancellationException) {
                message = onDeviceModelErrorMessage(OnDeviceModelException.Cancelled())
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                message = onDeviceModelErrorMessage(error)
            } finally {
                progress = null
                job = null
                // Also after Stop: the coroutine is cancelled, but the list
                // must show what is now on disk (a partial download to resume).
                try {
                    withContext(NonCancellable) { refresh(handle) }
                } catch (ignored: Exception) {
                    ignored.rethrowIfCancelled()
                }
            }
        }
    }

    fun download(model: OnDeviceModelInfo) {
        val gate = officialDownloadGate(
            disclosureAccepted = OnDeviceModelPreference.disclosureAccepted(
                prefs.getString(OnDeviceModelPreference.DISCLOSURE_KEY, null),
            ),
            workingOffline = ReaderOfflinePreference.decode(
                offlinePrefs.getString(ReaderOfflinePreference.KEY, null),
            ),
            network = currentDownloadNetwork(context),
            allowMobileData = OfficialPackPreference.mobileDataAllowed(
                offlinePrefs.getString(OfficialPackPreference.MOBILE_DATA_KEY, null),
            ),
        )
        when (gate) {
            DownloadGate.Allowed -> {
                progress = TaskProgress(model.id, ModelTaskPhase.DOWNLOADING, 0, model.bytes.toLong())
                task(model) { handle ->
                handle.download(model.id) { phase, done, total ->
                    progress = TaskProgress(model.id, phase, done, total)
                }
                    if (handle.selected() == null) handle.select(model.id)
                    "${model.name} is installed and will be used for chat on this device."
                }
            }
            DownloadGate.NeedsDisclosure -> askDisclosure = { download(model) }
            DownloadGate.WorkingOffline ->
                message = "Offline mode is on. Go online to download models."
            else -> message = downloadGateMessage(gate)
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        GroupHeading("On-device model")
        Note(
            "A small model you download once and run on this phone. Questions and article " +
                "passages never leave the phone, and it works with no connection. Answers are " +
                "slower and simpler than a computer's or a hosted model's.",
        )
        if (unavailable) {
            Text("On-device models are not available in this build.")
            return@Column
        }
        val all = listed
        if (all == null) {
            Text("Checking this phone…")
            return@Column
        }
        AppCard(modifier = Modifier.fillMaxWidth()) {
            all.forEachIndexed { index, model ->
                if (index > 0) HairlineDivider()
                val running = progress?.takeIf { it.id == model.id }
                val installed = model.state is OnDeviceModelState.Installed
                Column(
                    modifier = Modifier.fillMaxWidth()
                        .semantics { contentDescription = "On-device model ${model.name}" }
                        .padding(CARD_INSET),
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        model.name + if (model.recommended) " (recommended)" else " (better answers, slower)",
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        if (installed) {
                            Icon(
                                Icons.Filled.Check,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onTertiaryContainer,
                                modifier = Modifier.size(18.dp),
                            )
                        }
                        Note(onDeviceModelStatus(model))
                    }
                    Note("Licence ${model.license}. From ${model.source}.")
                    val problems = model.downloadProblems
                    if (problems.isNotEmpty() && !installed) {
                        for (problem in problems) ErrorLine(onDeviceProblemText(problem))
                    }
                    if (running != null) {
                        val fraction = if (running.total > 0) running.done.toFloat() / running.total else 0f
                        Note(
                            (if (running.phase == ModelTaskPhase.VERIFYING) "Checking " else "Downloading ") +
                                "${formatStorage(running.done)} of ${formatStorage(running.total)}",
                        )
                        ThinProgress(fraction)
                        PaperButton(onClick = { job?.cancel() }, icon = AppIcons.Stop) { Text("Stop") }
                    } else FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        val idle = job == null
                        when (model.state) {
                            is OnDeviceModelState.NotDownloaded, is OnDeviceModelState.Partial -> TintButton(
                                enabled = idle && problems.isEmpty(),
                                onClick = { download(model) },
                                icon = AppIcons.Download,
                            ) {
                                Text(if (model.state is OnDeviceModelState.Partial) "Resume download" else "Download")
                            }
                            is OnDeviceModelState.Installed -> if (model.selected) {
                                PaperButton(enabled = idle, onClick = {
                                    task(model) { it.select(null); "On-device chat is off. The model stays installed." }
                                }) { Text("Don't use") }
                            } else {
                                TintButton(enabled = idle, icon = Icons.Filled.Check, onClick = {
                                    task(model) { it.select(model.id); "${model.name} will be used for chat on this device." }
                                }) { Text("Use for chat") }
                            }
                            is OnDeviceModelState.NeedsCheck -> TintButton(enabled = idle, onClick = {
                                task(model) { handle ->
                                    val ok = handle.verify(model.id) { phase, done, total ->
                                        progress = TaskProgress(model.id, phase, done, total)
                                    }
                                    if (ok) "${model.name} checked: it is unchanged." else
                                        "${model.name} no longer matched its fingerprint and was removed."
                                }
                            }) { Text("Verify") }
                        }
                        if (model.state !is OnDeviceModelState.NotDownloaded) {
                            DangerButton(enabled = idle, icon = Icons.Filled.Delete, onClick = { confirmRemove = model }) {
                                Text("Remove")
                            }
                        }
                    }
                }
            }
        }
        message?.let {
            Text(it, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        }
    }

    askDisclosure?.let { proceed ->
        AppDialog(
            onDismissRequest = { askDisclosure = null },
            title = "Download from Hugging Face?",
            text = ON_DEVICE_MODEL_DISCLOSURE,
            confirmButton = {
                InkButton(onClick = {
                    prefs.edit().putString(
                        OnDeviceModelPreference.DISCLOSURE_KEY,
                        OnDeviceModelPreference.encodeDisclosure(),
                    ).apply()
                    askDisclosure = null
                    proceed()
                }) { Text("Continue") }
            },
            dismissButton = { PaperButton(onClick = { askDisclosure = null }) { Text("Cancel") } },
        )
    }
    confirmRemove?.let { model ->
        AppDialog(
            onDismissRequest = { confirmRemove = null },
            title = "Remove this model?",
            name = model.name,
            text = "This frees ${formatStorage(model.bytes.toLong())}. Chat on this device stops " +
                "until a model is downloaded again.",
            confirmButton = {
                DangerButton(icon = Icons.Filled.Delete, onClick = {
                    confirmRemove = null
                    task(model) { it.remove(model.id); "${model.name} was removed." }
                }) { Text("Remove") }
            },
            dismissButton = { PaperButton(onClick = { confirmRemove = null }) { Text("Cancel") } },
        )
    }
}
