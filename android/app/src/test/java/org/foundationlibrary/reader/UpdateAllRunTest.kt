package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.work.Configuration
import androidx.work.CoroutineWorker
import androidx.work.ListenableWorker
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import androidx.work.testing.WorkManagerTestInitHelper
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

// Longer than a run takes from its batch's end to the finishing merge, as the
// app's five seconds are.
private const val MERGE_DELAY_MS = 500L
private const val SETTLE_MS = 800L

// For a test that holds the job's merge: the timer's never runs.
private const val NEVER_MS = 600_000L

/** Stands in for the Rust library and its catalog. */
private class FakeUpdater(ids: List<String>) : PackUpdater {
    val updated = mutableListOf<String>()
    val versions = ids.associateWith { 3uL }.toMutableMap()
    var trust = PackTrust.VERIFIED_PUBLISHER
    var newLicence = "CC BY-SA 4.0"
    var onDownload: suspend (String) -> Unit = {}
    var merges: SearchMergeSchedule? = null

    override suspend fun <T> batch(block: suspend () -> T): T =
        merges.let { if (it == null) block() else it.batch(block) }

    override suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean =
        merges?.finish(stop, onStep) ?: true

    override suspend fun catalog(): OfficialCatalogInfo = catalogOf(
        *versions.map { (id, version) ->
            offered(
                id,
                version = version,
                installed = id in updated,
                updates = 2uL.takeIf { id !in updated },
            )
        }.toTypedArray(),
    )

    override suspend fun installedLicence(lineage: String) = "CC BY-SA 4.0"

    override suspend fun download(
        packId: String,
        onProgress: (done: Long, total: Long) -> Unit,
        approve: suspend (PackReview) -> Boolean,
    ) {
        onDownload(packId)
        onProgress(100, 100)
        val review = PackReview(
            digest = packId, packId = packId, kind = PackKind.ARTICLES, project = "enwiki",
            lineage = "enwiki/$packId", version = versions.getValue(packId), trust = trust,
            trustLabel = "", articles = 1u, images = 0u, declaredBytes = 1u,
            licenseNotice = "Article text: $newLicence. No images.", restores = false,
        )
        if (!approve(review)) throw LibraryException.ConfirmationRequired()
        updated += packId
        merges?.changed()
    }
}

