package org.foundationlibrary.reader.rust

import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** What is being done to the search index, as searches feel it (REM-021.6). */
enum class SearchPreparation {
    IDLE,

    /** A batch is installing: searches are slow, and do not cover what is not installed yet. */
    INSTALLING,

    /** A merge is running: searches find everything installed, but may be slow. */
    PREPARING,
}

/** What a merge is given: whether to stop, and where to count its steps. */
class MergeControl(
    private val stop: () -> Boolean,
    private val onStep: (Int) -> Unit,
) {
    private val steps = AtomicInteger()

    /** Set by the merge if work is left although it was not asked to stop. */
    @Volatile var unfinished = false

    /**
     * Asked by the store before each of its steps, so each question that is
     * answered "go on" counts one step: the only progress the store gives.
     * How many steps there will be is not known.
     */
    fun stopRequested(): Boolean {
        if (stop()) return true
        onStep(steps.incrementAndGet())
        return false
    }
}

/**
 * REM-017.3: when the search index's segments are merged: [delayMs] after
 * the last change (each new change restarts the wait, and stops a merge
 * still running, which carries on from where it stopped).
 *
 * REM-021: never during a [batch] of installs. A pack is still installing
 * when the one before it has been in place for [delayMs], and a merge then
 * competes with it for the storage. The batch schedules one merge when it
 * ends, however it ends.
 *
 * REM-021.6: that merge can take many minutes after a large batch, so a job
 * that must not be reported done before it (and must be kept alive for it)
 * runs it itself with [finish] instead of leaving it to the timer.
 */
class SearchMergeSchedule(
    private val scope: CoroutineScope,
    private val delayMs: Long,
    private val merge: suspend (MergeControl) -> Unit,
) {
    private var pending: Job? = null
    private var batches = 0
    private var finishing = 0
    private var changing = 0
    private var changedWhileFinishing = false

    /** A scheduled merge has run long enough to be worth saying so. */
    private var merging: Any? = null

    private val mutablePreparation = MutableStateFlow(SearchPreparation.IDLE)
    val preparation: StateFlow<SearchPreparation> = mutablePreparation.asStateFlow()

    private fun publish() {
        mutablePreparation.value = when {
            batches > 0 -> SearchPreparation.INSTALLING
            finishing > 0 || changing > 0 || merging != null -> SearchPreparation.PREPARING
            else -> SearchPreparation.IDLE
        }
    }

    /** The library may have changed; merge later unless a batch or [finish] is running. */
    @Synchronized
    fun changed() {
        cancel()
        if (finishing > 0) changedWhileFinishing = true
        if (batches > 0 || finishing > 0) return
        pending = scope.launch {
            delay(delayMs)
            val run = Any()
            try {
                merge(
                    MergeControl(stop = { !isActive }) { step ->
                        if (step == SILENT_STEPS) announce(run)
                    },
                )
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // Stays as it was; the next open or install tries again.
            } finally {
                settled(run)
            }
        }
    }

    @Synchronized
    private fun announce(run: Any) {
        merging = run
        publish()
    }

    @Synchronized
    private fun settled(run: Any) {
        if (merging === run) merging = null
        publish()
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
            publish()
        }
        try {
            return block()
        } finally {
            synchronized(this) {
                batches--
                changed()
                publish()
            }
        }
    }

    /**
     * Run [block], one change that can make searches slow while it runs (a
     * removal). Merges are scheduled as usual.
     */
    suspend fun <T> preparing(block: suspend () -> T): T {
        synchronized(this) {
            changing++
            publish()
        }
        try {
            return block()
        } finally {
            synchronized(this) {
                changing--
                publish()
            }
        }
    }

    /**
     * Merge now, as part of the caller's job, instead of after the delay.
     * [stop] is asked before each step and [onStep] told each step's number.
     * True if the merge finished; false if [stop] ended it, it left work, or
     * the schedule's scope was cancelled (the library closing). The store's
     * errors are thrown, and so is the caller's own cancellation.
     */
    suspend fun finish(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean {
        synchronized(this) {
            cancel()
            finishing++
            changedWhileFinishing = false
            publish()
        }
        var done = false
        try {
            var stopped = false
            // In the schedule's scope, so that closing the library stops it.
            val run = scope.async {
                val control = MergeControl(
                    stop = { !isActive || stop().also { if (it) stopped = true } },
                    onStep = onStep,
                )
                merge(control)
                !stopped && !control.unfinished && isActive
            }
            done = try {
                run.await()
            } catch (cancelled: CancellationException) {
                run.cancel()
                currentCoroutineContext().ensureActive()
                false
            }
            return done
        } finally {
            synchronized(this) {
                finishing--
                // A change the merge may have missed; not after a stop, which
                // would start again at once what was just stopped.
                if (done && changedWhileFinishing) changed()
                publish()
            }
        }
    }

    /** Stop a merge waiting or running that [changed] scheduled. */
    @Synchronized
    fun cancel() {
        pending?.cancel()
        pending = null
    }

    companion object {
        /**
         * Steps of a scheduled merge after which searches are said to be
         * slow. A settled library takes one or two; a step is 500 pages,
         * about 2 MB, of index.
         */
        const val SILENT_STEPS = 3
    }
}
