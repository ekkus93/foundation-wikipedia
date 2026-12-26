@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfficialPackInfo
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/** The active network for download policy (needs ACCESS_NETWORK_STATE). */
fun currentDownloadNetwork(context: Context): DownloadNetwork {
    val manager = context.getSystemService(ConnectivityManager::class.java)
        ?: return DownloadNetwork.NONE
    val capabilities = manager.getNetworkCapabilities(manager.activeNetwork)
        ?: return DownloadNetwork.NONE
    if (!capabilities.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) {
        return DownloadNetwork.NONE
    }
    return if (manager.isActiveNetworkMetered) DownloadNetwork.METERED else DownloadNetwork.UNMETERED
}

/**
 * Bytes the app could allocate for downloads on the volume holding the
 * offline library (internal storage or the chosen card, MOBPACK-004).
 */
fun allocatableBytes(context: Context): Long = LibraryLocation.freeBytes(context)

internal data class DownloadProgress(val packId: String, val done: Long, val total: Long)

/** The official packs' catalog, settings and download, as the pack manager shows them. */
internal class OfficialPacks(
    val catalog: OfficialCatalogInfo?,
    val busy: Boolean,
    val message: String?,
    val progress: DownloadProgress?,
    val allowMobileData: Boolean,
    val updateCheck: UpdateCheck,
    /** False while another part of the pack manager is at work. */
    val enabled: Boolean,
    val setAllowMobileData: (Boolean) -> Unit,
    val setUpdateCheck: (UpdateCheck) -> Unit,
    val refresh: () -> Unit,
    val download: (OfficialPackInfo) -> Unit,
    val cancel: () -> Unit,
    /**
     * Run the action if the download policy allows, after the disclosure if
     * it is still owed; otherwise give the reason to the first argument.
     */
    val whenAllowed: ((String) -> Unit, () -> Unit) -> Unit,
)

/**
 * MOBPACK-001 official packs in Settings › Wikipedia & Offline Data: after a
 * one-time privacy disclosure, check the signed catalog, then download a pack
 * (resumable, Wi-Fi only unless mobile data is allowed, with a free-space
 * check) and review it as "Verified publisher" before it is installed.
 *
 * This holds the work and its dialogs; [officialPackItems] draws it. Call it
 * outside the pack manager's lazy list, so scrolling never stops a download.
 */
