package org.foundationlibrary.reader.rust

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/**
 * REM-017.3: when the search index's segments are merged: [delayMs] after
 * the last change (each new change restarts the wait, and stops a merge
 * still running, which carries on from where it stopped).
 *
 * REM-021: never during a [batch] of installs. A pack is still installing
 * when the one before it has been in place for [delayMs], and a merge then
 * competes with it for the storage. The batch schedules one merge when it
 * ends, however it ends.
 */
class SearchMergeSchedule(
    private val scope: CoroutineScope,
    private val delayMs: Long,
    private val merge: suspend () -> Unit,
) {
    private var pending: Job? = null
    private var batches = 0

    /** The library may have changed; merge later unless a batch is running. */
    @Synchronized
    fun changed() {
        cancel()
        if (batches > 0) return
        pending = scope.launch {
            delay(delayMs)
            merge()
        }
    }

    /**
     * Run [block], a batch of changes: no merge is started while it runs
     * (one waiting or running is stopped), and one is scheduled after the
     * last batch under way ends, also when [block] throws or is cancelled.
     */
    suspend fun <T> batch(block: suspend () -> T): T {
        synchronized(this) {
            batches++
            cancel()
        }
        try {
            return block()
        } finally {
            synchronized(this) {
                batches--
                changed()
            }
        }
    }

    /** Stop a merge waiting or running. */
    @Synchronized
    fun cancel() {
        pending?.cancel()
        pending = null
    }
}
