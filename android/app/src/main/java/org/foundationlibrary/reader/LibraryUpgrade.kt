package org.foundationlibrary.reader

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.wiki_ffi.LibraryException

/**
 * REM-021.4: an older library being upgraded as it opens, or one that could
 * not be for lack of space. Either way its packs are there and unchanged, and
 * the screens must not show it as empty.
 */
sealed interface LibraryUpgrade {
    /** [total] is 0 while the work is still being counted. */
    data class Running(val done: Long, val total: Long) : LibraryUpgrade {
        val percent: Int? get() = if (total <= 0) null else (done * 100 / total).toInt().coerceIn(0, 100)
    }

    data class NoRoom(val neededBytes: Long, val freeBytes: Long) : LibraryUpgrade
}

/**
 * The one opening of the library. It runs in [scope], not in the caller's
 * coroutine: an upgrade takes many minutes, during which the activity can be
 * recreated. A caller that gives up neither stops the opening nor loses its
 * result, and every caller gets the same one. A failed opening is tried again
 * by the next [get]; [onRecovered] runs when one succeeds after a failure.
 */
class SharedOpening<T : Any>(
    private val scope: CoroutineScope,
    private val onRecovered: () -> Unit = {},
) {
    private val lock = Mutex()
    private var pending: Deferred<T>? = null

    @Volatile private var failed = false

    private val state = MutableStateFlow<LibraryUpgrade?>(null)

    /** Null unless an upgrade is running or was refused for lack of space. */
    val upgrade: StateFlow<LibraryUpgrade?> = state.asStateFlow()

    /** [open] is given the function to report an upgrade's progress to. */
    suspend fun get(open: suspend (report: (Long, Long) -> Unit) -> T): T {
        val opening = lock.withLock {
            // A failed Deferred counts as cancelled.
            pending?.takeUnless { it.isCancelled }
                ?: scope.async { attempt(open) }.also { pending = it }
        }
        return opening.await()
    }

    private suspend fun attempt(open: suspend ((Long, Long) -> Unit) -> T): T {
        state.value = null
        val opened = try {
            open { done, total -> state.value = LibraryUpgrade.Running(done, total) }
        } catch (error: Throwable) {
            error.rethrowIfCancelled()
            state.value = (error as? LibraryException.NoRoomToUpgrade)?.let {
                LibraryUpgrade.NoRoom(it.neededBytes.toLong(), it.freeBytes.toLong())
            }
            failed = true
            throw error
        }
        state.value = null
        if (failed) {
            failed = false
            onRecovered()
        }
        return opened
    }

    /**
     * Wait for a running opening, [close] what it opened, then run [work]
     * with nothing open; the next [get] opens again.
     */
    suspend fun <R> whileClosed(close: (T) -> Unit, work: suspend () -> R): R = lock.withLock {
        pending?.let {
            it.join()
            if (!it.isCancelled) close(it.await())
        }
        pending = null
        work()
    }
}

/**
 * Whether the reader searches live Wikipedia: the user's choice, else only
 * once the library is known to hold no pack ([hasPacks] is null while it is
 * opening or being upgraded). Never while working offline.
 */
internal fun searchesOnline(chosen: Boolean?, hasPacks: Boolean?, workingOffline: Boolean): Boolean =
    !workingOffline && (chosen ?: (hasPacks == false))

/** What the reader and the pack manager show about an upgrade. */
@Composable
fun LibraryUpgradeCard(upgrade: LibraryUpgrade, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    // The dark hero card, inside whatever space the screen gives it.
    Column(modifier = modifier.fillMaxWidth()) {
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(24.dp),
            color = MaterialTheme.colorScheme.primaryContainer,
            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
            // Sets it apart on the dark ground, where the card is as dark.
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        ) {
            Column(modifier = Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                val ink = MaterialTheme.colorScheme.onPrimaryContainer
                when (upgrade) {
                    is LibraryUpgrade.Running -> {
                        // Said once by a screen reader, when it appears; the bar
                        // holds how far it is, without announcing every step.
                        Column(
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.semantics(mergeDescendants = true) {
                                liveRegion = LiveRegionMode.Polite
                            },
                        ) {
                            Text(
                                stringResource(R.string.library_upgrade_title),
                                style = MaterialTheme.typography.titleMedium,
                                modifier = Modifier.semantics { heading() },
                            )
                            Text(stringResource(R.string.library_upgrade_safe))
                        }
                        val description = stringResource(R.string.library_upgrade_progress)
                        val bar = Modifier.fillMaxWidth().semantics { contentDescription = description }
                        val percent = upgrade.percent
                        if (percent == null) {
                            LinearProgressIndicator(modifier = bar, color = ink, trackColor = ink.copy(alpha = 0.24f))
                            Text(stringResource(R.string.library_upgrade_preparing))
                        } else {
                            LinearProgressIndicator(
                                progress = { percent / 100f },
                                modifier = bar,
                                color = ink,
                                trackColor = ink.copy(alpha = 0.24f),
                            )
                            Text(stringResource(R.string.library_upgrade_percent, percent))
                        }
                        Text(
                            stringResource(R.string.library_upgrade_slow),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        // A screen that turns off puts the app in the background,
                        // where Android may stop it.
                        val view = LocalView.current
                        DisposableEffect(view) {
                            view.keepScreenOn = true
                            onDispose { view.keepScreenOn = false }
                        }
                    }
                    is LibraryUpgrade.NoRoom -> {
                        Column(
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.semantics(mergeDescendants = true) {
                                liveRegion = LiveRegionMode.Polite
                            },
                        ) {
                            // An icon as well as the wording: never colour alone.
                            Icon(Icons.Filled.Warning, contentDescription = null)
                            Text(
                                stringResource(R.string.library_upgrade_no_room_title),
                                style = MaterialTheme.typography.titleMedium,
                                modifier = Modifier.semantics { heading() },
                            )
                            Text(
                                stringResource(
                                    R.string.library_upgrade_no_room,
                                    OfflineArticleText.bytes(upgrade.neededBytes),
                                    OfflineArticleText.bytes(upgrade.freeBytes),
                                ),
                            )
                        }
                        // TODO: HeroButton, once the theme has it.
                        PaperButton(onClick = onRetry) { Text(stringResource(R.string.library_upgrade_retry)) }
                    }
                }
            }
        }
    }
}
