package org.foundationlibrary.reader

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import org.foundationlibrary.reader.rust.SearchPreparation
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private const val DELAY_MS = 20L
private const val SETTLE_MS = 300L

/** REM-021.6: a job's own merge, and what searches are told meanwhile. */
class SearchMergeFinishTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val merges = AtomicInteger()

    /** Steps the next merge takes before it has nothing left. */
    @Volatile private var steps = 3
    @Volatile private var hold = CountDownLatch(0)
    private val held = CountDownLatch(1)
    private val schedule = SearchMergeSchedule(scope, DELAY_MS) { control ->
        merges.incrementAndGet()
        repeat(steps) {
            if (control.stopRequested()) return@SearchMergeSchedule
        }
        held.countDown()
        hold.await(10, TimeUnit.SECONDS)
    }

    @After
    fun tearDown() {
        hold.countDown()
        scope.cancel()
    }

    @Test
    fun finishCountsTheStoresStepsAndSaysWhenItIsDone(): Unit = runBlocking {
        val seen = mutableListOf<Int>()
        assertTrue(schedule.finish({ false }) { seen += it })
        assertEquals(listOf(1, 2, 3), seen)
        assertEquals(SearchPreparation.IDLE, schedule.preparation.value)
    }

    @Test
    fun aStopEndsItBeforeTheNextStep(): Unit = runBlocking {
        var last = 0
        assertFalse(schedule.finish({ last == 2 }) { last = it })
        assertEquals(2, last)
        Thread.sleep(SETTLE_MS)
        assertEquals("nothing starts again by itself", 1, merges.get())
    }

    @Test
    fun finishTakesThePlaceOfTheScheduledMerge(): Unit = runBlocking {
        // Long enough that the finish comes first on a slow machine.
        val later = SearchMergeSchedule(scope, SETTLE_MS) { merges.incrementAndGet() }
        later.batch {}
        assertTrue(later.finish({ false }) {})
        Thread.sleep(SETTLE_MS * 3)
        assertEquals(1, merges.get())
    }

    @Test
    fun aChangeDuringFinishIsMergedAfterIt(): Unit = runBlocking {
        hold = CountDownLatch(1)
        val job = scope.async { schedule.finish({ false }) {} }
        assertTrue(held.await(10, TimeUnit.SECONDS))
        assertEquals(SearchPreparation.PREPARING, schedule.preparation.value)
        schedule.changed()
        Thread.sleep(SETTLE_MS)
        assertEquals("not beside it", 1, merges.get())
        hold.countDown()
        assertTrue(job.await())
        Thread.sleep(SETTLE_MS)
        assertEquals(2, merges.get())
    }

    @Test
    fun aBatchIsSaidToBeInstalling(): Unit = runBlocking {
        schedule.batch {
            assertEquals(SearchPreparation.INSTALLING, schedule.preparation.value)
        }
        assertEquals(SearchPreparation.IDLE, schedule.preparation.value)
    }

    @Test
    fun aRemovalUnderWayIsSaidFromItsStart(): Unit = runBlocking {
        schedule.preparing {
            assertEquals(SearchPreparation.PREPARING, schedule.preparation.value)
            // The store's change, which schedules the merge as usual.
            schedule.changed()
        }
        assertEquals(SearchPreparation.IDLE, schedule.preparation.value)
        Thread.sleep(SETTLE_MS)
        assertEquals("its merge still runs", 1, merges.get())
    }

    // On the A54 the writes after one removal or install went on with no note:
    // a merge was only said after ten steps. A settled library takes two.
    @Test
    fun aMergeWithRealWorkIsSaidAfterAFewSteps(): Unit = runBlocking {
        hold = CountDownLatch(1)
        steps = 3
        schedule.changed()
        assertTrue(held.await(10, TimeUnit.SECONDS))
        assertEquals(SearchPreparation.PREPARING, schedule.preparation.value)
        hold.countDown()
    }

    @Test
    fun onlyALongScheduledMergeIsSaid(): Unit = runBlocking {
        hold = CountDownLatch(1)
        steps = SearchMergeSchedule.SILENT_STEPS - 1
        schedule.changed()
        assertTrue(held.await(10, TimeUnit.SECONDS))
        assertEquals(SearchPreparation.IDLE, schedule.preparation.value)
        hold.countDown()

        hold = CountDownLatch(1)
        steps = SearchMergeSchedule.SILENT_STEPS
        schedule.changed()
        while (merges.get() < 2) delay(5)
        delay(SETTLE_MS)
        assertEquals(SearchPreparation.PREPARING, schedule.preparation.value)
        hold.countDown()
        delay(SETTLE_MS)
        assertEquals(SearchPreparation.IDLE, schedule.preparation.value)
    }

    @Test
    fun closingTheLibraryEndsFinishAsNotDone(): Unit = runBlocking {
        val closing = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        val running = CountDownLatch(1)
        val waiting = SearchMergeSchedule(closing, DELAY_MS) {
            running.countDown()
            awaitCancellation()
        }
        val job = scope.async { waiting.finish({ false }) {} }
        assertTrue(running.await(10, TimeUnit.SECONDS))
        closing.cancel()
        assertFalse(job.await())
    }

    @Test
    fun theCallersCancellationIsThrown(): Unit = runBlocking {
        val running = CountDownLatch(1)
        val waiting = SearchMergeSchedule(scope, DELAY_MS) {
            running.countDown()
            awaitCancellation()
        }
        val job = scope.async { waiting.finish({ false }) {} }
        assertTrue(running.await(10, TimeUnit.SECONDS))
        job.cancel()
        val thrown = runCatching { job.await() }.exceptionOrNull()
        assertTrue("$thrown", thrown is CancellationException)
        assertEquals(SearchPreparation.IDLE, waiting.preparation.value)
    }
}
