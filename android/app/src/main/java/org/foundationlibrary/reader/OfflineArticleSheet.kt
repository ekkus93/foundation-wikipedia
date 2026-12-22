package org.foundationlibrary.reader

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.wiki_ffi.ArticleOfflineStatus
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OfflineAvailability
import uniffi.wiki_ffi.SaveOutcome
import uniffi.wiki_ffi.SavedArticleInfo

/** UX-004: the words the Offline sheet uses, kept apart for unit tests. */
object OfflineArticleText {
    /** Bytes as people read them: "812 bytes", "4.2 KB", "1.5 MB". */
    fun bytes(count: Long): String {
        if (count < 1000) return if (count == 1L) "1 byte" else "$count bytes"
        val units = listOf("KB", "MB", "GB", "TB")
        var value = count / 1000.0
        var unit = 0
        while (value >= 1000 && unit < units.size - 1) {
            value /= 1000
            unit += 1
        }
        val shown = if (value < 10) String.format(java.util.Locale.ROOT, "%.1f", value)
        else Math.round(value).toString()
        return "$shown ${units[unit]}"
    }

    fun summary(saved: SavedArticleInfo): String {
        val images = if (saved.images == 1uL) "1 image" else "${saved.images} images"
        return "${bytes(saved.totalBytes.toLong())} with $images · revision ${saved.revisionId}"
    }

    /** The save button's label, or null when the pack manages the article. */
    fun saveLabel(status: ArticleOfflineStatus): String? = when {
        status.availability == OfflineAvailability.PACK_OWNED && status.saved == null -> null
        status.saved == null -> "Save offline"
        else -> "Update saved copy"
    }

    fun saved(outcome: SaveOutcome): String {
        val verb = if (outcome.replacedRevision == null) "Saved" else "Updated"
        val shared = if (outcome.sharedImageBytes > 0uL) {
            " ${bytes(outcome.sharedImageBytes.toLong())} of images were already stored and not saved twice."
        } else {
            ""
        }
        return "$verb offline: ${summary(outcome.saved)}.$shared"
    }

    fun saveError(error: Throwable): String = when (error) {
        is LibraryException.Network ->
            "Could not download the article and its images. Check the connection and try again. Nothing was saved."
        is LibraryException.Cancelled -> "Save cancelled. Nothing was saved."
        is LibraryException.MediaInvalid ->
            "An image of this article failed verification, so the article was not saved."
        is LibraryException.ArticleTooComplex ->
            "This article is too large or too deeply nested to display safely, so it was not saved."
        is LibraryException.VerificationFailed ->
            "Wikipedia's reply could not be verified, so the article was not saved."
        is LibraryException.Storage -> "Storage error. Check free space and try again. Nothing was saved."
        else -> "This article cannot be saved."
    }

    const val WORK_OFFLINE_BLOCKS_SAVE = "Turn off Work offline to download it."
    const val REMOVED = "Saved copy removed. Images an installed pack uses were kept."
}

