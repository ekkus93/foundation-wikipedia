package org.foundationlibrary.reader

import android.app.Application
import org.junit.Assert.assertNull
import org.junit.Assert.assertNotNull
import java.util.concurrent.Semaphore
import androidx.work.WorkManager
import android.app.Notification
import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.work.Configuration
import androidx.work.CoroutineWorker
import androidx.work.ListenableWorker
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import androidx.work.testing.WorkManagerTestInitHelper
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * A delay that does not elapse: only the job's own merge runs. A short one
 * can start the timer's merge first on a slow machine.
 */
private const val NEVER_MS = 600_000L

/**
 * REM-021.6: the merge after a batch is part of the job. On the A54 it ran
 * for 11.5 minutes after the screen said the packs were installed.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FolderImportFinishingTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mergeStarted = CountDownLatch(1)
    private val mergeMayEnd = CountDownLatch(1)
    private lateinit var installer: FakeInstaller
    private lateinit var folder: File
    private val names = listOf("a.wpack", "b.wpack")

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
        folder = File(context.cacheDir, "card").apply { deleteRecursively(); mkdirs() }
        for (name in names) File(folder, name).writeBytes(packBytes(name.substringBefore('.')))
        installer = FakeInstaller(File(context.cacheDir, "library").apply { deleteRecursively() })
        installer.merges = SearchMergeSchedule(scope, NEVER_MS) {
            mergeStarted.countDown()
            mergeMayEnd.await(20, TimeUnit.SECONDS)
        }
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
    }

    @After
    fun tearDown() {
        mergeMayEnd.countDown()
        scope.cancel()
        PendingImport.clear(context)
        FolderImportRun.resetForTest()
    }

    @Test
    fun theImportIsNotDoneWhileTheFinalMergeRuns(): Unit = runBlocking {
        PendingImport.write(context, PendingImport(Uri.fromFile(folder), names))
        val run = scope.async {
            FolderImportRun.run(context, installer, PendingImport.read(context)!!, { false }) {}
        }
        assertTrue("the merge starts", mergeStarted.await(10, TimeUnit.SECONDS))
        Thread.sleep(200)

        val during = FolderImportRun.state.value
        assertTrue("still running: $during", during.running)
        assertFalse("$during", during.message.orEmpty().contains("Installed"))
        assertEquals(0, during.finished)

        mergeMayEnd.countDown()
        assertTrue(run.await())
        val done = FolderImportRun.state.value
        assertFalse(done.running)
        assertEquals(1, done.finished)
        assertTrue(done.message!!, done.message!!.startsWith("Installed 2 packs."))
    }

    // What the finishing phase shows, stops and survives.

    /** A schedule whose merge takes a step at a time, when the test lets it. */
    private fun stepping(steps: Int = 1000): Semaphore {
        val allow = Semaphore(0)
        installer.merges = SearchMergeSchedule(scope, NEVER_MS) { control ->
            for (step in 1..steps) {
                if (control.stopRequested()) break
                mergeStarted.countDown()
                allow.tryAcquire(20, TimeUnit.SECONDS)
            }
        }
        return allow
    }

    private fun owe(search: SearchOwed? = null, problem: String? = null) {
        val owed = if (search == null) names else emptyList()
        PendingImport.write(
            context,
            PendingImport(Uri.fromFile(folder), owed, problem, search),
        )
    }

    private fun job(systemStopped: () -> Boolean = { false }) = scope.async {
        FolderImportRun.run(context, installer, PendingImport.read(context)!!, systemStopped) {}
    }

    private fun state() = FolderImportRun.state.value

    private fun queued() =
        WorkManager.getInstance(context).getWorkInfosForUniqueWork("folder-import").get()

    private val deferredLine get() = context.getString(R.string.finishing_deferred)

    @Test
    fun theFinishingPhaseShowsItsStepAndAnIndeterminateNotice(): Unit = runBlocking {
        val allow = stepping(steps = 2)
        owe()
        val run = job()
        assertTrue(mergeStarted.await(10, TimeUnit.SECONDS))

        assertEquals(1, state().finishing?.step)
        assertEquals("Finishing: preparing search (step 1)", state().message)
        assertEquals(SearchOwed.FINISHING, PendingImport.read(context)?.search)
        val notice = FolderImportNotices
            .foregroundInfo(context, state().message!!)
            .notification
        assertTrue(notice.extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE))
        assertTrue(notice.extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER))
        assertEquals(
            "Finishing: preparing search",
            notice.extras.getCharSequence(Notification.EXTRA_TITLE).toString(),
        )
        assertTrue(
            notice.extras.getCharSequence(Notification.EXTRA_TEXT).toString()
                .startsWith("Step 1."),
        )

        allow.release(2)
        assertTrue(run.await())
        assertNull(state().finishing)
        assertNull(PendingImport.read(context))
        val after = FolderImportNotices.foregroundInfo(context, "done").notification
        assertFalse(after.extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE))
    }

    @Test
    fun stoppingTheFinishingPhaseSaysSearchIsStillBeingPrepared(): Unit = runBlocking {
        val allow = stepping()
        owe()
        val run = job()
        assertTrue(mergeStarted.await(10, TimeUnit.SECONDS))

        FolderImportRun.requestStop(context)
        assertTrue(state().stopping)
        allow.release()
        assertTrue(run.await())

        assertFalse(state().running)
        assertTrue(state().searchDeferred)
        assertEquals("Installed 2 packs.\n$deferredLine", state().message)
        assertEquals(SearchOwed.DEFERRED, PendingImport.read(context)?.search)
        // Opening the pack screen again in this process does not undo the Stop.
        FolderImportRun.restore(context)
        assertFalse(state().running)
        assertEquals(0, queued().size)
    }

    @Test
    fun aStoppedMergeGoesOnWhenTheAppNextStarts(): Unit = runBlocking {
        owe(SearchOwed.DEFERRED, "Installed 2 packs.\n$NOW_SEARCHABLE_LINE")

        FolderImportRun.resumeSearch(context)

        assertTrue(state().running)
        assertNotNull(state().finishing)
        assertEquals(1, queued().size)
        assertTrue(job().await())
        assertEquals("Installed 2 packs.\n$NOW_SEARCHABLE_LINE", state().message)
        assertNull(PendingImport.read(context))
    }

    @Test
    fun aProcessKilledWhileFinishingRestoresIntoFinishingAndEnds(): Unit = runBlocking {
        owe(SearchOwed.FINISHING, "Installed 2 packs.\n$NOW_SEARCHABLE_LINE")

        FolderImportRun.restore(context)

        assertTrue(state().running)
        assertNotNull(state().finishing)
        assertEquals("Finishing: preparing search", state().message)
        assertEquals(1, queued().size)
        assertTrue(job().await())
        assertFalse(state().running)
        assertNull("nothing is installed again", installer.installed.firstOrNull())
        assertNull(PendingImport.read(context))
    }

    @Test
    fun stopBeforeTheRestoredJobRunsLeavesTheMergeOwed() {
        owe(SearchOwed.FINISHING, "Installed 2 packs.")
        FolderImportRun.restore(context)

        FolderImportRun.requestStop(context)

        assertFalse(state().running)
        assertTrue(state().searchDeferred)
        assertEquals(SearchOwed.DEFERRED, PendingImport.read(context)?.search)
    }

    @Test
    fun aSystemStopWhileFinishingLeavesItOwedAndNotRunning(): Unit = runBlocking {
        val allow = stepping()
        owe()
        var stopped = false
        val run = job { stopped }
        assertTrue(mergeStarted.await(10, TimeUnit.SECONDS))

        stopped = true
        allow.release()

        assertFalse("runs again", run.await())
        assertFalse(state().running)
        assertEquals("Preparing search will continue shortly.", state().message)
        assertEquals(SearchOwed.FINISHING, PendingImport.read(context)?.search)
        assertEquals(0, state().finished)
    }

    @Test
    fun filesThatFailedAreStillOwedAfterFinishing(): Unit = runBlocking {
        mergeMayEnd.countDown()
        File(folder, "b.wpack").writeText("not a pack")
        owe()

        assertTrue(job().await())

        assertTrue(state().unfinished)
        assertNull(PendingImport.read(context)?.search)
        assertEquals(listOf("b.wpack"), PendingImport.read(context)?.names)
        assertTrue(state().message!!, state().message!!.startsWith("Installed 1 pack."))
    }

    @Test
    fun aMergeThatFailsDoesNotCallTheImportDone(): Unit = runBlocking {
        installer.merges = SearchMergeSchedule(scope, NEVER_MS) { throw IllegalStateException("full") }
        owe()

        assertTrue(job().await())

        assertTrue(state().searchDeferred)
        assertEquals("Installed 2 packs.\n$deferredLine", state().message)
    }

    @Test
    fun anOwedMergeDoesNotBlockUpdateAll() {
        owe(SearchOwed.DEFERRED, "Installed 2 packs.")
        val item = PackUpdateItem("a", "enwiki/a", "enwiki", 3u, 2u, 1L, "A")

        assertTrue(FolderImportRun.startUpdates(context, listOf(item)))
    }

    @Test
    fun anOwedMergeSurvivesBeingWrittenAndRead() {
        val pending = PendingImport(
            Uri.fromFile(folder), names, "Installed 1 pack.\nb.wpack: No.", SearchOwed.DEFERRED,
        )
        PendingImport.write(context, pending)
        assertEquals(pending, PendingImport.read(context))
    }
}