/** An Update all, run as the folder import's worker runs it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class UpdateAllRunTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val ids = listOf("a", "b", "c")
    private val updater = FakeUpdater(ids)
    private var gate: DownloadGate = DownloadGate.Allowed
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val merged = AtomicInteger()

    private class Idle(context: Context, params: WorkerParameters) :
        CoroutineWorker(context, params) {
        override suspend fun doWork() = Result.success()
    }

    @Before
    fun setUp() {
        WorkManagerTestInitHelper.initializeTestWorkManager(
            context,
            Configuration.Builder()
                .setWorkerFactory(object : WorkerFactory() {
                    override fun createWorker(
                        appContext: Context,
                        workerClassName: String,
                        workerParameters: WorkerParameters,
                    ): ListenableWorker = Idle(appContext, workerParameters)
                })
                .build(),
        )
        context.filesDir.mkdirs()
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
        updater.merges = SearchMergeSchedule(scope, MERGE_DELAY_MS) { merged.incrementAndGet() }
    }

    @After
    fun tearDown() {
        scope.cancel()
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
    }

    private fun items() = ids.map {
        PackUpdateItem(it, "enwiki/$it", "enwiki", 3u, 2u, 100L shl 20, "Title $it")
    }

    private fun start() = assertTrue(FolderImportRun.startUpdates(context, items()))

    private fun runOwed(): Boolean = runBlocking {
        FolderImportRun.runUpdates(
            context, updater, PendingImport.read(context)!!,
            gate = { gate }, systemStopped = { false }, onProgress = {},
        )
    }

    private val state get() = FolderImportRun.state.value
    private val message get() = state.message.orEmpty()
    private fun owed() = PendingImport.read(context)?.names.orEmpty()
        .mapNotNull(PackUpdateItem::decode)

    private fun assertOneMerge() {
        Thread.sleep(SETTLE_MS)
        assertEquals(1, merged.get())
    }

    @Test
    fun allPacksAreUpdatedInOrderAsOneBatch() {
        val seen = mutableListOf<String>()
        updater.onDownload = {
            Thread.sleep(SETTLE_MS)
            assertEquals("no merge during the batch", 0, merged.get())
            seen += "$message|${state.update?.title}|${state.progress}"
        }
        start()
        assertTrue(runOwed())

        assertEquals(ids, updater.updated)
        assertEquals("Updating 1 of 3|Title a|(0, 3)", seen.first())
        assertEquals("Updating 3 of 3|Title c|(2, 3)", seen.last())
        assertEquals("3 updated.", message)
        assertFalse(state.running)
        assertFalse(state.unfinished)
        assertNull(PendingImport.read(context))
        assertOneMerge()
    }

    @Test
    fun aFailedPackIsSkippedAndCanBeRetried() {
        var broken = true
        updater.onDownload = { if (it == "b" && broken) throw LibraryException.VerificationFailed() }
        start()
        assertTrue(runOwed())

        assertEquals(listOf("a", "c"), updater.updated)
        assertTrue(message, message.startsWith("2 updated, 1 failed.\nTitle b: This pack failed"))
        assertTrue(message.endsWith("keep their installed version."))
        assertTrue(state.unfinished)
        assertEquals(FolderImportRun.UpdateState(failed = 1), state.update)
        assertEquals(listOf("b"), owed().map { it.packId })
        assertOneMerge()

        broken = false
        FolderImportRun.retry(context)
        assertTrue(runOwed())
        assertEquals(listOf("a", "c", "b"), updater.updated)
        assertEquals("1 updated.", message)
        assertNull(PendingImport.read(context))
    }

    @Test
    fun stopFinishesTheCurrentPackAndOwesNothingElse() {
        start()
        // As in the worker, the run is under way when Stop is pressed.
        updater.onDownload = { FolderImportRun.requestStop(context) }
        assertTrue(runOwed())

        assertEquals(listOf("a"), updater.updated)
        assertTrue(message, message.startsWith("1 updated.\nStopped; 2 packs were not updated."))
        assertNull(PendingImport.read(context))
        assertFalse(state.unfinished)
        assertOneMerge()
    }

    @Test
    fun mobileDataMidBatchPausesAndResumeFinishes() {
        updater.onDownload = { if (it == "b") gate = DownloadGate.WifiOnly }
        start()
        assertTrue(runOwed())

        // "b" finished before the policy was asked again; "c" was not started.
        assertEquals(listOf("a", "b"), updater.updated)
        assertTrue(message, message.contains("paused; 1 pack is still to update."))
        assertTrue(message.contains("Connect to Wi-Fi"))
        assertEquals(FolderImportRun.UpdateState(waiting = 1), state.update)
        assertOneMerge()

        gate = DownloadGate.Allowed
        FolderImportRun.retry(context)
        assertTrue(runOwed())
        assertEquals(ids, updater.updated)
    }

    @Test
    fun aRunningDownloadIsStoppedWhenOnlyMobileDataIsLeft(): Unit = runBlocking {
        updater.onDownload = {
            if (it == "b") {
                gate = DownloadGate.WifiOnly
                awaitCancellation()
            }
        }
        val run = updatePacks(updater, items(), { gate }, pollMillis = 10)

        assertEquals(listOf("a"), updater.updated)
        assertEquals(UpdatePause.Blocked(DownloadGate.WifiOnly), run.pause)
        assertEquals(listOf("b", "c"), updatesOwed(items(), run).map { it.packId })
    }

    @Test
    fun aLostConnectionPausesRatherThanFailing(): Unit = runBlocking {
        updater.onDownload = {
            gate = DownloadGate.NoNetwork
            throw LibraryException.Network()
        }
        val run = updatePacks(updater, items(), { gate })
        assertEquals(UpdatePause.Blocked(DownloadGate.NoNetwork), run.pause)
        assertTrue(run.results.isEmpty())
    }

    @Test
    fun networkFailuresInARowPauseTheBatch(): Unit = runBlocking {
        updater.onDownload = { throw LibraryException.Network() }
        val run = updatePacks(updater, items(), { gate }, report = {})
        assertEquals(UpdatePause.NetworkFailing, run.pause)
        assertEquals(3, run.results.size)
    }

    @Test
    fun noSpaceStopsTheBatch() {
        start()
        gate = DownloadGate.NotEnoughSpace(10, 1)
        assertTrue(runOwed())

        assertTrue(updater.updated.isEmpty())
        assertTrue(message, message.contains("Not enough free space"))
        assertEquals(3, owed().size)
        assertOneMerge()
    }

    @Test
    fun aStorageErrorStopsTheBatch(): Unit = runBlocking {
        updater.onDownload = { if (it == "b") throw LibraryException.Storage("installing a pack: SQLITE_FULL (13)") }
        val run = updatePacks(updater, items(), { gate })
        assertEquals(UpdatePause.Storage("installing a pack: SQLITE_FULL (13)"), run.pause)
        assertEquals(listOf("a"), updater.updated)
    }

    @Test
    fun aDifferentLicenceIsNotInstalledAndIsNamed() {
        updater.onDownload = { updater.newLicence = if (it == "b") "CC BY 4.0" else "CC BY-SA 4.0" }
        start()
        assertTrue(runOwed())

        assertEquals(listOf("a", "c"), updater.updated)
        assertTrue(message, message.contains("Title b: Not installed: its text licence differs"))
        assertNull("it needs a review, not a retry", PendingImport.read(context))
    }

    @Test
    fun aPackThatIsNotVerifiedIsNotInstalled(): Unit = runBlocking {
        updater.trust = PackTrust.CUSTOM_INTEGRITY_VERIFIED
        val run = updatePacks(updater, items(), { gate })
        assertTrue(updater.updated.isEmpty())
        assertEquals(UpdateOutcome.NeedsReview(ReviewReason.TRUST), run.results.first().second)
    }

    @Test
    fun aVersionThatWasNotApprovedIsNotDownloaded(): Unit = runBlocking {
        updater.versions["b"] = 4u
        val asked = mutableListOf<String>()
        updater.onDownload = { asked += it }
        val run = updatePacks(updater, items(), { gate })
        assertEquals(listOf("a", "c"), asked)
        assertEquals(UpdateOutcome.NeedsReview(ReviewReason.CHANGED), run.results[1].second)
    }

    @Test
    fun aRunCutOffBySystemResumesAndUpdatesNothingTwice() {
        updater.onDownload = { if (it == "b") throw CancellationException("killed") }
        start()
        runCatching { runOwed() }
        assertEquals(listOf("a"), updater.updated)
        assertEquals("still owed", 3, owed().size)
        assertFalse(state.running)

        FolderImportRun.resetForTest()
        updater.onDownload = {}
        FolderImportRun.restore(context)
        assertTrue(state.running)
        assertTrue(runOwed())
        assertEquals(ids, updater.updated)
        assertEquals("3 updated.", message)
    }

    @Test
    fun anOwedUpdateIsStillShownByTheNextProcess() {
        updater.onDownload = { if (it == "b") throw LibraryException.VerificationFailed() }
        start()
        runOwed()
        val told = message
        FolderImportRun.resetForTest()

        FolderImportRun.restore(context)

        assertEquals(told, message)
        assertTrue(state.unfinished)
        assertEquals(FolderImportRun.UpdateState(failed = 1), state.update)
        FolderImportRun.forget(context)
        assertNull(PendingImport.read(context))
    }

    @Test
    fun anOwedFolderImportIsNotReplaced() {
        val folder = Uri.parse("content://card/tree")
        PendingImport.write(context, PendingImport(folder, listOf("a.wpack"), "Not done."))
        assertFalse(FolderImportRun.startUpdates(context, items()))
        assertEquals(listOf("a.wpack"), PendingImport.read(context)?.names)
    }

    /** REM-021.6: the merge after the batch is part of the update. */
    @Test
    fun theUpdateIsNotDoneWhileTheFinalMergeRuns(): Unit = runBlocking {
        val started = java.util.concurrent.CountDownLatch(1)
        val mayEnd = java.util.concurrent.CountDownLatch(1)
        updater.merges = SearchMergeSchedule(scope, NEVER_MS) {
            started.countDown()
            mayEnd.await(20, java.util.concurrent.TimeUnit.SECONDS)
        }
        start()
        val run = scope.async(Dispatchers.Default) {
            FolderImportRun.runUpdates(
                context, updater, PendingImport.read(context)!!,
                gate = { gate }, systemStopped = { false }, onProgress = {},
            )
        }
        assertTrue(started.await(10, java.util.concurrent.TimeUnit.SECONDS))
        Thread.sleep(SETTLE_MS)
        val during = FolderImportRun.state.value
        mayEnd.countDown()
        run.await()
        assertTrue("still running: $during", during.running)
        assertEquals(0, during.finished)
        assertFalse(FolderImportRun.state.value.running)
        assertEquals(1, FolderImportRun.state.value.finished)
    }

    @Test
    fun stoppingWhileAnUpdateFinishesKeepsItsSummaryAndSaysSearchIsNotReady(): Unit = runBlocking {
        val started = java.util.concurrent.CountDownLatch(1)
        val mayStep = java.util.concurrent.CountDownLatch(1)
        updater.merges = SearchMergeSchedule(scope, NEVER_MS) { control ->
            if (!control.stopRequested()) {
                started.countDown()
                mayStep.await(20, java.util.concurrent.TimeUnit.SECONDS)
                control.stopRequested()
            }
        }
        start()
        val run = scope.async(Dispatchers.Default) {
            FolderImportRun.runUpdates(
                context, updater, PendingImport.read(context)!!,
                gate = { gate }, systemStopped = { false }, onProgress = {},
            )
        }
        assertTrue(started.await(10, java.util.concurrent.TimeUnit.SECONDS))
        assertEquals(1, FolderImportRun.state.value.finishing?.step)
        assertEquals(SearchOwed.FINISHING, PendingImport.read(context)?.search)
        FolderImportRun.requestStop(context)
        mayStep.countDown()
        assertTrue(run.await())

        assertEquals(
            "3 updated.\n" + context.getString(R.string.finishing_deferred),
            message,
        )
        assertTrue(state.searchDeferred)
        assertFalse(state.running)
        assertFalse(state.unfinished)
        assertEquals(SearchOwed.DEFERRED, PendingImport.read(context)?.search)
    }
}
