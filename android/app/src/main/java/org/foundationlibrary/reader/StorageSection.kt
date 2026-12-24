@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryPack

/** MOBPACK-004: the words the Storage screen uses, kept apart for unit tests. */
object StorageText {
    fun choiceLine(choice: StorageChoice): String = when {
        !choice.available -> "${choice.name} · not available (inserted? mounted?)"
        else -> "${choice.name} · ${OfflineArticleText.bytes(choice.freeBytes)} free"
    }

    const val CARD_NOTE =
        "On a card, offline data is private to this app but is deleted if the app is uninstalled, " +
            "and is unavailable while the card is out."

    fun unavailable(name: String): String =
        "Your offline data is on $name, which is not available. Insert it to use your packs and " +
            "saved articles again, or start over on phone storage (the data on $name is kept)."

    fun moved(to: String, bytes: Long): String =
        "Moved ${OfflineArticleText.bytes(bytes)} of offline data to $to. Every file was checked."
}

/** Settings › Storage: where packs, saved articles and on-device models live. */
@Composable
fun StorageSection(measure: (java.io.File) -> Long = LibraryLocation::treeBytes) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var choices by remember { mutableStateOf<List<StorageChoice>>(emptyList()) }
    var chosen by remember { mutableStateOf(LibraryLocation.chosenId(context)) }
    var used by remember { mutableStateOf<Long?>(null) }
    var progress by remember { mutableStateOf<Pair<Long, Long>?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var confirm by remember { mutableStateOf<StorageChoice?>(null) }
    var refresh by remember { mutableStateOf(0) }

    // False until the locations have been listed: an empty list is not yet
    // a verdict that there is no card.
    var listed by remember { mutableStateOf(false) }
    var counting by remember { mutableStateOf(false) }

    // The locations are listed at once and the library's size follows. Found
    // on the A54 (2026-12-07): adding up 48,310 files on a card took 11
    // minutes, and until then the screen said no memory card was available.
    LaunchedEffect(refresh) {
        val found = withContext(Dispatchers.IO) { LibraryLocation.choices(context) }
        choices = found
        chosen = LibraryLocation.chosenId(context)
        listed = true
        val current = found.firstOrNull { it.id == chosen }
        used = null
        counting = true
        used = try {
            withContext(Dispatchers.IO) { current?.libraryDir?.takeIf { it.exists() }?.let(measure) }
        } finally {
            counting = false
        }
    }

    fun move(target: StorageChoice) {
        val from = choices.firstOrNull { it.id == chosen } ?: return
        message = null
        progress = 0L to 0L
        scope.launch {
            message = try {
                withContext(Dispatchers.IO) {
                    // Packs that read before the move must read after it. A
                    // pack that failed verification (REM-003) stays failed and
                    // does not stop the move.
                    val readable = runCatching {
                        OfflineLibraryHolder.get(context).listPacks()
                            .filter { it.available }.map { it.digest }.toSet()
                    }.getOrNull()
                    OfflineLibraryHolder.whileClosed {
                        LibraryLocation.move(
                            context, from, target,
                            onProgress = { done, total -> progress = done to total },
                            verifyOpens = { dir ->
                                // The copy must open and list every pack undamaged.
                                kotlinx.coroutines.runBlocking {
                                    RustOfflineLibrary.open(dir).use { library ->
                                        check(packsStillRead(readable, library.listPacks())) {
                                            "A pack was missing after copying; nothing was moved."
                                        }
                                        library.savedArticles()
                                    }
                                }
                            },
                        )
                    }
                }
                StorageText.moved(target.name, progress?.second ?: 0)
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                error.message ?: "The move failed; nothing was moved."
            } finally {
                progress = null
                refresh += 1
            }
        }
    }

    val current = choices.firstOrNull { it.id == chosen }
    val missing = current != null && !current.available
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        ScreenTitle("Storage", summary = null)
        GroupHeading("Where offline data is kept")
        Text(
            "Installed packs, saved articles, their images and on-device AI models are kept together. " +
                "Moving copies everything, checks every file, and only then removes the old copy.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        if (current != null && missing) {
            AttentionCard(hero = true) {
                WarningLine(StorageText.unavailable(current.name))
                AccentButton(
                    modifier = Modifier.fillMaxWidth(),
                    onClick = {
                        scope.launch {
                            withContext(Dispatchers.IO) {
                                OfflineLibraryHolder.whileClosed { LibraryLocation.useInternalWithoutMoving(context) }
                            }
                            message = "Using phone storage. Your data on ${current.name} was not changed."
                            refresh += 1
                        }
                    },
                ) { Text("Start over on phone storage") }
            }
        }
        progress?.let { (done, total) ->
            AttentionCard(hero = true) {
                AttentionTitle(
                    "Copying and checking… ${OfflineArticleText.bytes(done)} of ${OfflineArticleText.bytes(total)}",
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                LinearProgressIndicator(
                    progress = { if (total > 0) done.toFloat() / total else 0f },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
        // One card for the places; its rows touch.
        Column {
            choices.forEachIndexed { index, choice ->
                CardRow(first = index == 0, last = index == choices.lastIndex) {
                    StorageChoiceRow(
                        line = StorageText.choiceLine(choice),
                        canMove = choice.id != chosen && choice.available && current?.available == true &&
                            progress == null,
                        onMove = { confirm = choice },
                        current = choice.id == chosen,
                    )
                    if (choice.id == chosen && choice.available) {
                        val size = used
                        val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                        if (size != null) {
                            Text(
                                "Offline data here: ${OfflineArticleText.bytes(size)}",
                                style = MaterialTheme.typography.bodySmall,
                                color = quiet,
                            )
                        } else if (counting) {
                            Text("Offline data here: counting…", style = MaterialTheme.typography.bodySmall, color = quiet)
                        }
                    }
                }
            }
        }
        if (!listed) {
            Text("Checking storage…")
        } else if (choices.any { it.removable }) {
            Text(
                StorageText.CARD_NOTE,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        } else {
            Text("No memory card is available. Insert one formatted as portable storage to keep offline data on it.")
        }
        message?.let { Text(it, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }
    }

    confirm?.let { target ->
        AlertDialog(
            modifier = Modifier.focusRing(),
            onDismissRequest = { confirm = null },
            title = { Text("Move offline data to ${target.name}?") },
            text = {
                Text(
                    "${used?.let { OfflineArticleText.bytes(it) } ?: "Your offline data"} will be copied " +
                        "and checked, then removed from its current place. Keep the app open until it " +
                        "finishes." + if (target.removable) " ${StorageText.CARD_NOTE}" else "",
                )
            },
            confirmButton = { TextButton(onClick = { confirm = null; move(target) }) { Text("Move") } },
            dismissButton = { TextButton(onClick = { confirm = null }) { Text("Cancel") } },
        )
    }
}

/**
 * REM-003: a library move keeps every pack that was read before it. A pack
 * that already failed verification (or was otherwise not read) stays that
 * way and does not stop the move. With no list from before the move
 * (`readBefore == null`), every copied pack must be read.
 */
internal fun packsStillRead(readBefore: Set<String>?, copied: List<LibraryPack>): Boolean {
    val read = copied.filter { it.available }.map { it.digest }.toSet()
    return readBefore?.let { read.containsAll(it) } ?: copied.all { it.available }
}

/** One place offline data can be kept, and the button that moves it there. */
@Composable
internal fun StorageChoiceRow(line: String, canMove: Boolean, onMove: () -> Unit, current: Boolean = false) {
    // The button goes under the name when they do not fit side by side (REM-016.3).
    FlowRow(
        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            line,
            style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
            modifier = Modifier.weight(1f),
        )
        if (current) CheckStatus("In use")
        if (canMove) {
            TintButton(modifier = Modifier.heightIn(min = 48.dp), onClick = onMove) { Text("Move here") }
        }
    }
}