@Composable
internal fun rememberOfficialPacks(
    library: RustOfflineLibrary,
    enabled: Boolean,
    onInstalled: suspend () -> Unit,
    volumeRequest: String? = null,
    onVolumeRequestConsumed: () -> Unit = {},
    onCatalogChanged: () -> Unit = {},
    /** The stored pack list is read again when this changes (an Update all moved on). */
    reload: Any? = null,
): OfficialPacks {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val prefs = remember {
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    }
    var disclosureAccepted by remember {
        mutableStateOf(
            OfficialPackPreference.disclosureAccepted(
                prefs.getString(OfficialPackPreference.DISCLOSURE_KEY, null),
            ),
        )
    }
    var allowMobileData by remember {
        mutableStateOf(
            OfficialPackPreference.mobileDataAllowed(
                prefs.getString(OfficialPackPreference.MOBILE_DATA_KEY, null),
            ),
        )
    }
    var updateCheck by remember {
        mutableStateOf(
            PackUpdatePreference.decode(prefs.getString(PackUpdatePreference.CHECK_KEY, null)),
        )
    }
    var catalog by remember { mutableStateOf<OfficialCatalogInfo?>(null) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    var progress by remember { mutableStateOf<DownloadProgress?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    var askDisclosure by remember { mutableStateOf<(() -> Unit)?>(null) }
    var pendingReview by remember { mutableStateOf<PackReview?>(null) }
    var decision by remember { mutableStateOf<CompletableDeferred<Boolean>?>(null) }

    LaunchedEffect(library, reload) {
        catalog = try {
            library.officialCatalog()
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = packErrorMessage(error)
            null
        }
    }

    /** Run [action] only if policy allows, asking for the disclosure first. */
    fun gated(
        pack: OfficialPackInfo?,
        blocked: (String) -> Unit = { message = it },
        action: () -> Unit,
    ) {
        val gate = officialDownloadGate(
            disclosureAccepted = disclosureAccepted,
            workingOffline = ReaderOfflinePreference.decode(
                prefs.getString(ReaderOfflinePreference.KEY, null),
            ),
            network = currentDownloadNetwork(context),
            allowMobileData = allowMobileData,
            neededBytes = pack?.requiredFreeBytes?.toLong(),
            availableBytes = pack?.let { allocatableBytes(context) },
        )
        when (gate) {
            DownloadGate.Allowed -> action()
            DownloadGate.NeedsDisclosure -> askDisclosure = { gated(pack, blocked, action) }
            else -> downloadGateMessage(gate)?.let(blocked)
        }
    }

    fun refreshCatalog() = gated(null) {
        job = scope.launch {
            busy = true
            message = "Checking for official packs…"
            message = try {
                catalog = library.refreshOfficialCatalog(context)
                prefs.edit()
                    .putLong(PackUpdatePreference.LAST_CHECK_KEY, System.currentTimeMillis())
                    .apply()
                val count = catalog?.packs?.size ?: 0
                val updates = catalog?.packs?.count { it.updatesVersion != null } ?: 0
                when {
                    count == 0 -> "No official packs are available yet."
                    updates > 0 -> packUpdatesFoundMessage(updates)
                    else -> null
                }
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                packErrorMessage(error)
            } finally {
                busy = false
                job = null
            }
        }
    }

    fun download(pack: OfficialPackInfo) = gated(pack) {
        job = scope.launch {
            busy = true
            message = null
            progress = DownloadProgress(
                pack.packId,
                pack.downloadedBytes.toLong(),
                pack.downloadBytes.toLong(),
            )
            message = try {
                val review: suspend (PackReview) -> Boolean = { review ->
                    val answer = CompletableDeferred<Boolean>()
                    decision = answer
                    pendingReview = review
                    answer.await()
                }
                val onProgress = { done: Long, total: Long ->
                    progress = DownloadProgress(pack.packId, done, total)
                }
                // With the image volumes it needs; an update replaces the
                // installed version once the new one is in place.
                library.downloadOfficialPack(context, pack.packId, onProgress, review)
                onInstalled()
                val previous = pack.updatesVersion
                if (previous != null) {
                    packUpdatedMessage(pack.title, previous, pack.version)
                } else {
                    "Installed ${pack.title}. Its articles are now in offline search."
                }
            } catch (error: kotlinx.coroutines.CancellationException) {
                "Download paused. Choose Resume to continue."
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                // Rust stops a running download when the switch is turned on.
                if (error is LibraryException.Cancelled && packDownloadGate(context) == DownloadGate.WorkingOffline) {
                    "Download paused: Work offline is on. Turn it off and choose Resume to continue."
                } else {
                    packErrorMessage(error)
                }
            } finally {
                pendingReview = null
                decision = null
                progress = null
                busy = false
                job = null
                catalog = runCatching { library.officialCatalog() }.getOrNull() ?: catalog
            }
        }
    }

    // REM-014: "Download X (official)" in an installed pack's row asks for one
    // image volume by its catalog pack ID; it takes the same gate, review and
    // progress as any official download.
    LaunchedEffect(volumeRequest, catalog) {
        val id = volumeRequest ?: return@LaunchedEffect
        val entry = catalog?.packs?.firstOrNull { it.packId == id } ?: return@LaunchedEffect
        onVolumeRequestConsumed()
        if (busy) {
            message = ImageAvailabilityText.VOLUME_DOWNLOAD_BUSY_MESSAGE
        } else {
            download(entry)
        }
    }
    LaunchedEffect(catalog) { onCatalogChanged() }

    askDisclosure?.let { proceed ->
        AppDialog(
            onDismissRequest = { askDisclosure = null },
            title = "Download from GitHub?",
            text = OFFICIAL_PACK_DISCLOSURE,
            confirmButton = {
                InkButton(onClick = {
                    askDisclosure = null
                    val saved = prefs.edit()
                        .putString(
                            OfficialPackPreference.DISCLOSURE_KEY,
                            OfficialPackPreference.encodeDisclosure(),
                        )
                        .commit()
                    if (saved) {
                        disclosureAccepted = true
                        proceed()
                    } else {
                        message = "Storage error. Check free space and try again."
                    }
                }) { Text("Continue") }
            },
            dismissButton = {
                PaperButton(onClick = { askDisclosure = null }) { Text("Not now") }
            },
        )
    }
    pendingReview?.let { review ->
        PackReviewDialog(review) { approved ->
            // The question goes once answered; the download's card, which
            // the dialog would hide, shows the rest.
            pendingReview = null
            decision?.complete(approved)
        }
    }
    return OfficialPacks(
        catalog = catalog,
        busy = busy,
        message = message,
        progress = progress,
        allowMobileData = allowMobileData,
        updateCheck = updateCheck,
        enabled = enabled,
        setAllowMobileData = { allowed ->
            if (prefs.edit()
                    .putString(
                        OfficialPackPreference.MOBILE_DATA_KEY,
                        OfficialPackPreference.encodeMobileData(allowed),
                    )
                    .commit()
            ) {
                allowMobileData = allowed
            }
        },
        setUpdateCheck = { option ->
            if (prefs.edit()
                    .putString(PackUpdatePreference.CHECK_KEY, PackUpdatePreference.encode(option))
                    .commit()
            ) {
                updateCheck = option
            }
        },
        refresh = { refreshCatalog() },
        download = { download(it) },
        cancel = { job?.cancel() },
        whenAllowed = { blocked, action -> gated(null, blocked, action) },
    )
}

/** The article packs of the catalog; image volumes come with the packs that use them. */
internal fun articlePacks(catalog: OfficialCatalogInfo?): List<OfficialPackInfo> =
    catalog?.packs.orEmpty().filter { it.kind == PackKind.ARTICLES }

/** The article packs that are a newer version of an installed one. */
internal fun packUpdates(catalog: OfficialCatalogInfo?): List<OfficialPackInfo> =
    articlePacks(catalog).filter { !it.installed && it.updatesVersion != null }

/** What is still to download for [updates]. */
internal fun updateBytes(updates: List<OfficialPackInfo>): Long =
    updates.sumOf { (it.downloadBytes.toLong() - it.downloadedBytes.toLong()).coerceAtLeast(0) }

/** The "Official packs" part of the pack manager's list. */
internal fun LazyListScope.officialPackItems(official: OfficialPacks, updatesOnly: Boolean) {
    item(key = "official-head") {
        Column(
            Modifier.padding(top = 24.dp, bottom = 10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            GroupHeading("Official packs", Modifier.semantics { heading() })
            Text(
                "Packs published by the project, checked against the publisher's signature " +
                    "before they are installed. Its signature and every file are checked after " +
                    "download, before anything is installed.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    if (!updatesOnly) {
        item(key = "official-mobile-data") {
            CardRow(first = true, last = false) {
                Row(
                    modifier = Modifier.switchRow(
                        checked = official.allowMobileData,
                        onCheckedChange = official.setAllowMobileData,
                    ),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("Download over mobile data", modifier = Modifier.weight(1f))
                    Switch(
                        checked = official.allowMobileData,
                        onCheckedChange = null,
                        colors = appSwitchColors(),
                    )
                }
            }
        }
        item(key = "official-update-check") {
            CardRow(first = false, last = true) {
                Text("Check for pack updates automatically", style = MaterialTheme.typography.bodyMedium)
                Text(
                    "Only the signed pack list is checked, over an allowed network. Updates are " +
                        "never installed without you. While an update downloads and is checked, " +
                        "the installed version stays usable; it is removed only once the new one " +
                        "is in place, and stays if the update fails.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Column {
                    for (option in UpdateCheck.entries) {
                        Row(
                            modifier = Modifier.choiceRow(selected = official.updateCheck == option) {
                                official.setUpdateCheck(option)
                            },
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(
                                selected = official.updateCheck == option,
                                onClick = null,
                                colors = appRadioColors(),
                            )
                            Text(option.label, modifier = Modifier.padding(start = 8.dp))
                        }
                    }
                }
            }
        }
    }
    val current = official.catalog
    item(key = "official-check") {
        Column(Modifier.padding(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            PaperButton(
                onClick = official.refresh,
                enabled = official.enabled && !official.busy,
                modifier = Modifier.fillMaxWidth(),
            ) { Text("Check for official packs") }
            official.message?.let { ErrorText(it, style = MaterialTheme.typography.bodyMedium) }
            Text(
                if (current == null) {
                    "No official pack list yet."
                } else {
                    "Pack list from ${current.publisher}, published ${current.generated}."
                },
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    val packs = if (updatesOnly) packUpdates(current) else articlePacks(current)
    if (updatesOnly && packs.isEmpty()) {
        item(key = "official-no-updates") {
            Text("The pack list shows no updates.", style = MaterialTheme.typography.bodyMedium)
        }
    }
    itemsIndexed(packs, key = { _, pack -> "official-${pack.packId}" }) { index, pack ->
        CardRow(first = index == 0, last = index == packs.lastIndex) {
            OfficialPackRow(
                pack,
                enabled = official.enabled && !official.busy,
                progress = official.progress?.takeIf { it.packId == pack.packId },
            ) { official.download(pack) }
        }
    }
}

/** One pack of the catalog: its name and details, and what can be done with it. */
@Composable
internal fun OfficialPackRow(
    pack: OfficialPackInfo,
    enabled: Boolean,
    /** Set while this pack is downloading; the card at the top can cancel it. */
    progress: DownloadProgress? = null,
    onDownload: () -> Unit,
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    FlowRow(
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        // Wide enough that a long name is not squeezed beside the button: the
        // button takes the line below when both do not fit.
        Column(Modifier.weight(1f).widthIn(min = 180.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(pack.title, style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold))
            Text(
                "${pack.project} · snapshot ${pack.snapshot} · version ${pack.version} · " +
                    formatStorage((if (pack.installed) pack.bytes else pack.downloadBytes).toLong()) +
                    if (!pack.installed && pack.downloadBytes > pack.bytes) {
                        " with the images it uses"
                    } else {
                        ""
                    },
                style = MaterialTheme.typography.bodySmall,
                color = quiet,
            )
        }
        if (pack.installed) {
            CheckStatus("Installed")
        } else if (progress != null) {
            Text("Downloading…", style = MaterialTheme.typography.labelMedium, color = quiet)
        } else {
            TintButton(enabled = enabled, onClick = onDownload) {
                Text(
                    when {
                        pack.downloadedBytes > 0u -> "Resume download"
                        pack.updatesVersion != null -> "Update"
                        else -> "Download"
                    },
                )
            }
        }
    }
    progress?.let {
        ThinProgress(if (it.total > 0) it.done.toFloat() / it.total else 0f)
    }
    if (!pack.installed) {
        pack.updatesVersion?.let { previous ->
            Text(
                "Update for your installed version $previous. The new version replaces it once " +
                    "it is installed and verified.",
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        PackTrustBadge(PackTrust.NOT_YET_CHECKED, showDescription = false)
        if (pack.downloadedBytes > 0u) {
            Text(
                "Partly downloaded: ${formatStorage(pack.downloadedBytes.toLong())} of " +
                    "${formatStorage(pack.downloadBytes.toLong())}.",
                style = MaterialTheme.typography.bodySmall,
                color = quiet,
            )
        }
        Text(
            "Needs ${formatStorage(pack.requiredFreeBytes.toLong())} of free space.",
            style = MaterialTheme.typography.bodySmall,
            color = quiet,
        )
    }
}

/** A download's bar and plain numbers, and the way to stop it. */
@Composable
internal fun DownloadStatus(progress: DownloadProgress, hero: Boolean, onCancel: () -> Unit) {
    val fraction = if (progress.total > 0) progress.done.toFloat() / progress.total else 0f
    val text = "Downloading ${progress.packId}: ${formatStorage(progress.done)} of " +
        formatStorage(progress.total)
    AttentionTitle(text)
    ThinProgress(fraction, Modifier.semantics { contentDescription = text })
    SecondaryAction(hero, onClick = onCancel, icon = AppIcons.Stop) { Text("Cancel download") }
}
