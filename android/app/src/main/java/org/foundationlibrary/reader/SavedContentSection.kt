@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.ui.semantics.Role
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import android.content.Context
import android.text.format.DateUtils
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.foundationlibrary.reader.rust.RustReaderState
import uniffi.wiki_ffi.ReaderStateException
import uniffi.wiki_ffi.SavedContent
import uniffi.wiki_ffi.SavedPage

/** One shared bookmarks/history store per process. */
object ReaderStateHolder {
    private val lock = Mutex()
    private var state: RustReaderState? = null

    suspend fun get(context: Context): RustReaderState = lock.withLock {
        state ?: RustReaderState.open(context).also { state = it }
    }
}

fun readerStateErrorMessage(error: Throwable): String = when (error) {
    is ReaderStateException.Changed -> "Saved data changed meanwhile. Try again."
    is ReaderStateException.InvalidInput -> "That article cannot be saved."
    is LinkageError -> "Bookmarks and history are not available in this build."
    else -> "Could not read or save bookmarks and history on this device."
}

/**
 * "Saved 26 Nov 2026" for a bookmark with a saved time (Unix seconds); null
 * for one saved before dates were kept, so nothing is shown. The date text
 * comes from [formatDate] (the platform's locale formatter in the app).
 */
fun bookmarkSavedText(savedAtSeconds: Long?, formatDate: (Long) -> String): String? =
    savedAtSeconds?.takeIf { it > 0 }?.let { "Saved ${formatDate(it * 1000)}" }

private fun SavedPage.label(): String =
    title ?: liveTitle ?: "Page $pageId (not in your offline packs)"

/**
 * Settings › History & Saved Content (MOB-004): the history choice,
 * bookmarks and recent history, each opening the article in the reader.
 * Everything is kept on this device only.
 */
@Composable
fun SavedContentSection(
    historyEnabled: Boolean,
    historyPersistenceFailed: Boolean,
    onHistoryChoice: (Boolean) -> Unit,
    onOpen: (ReaderEntry) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var saved by remember { mutableStateOf<SavedContent?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var confirmClear by remember { mutableStateOf(false) }

    LaunchedEffect(reload, historyEnabled) {
        saved = try {
            OfflineLibraryHolder.get(context).savedContent(ReaderStateHolder.get(context))
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = readerStateErrorMessage(error)
            null
        } catch (error: LinkageError) {
            message = readerStateErrorMessage(error)
            null
        }
    }

    fun act(block: suspend (RustReaderState) -> Unit) {
        scope.launch {
            try {
                block(ReaderStateHolder.get(context))
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                message = readerStateErrorMessage(error)
            }
            reload++
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("History & Saved Content", style = MaterialTheme.typography.titleLarge)
        AppCard(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.switchRow(checked = historyEnabled, onCheckedChange = onHistoryChoice)
                    .padding(horizontal = CARD_INSET, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text("Save reading history", modifier = Modifier.weight(1f))
                Switch(checked = historyEnabled, onCheckedChange = null)
            }
        }
        Note(
            if (historyEnabled) {
                "Articles you open are saved in your history on this device, and chats are saved."
            } else {
                "Articles you open are not recorded and chats are not saved. Existing history " +
                    "stays until you clear it."
            },
        )
        if (historyPersistenceFailed) {
            ErrorLine(
                "Could not save this choice. History stays off for this session; an older " +
                    "saved choice may return after restart.",
            )
        }
        message?.let { ErrorLine(it) }

        val content = saved
        GroupHeading("Bookmarks")
        AppCard(modifier = Modifier.fillMaxWidth()) {
            when {
                content == null -> Text("Loading…", modifier = Modifier.padding(CARD_INSET))
                content.bookmarks.isEmpty() -> Note(
                    "No bookmarks. Use Bookmark in the reader's actions to add the open article.",
                    modifier = Modifier.padding(CARD_INSET),
                )
                else -> content.bookmarks.forEachIndexed { index, page ->
                    if (index > 0) HairlineDivider()
                    BookmarkRow(page, onOpen) { act { it.removeBookmark(page.project, page.pageId.toLong()) } }
                }
            }
        }

        GroupHeading("History")
        if (content != null) {
            AppCard(modifier = Modifier.fillMaxWidth()) {
                if (content.history.isEmpty()) {
                    Note(
                        if (historyEnabled) "No articles opened yet." else "No saved history.",
                        modifier = Modifier.padding(CARD_INSET),
                    )
                } else {
                    content.history.forEachIndexed { index, page ->
                        if (index > 0) HairlineDivider()
                        PageRow(page, Modifier.fillMaxWidth(), onOpen)
                    }
                }
            }
            if (content.history.isNotEmpty()) {
                DangerButton(onClick = { confirmClear = true }, icon = Icons.Filled.Delete) { Text("Clear history") }
            }
        }
    }
    if (confirmClear) {
        AppDialog(
            onDismissRequest = { confirmClear = false },
            title = "Clear history?",
            text = "This deletes the list of articles you opened on this device. Bookmarks are kept.",
            confirmButton = {
                DangerButton(icon = Icons.Filled.Delete, onClick = {
                    confirmClear = false
                    act { it.clearHistory() }
                }) { Text("Clear") }
            },
            dismissButton = { PaperButton(onClick = { confirmClear = false }) { Text("Cancel") } },
        )
    }
}

@Composable
internal fun BookmarkRow(page: SavedPage, onOpen: (ReaderEntry) -> Unit, onRemove: () -> Unit) {
    // Remove goes under the title when they do not fit side by side (REM-016.3).
    FlowRow(itemVerticalAlignment = Alignment.CenterVertically) {
        PageRow(page, Modifier.weight(1f), onOpen)
        TextButton(
            onClick = onRemove,
            modifier = Modifier.semantics { contentDescription = "Remove bookmark for ${page.label()}" },
        ) { Text("Remove") }
    }
}

@Composable
private fun PageRow(page: SavedPage, modifier: Modifier, onOpen: (ReaderEntry) -> Unit) {
    val entry = savedPageEntry(page.project, page.pageId.toLong(), page.title, page.liveTitle)
    Column(
        modifier = modifier
            .heightIn(min = 48.dp)
            .clickable(enabled = entry != null, role = Role.Button) { entry?.let(onOpen) }
            .padding(horizontal = CARD_INSET, vertical = 10.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(page.label())
        if (entry?.online == true) {
            Note("Wikipedia online")
        }
        page.visitedAt?.let {
            Note(DateUtils.getRelativeTimeSpanString(it * 1000).toString())
        }
        val context = LocalContext.current
        bookmarkSavedText(page.savedAt) { millis ->
            DateUtils.formatDateTime(
                context,
                millis,
                DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR or DateUtils.FORMAT_ABBREV_MONTH,
            )
        }?.let { Note(it) }
    }
}