/**
 * UX-004: where the shown article is available offline, saving it with all
 * its images (measured size and progress), removing the saved copy, and the
 * Work offline switch.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OfflineArticleSheet(
    page: ShownPage,
    workOffline: Boolean,
    onWorkOffline: (Boolean) -> Unit,
    onManagePacks: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var status by remember(page) { mutableStateOf<ArticleOfflineStatus?>(null) }
    var message by remember(page) { mutableStateOf<String?>(null) }
    var saving by remember { mutableStateOf<Job?>(null) }
    var downloaded by remember { mutableStateOf(0L) }
    var refresh by remember { mutableStateOf(0) }

    LaunchedEffect(page, refresh) {
        status = try {
            OfflineLibraryHolder.get(context).offlineStatus(page.project, page.pageId)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = "Offline status unavailable."
            null
        }
    }

    ModalBottomSheet(onDismissRequest = { if (saving == null) onDismiss() }) {
        OfflineSheetContent(
            title = page.title,
            status = status,
            message = message,
            saving = saving != null,
            downloaded = downloaded,
            workOffline = workOffline,
            onWorkOffline = onWorkOffline,
            onSave = {
                downloaded = 0
                message = null
                saving = scope.launch {
                    message = try {
                        val outcome = OfflineLibraryHolder.get(context).saveArticleOffline(
                            context.applicationContext, page.project, page.pageId,
                        ) { done -> downloaded = done }
                        if (outcome == null) "This article no longer exists on Wikipedia."
                        else OfflineArticleText.saved(outcome)
                    } catch (error: kotlinx.coroutines.CancellationException) {
                        "Save cancelled. Nothing was saved."
                    } catch (error: Exception) {
                        error.rethrowIfCancelled()
                        OfflineArticleText.saveError(error)
                    } finally {
                        saving = null
                        refresh += 1
                    }
                }
            },
            onRemove = {
                scope.launch {
                    message = try {
                        if (OfflineLibraryHolder.get(context).removeSavedArticle(page.project, page.pageId)) {
                            OfflineArticleText.REMOVED
                        } else {
                            "This article was not saved."
                        }
                    } catch (error: Exception) {
                        error.rethrowIfCancelled()
                        "The saved copy could not be removed."
                    }
                    refresh += 1
                }
            },
            onCancel = { saving?.cancel() },
            onManagePacks = onManagePacks,
        )
    }
}

/** What the Offline sheet shows. */
@Composable
internal fun OfflineSheetContent(
    title: String,
    status: ArticleOfflineStatus?,
    message: String?,
    saving: Boolean,
    downloaded: Long,
    workOffline: Boolean,
    onWorkOffline: (Boolean) -> Unit,
    onSave: () -> Unit,
    onRemove: () -> Unit,
    onCancel: () -> Unit,
    onManagePacks: () -> Unit,
) {
    Column(
        // Scrolls: with large text or sideways the sheet is taller than the screen.
        modifier = Modifier.fillMaxWidth().verticalScroll(rememberScrollState())
            .padding(horizontal = 24.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("Offline", style = MaterialTheme.typography.titleLarge, modifier = Modifier.semantics { heading() })
        Text(title, style = MaterialTheme.typography.titleMedium)
        val shown = status
        if (shown == null && message == null) Text("Checking…")
        if (shown != null) {
            Column(
                modifier = Modifier.semantics(mergeDescendants = true) {
                    stateDescription = shown.label
                },
            ) {
                Text(shown.label, style = MaterialTheme.typography.titleSmall)
                Text(shown.description, style = MaterialTheme.typography.bodyMedium)
                shown.saved?.let { Text("Saved copy: ${OfflineArticleText.summary(it)}") }
            }
        }
        if (saving) {
            LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    "Downloading the article and its images… ${OfflineArticleText.bytes(downloaded)} so far.",
                    modifier = Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                )
                TextButton(onClick = onCancel) { Text("Cancel") }
            }
        }
        message?.let {
            Text(it, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        }
        if (shown != null && !saving) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OfflineArticleText.saveLabel(shown)?.let { label ->
                    InkButton(
                        enabled = !workOffline,
                        modifier = Modifier.heightIn(min = 48.dp),
                        onClick = onSave,
                    ) { Text(label) }
                }
                if (shown.saved != null) {
                    PaperButton(
                        modifier = Modifier.heightIn(min = 48.dp),
                        onClick = onRemove,
                    ) { Text("Remove saved copy") }
                }
                LinkButton(onClick = onManagePacks) {
                    Text("Manage packs")
                }
            }
            if (workOffline && OfflineArticleText.saveLabel(shown) != null) {
                Text(OfflineArticleText.WORK_OFFLINE_BLOCKS_SAVE, style = MaterialTheme.typography.bodySmall)
            }
        }
        Row(
            modifier = Modifier.switchRow(
                checked = workOffline,
                enabled = !saving,
                onCheckedChange = onWorkOffline,
            ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Work offline (no network)", modifier = Modifier.weight(1f))
            Switch(checked = workOffline, enabled = !saving, onCheckedChange = null)
        }
    }
}
