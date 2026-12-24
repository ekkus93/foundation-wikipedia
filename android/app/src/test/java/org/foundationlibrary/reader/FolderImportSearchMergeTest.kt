package org.foundationlibrary.reader

import java.io.File
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

private const val DELAY_MS = 20L

/** Long enough for a merge that was scheduled to have started. */
private const val SETTLE_MS = 300L

/** REM-021: no search merge while a batch of packs installs. */
class FolderImportSearchMergeTest {
    private val root: File = Files.createTempDirectory("merge").toFile()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val started = AtomicInteger()
    private val merges = SearchMergeSchedule(scope, DELAY_MS) { started.incrementAndGet() }
    private val installer = FakeInstaller(root).also { it.merges = merges }
    private val files = listOf("a", "b", "c").map { id ->
        FolderPackFile("$id.wpack") { packBytes(id).inputStream() }
    }

    /** Merges started while a pack was installing or between two packs. */
    private var startedDuring = 0

    @After
    fun tearDown() {
        scope.cancel()
        root.deleteRecursively()
    }

    private fun import(
        duringInstall: (String) -> Unit = {},
        shouldStop: () -> Boolean = { false },
    ) = runBlocking {
        installer.onInstall = { id ->
            // Each install outlasts the merge delay.
            Thread.sleep(SETTLE_MS)
            startedDuring = started.get()
            duringInstall(id)
        }
        importPackFolder(
            installer,
            files,
            installer.holdingDir,
            shouldStop = shouldStop,
            report = {},
        )
    }

    private fun assertOneMergeAfterTheBatch() {
        Thread.sleep(SETTLE_MS)
        assertEquals("merges started during the batch", 0, startedDuring)
        assertEquals("merges after the batch", 1, started.get())
    }

    @Test
    fun aFinishedImportMergesOnceAtTheEnd() {
        val results = import()
        assertEquals(3, results.size)
        assertOneMergeAfterTheBatch()
    }

    @Test
    fun aStoppedImportStillMerges() {
        var stop = false
        import(duringInstall = { stop = true }, shouldStop = { stop })
        assertEquals(listOf("a"), installer.installed)
        assertOneMergeAfterTheBatch()
    }

    @Test
    fun aFailedPackDoesNotStopTheMerge() {
        val results = import(duringInstall = { if (it == "c") throw IllegalStateException() })
        assertTrue(results.last().second is FolderImportOutcome.Failed)
        assertOneMergeAfterTheBatch()
    }

    @Test
    fun aCancelledImportStillMerges() {
        var cancelled = false
        try {
            import(duringInstall = { if (it == "b") throw CancellationException() })
        } catch (error: CancellationException) {
            cancelled = true
        }
        assertTrue(cancelled)
        assertOneMergeAfterTheBatch()
    }

    @Test
    fun aMergeAlreadyWaitingIsNotStartedInABatch(): Unit = runBlocking {
        merges.changed()
        merges.batch {
            Thread.sleep(SETTLE_MS)
            assertEquals(0, started.get())
        }
        Thread.sleep(SETTLE_MS)
        assertEquals(1, started.get())
    }

    @Test
    fun anOverlappingBatchHoldsTheMergeUntilTheLastEnds(): Unit = runBlocking {
        merges.batch {
            merges.batch { merges.changed() }
            Thread.sleep(SETTLE_MS)
            assertEquals(0, started.get())
        }
        Thread.sleep(SETTLE_MS)
        assertEquals(1, started.get())
    }

    @Test
    fun aSingleChangeMergesAfterTheDelay() {
        merges.changed()
        Thread.sleep(SETTLE_MS)
        assertEquals(1, started.get())
        merges.changed()
        merges.cancel()
        Thread.sleep(SETTLE_MS)
        assertFalse(started.get() > 1)
    }
}
