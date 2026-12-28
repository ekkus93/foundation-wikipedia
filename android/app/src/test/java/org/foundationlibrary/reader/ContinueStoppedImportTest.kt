package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import androidx.work.Configuration
import androidx.work.CoroutineWorker
import androidx.work.ListenableWorker
import androidx.work.WorkManager
import androidx.work.WorkerFactory
import androidx.work.WorkerParameters
import androidx.work.testing.TestListenableWorkerBuilder
import androidx.work.testing.WorkManagerTestInitHelper
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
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
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * REM-021: a folder import the person stopped can be continued without
 * choosing the folder again. On the A54 (2026-12-27) 39 of 49 packs were
 * installed, and the rest needed the folder chosen again.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ContinueStoppedImportTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var installer: FakeInstaller
    private lateinit var folder: File

    private val tree: Uri = FakeDocuments.tree
    private val names = listOf("a.wpack", "b.wpack", "c.wpack", "d.wpack")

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
        Robolectric.setupContentProvider(FakeDocuments::class.java, FakeDocuments.AUTHORITY)
        context.filesDir.mkdirs()
        folder = File(context.cacheDir, "card").apply { deleteRecursively(); mkdirs() }
        for (name in names) File(folder, name).writeBytes(packBytes(name.substringBefore('.')))
        FakeDocuments.folder = folder
        FakeDocuments.refusal = null
        installer = FakeInstaller(File(context.cacheDir, "library").apply { deleteRecursively() })
        PendingImport.clear(context)
        newProcess()
        context.contentResolver.takePersistableUriPermission(
            tree,
            Intent.FLAG_GRANT_READ_URI_PERMISSION,
        )
    }

    @After
    fun tearDown() {
        scope.cancel()
        PendingImport.clear(context)
        newProcess()
    }

    private fun newProcess() = FolderImportRun.resetForTest()

    private fun state() = FolderImportRun.state.value

    private fun message() = state().message.orEmpty()

    private fun permissionHeld() =
        context.contentResolver.persistedUriPermissions.any { it.uri == tree }

    private fun queued() =
        WorkManager.getInstance(context).getWorkInfosForUniqueWork("folder-import").get()

    private fun runOwed(): Boolean = runBlocking {
        FolderImportRun.run(context, installer, PendingImport.read(context)!!, { false }) {}
    }

    /** An import of all four packs, stopped while [last] is installed. */
    private fun stopAfter(last: String) {
        if (PendingImport.read(context) == null) {
            PendingImport.write(context, PendingImport(tree, names))
        }
        installer.onInstall = { if (it == last) FolderImportRun.requestStop(context) }
        assertTrue(runOwed())
        installer.onInstall = {}
    }

    /** "Continue": the owed packs go to a new job. */
    private fun continueImport() {
        FolderImportRun.retry(context)
        assertTrue(state().running)
        assertTrue(runOwed())
    }

    @Test
    fun aStoppedImportOffersToContinueAndInstallsOnlyTheRest() {
        stopAfter("b")

        assertTrue(message(), message().contains("Stopped; 2 packs were not tried."))
        assertTrue(state().resumable)
        assertTrue(state().result)
        assertFalse(state().unfinished)
        assertFalse(state().troubled)
        assertEquals(listOf("c.wpack", "d.wpack"), PendingImport.read(context)?.names)
        assertTrue("the folder can still be read", permissionHeld())

        continueImport()

        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
        assertEquals("Installed 2 packs.\n$NOW_SEARCHABLE_LINE", message())
        assertFalse(state().resumable)
        assertNull(PendingImport.read(context))
        assertFalse(permissionHeld())
    }

    @Test
    fun theOfferOutlivesTheProcessAndIsNotRunByItself(): Unit = runBlocking {
        stopAfter("b")
        val told = message()
        newProcess()

        val worker = TestListenableWorkerBuilder<FolderImportWorker>(context).build()
        assertEquals(ListenableWorker.Result.success(), worker.doWork())
        FolderImportRun.resumeSearch(context)
        FolderImportRun.restore(context)

        assertEquals(told, message())
        assertTrue(state().resumable)
        assertTrue(state().result)
        assertFalse(state().running)
        assertEquals(0, queued().size)
        continueImport()
        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
    }

    @Test
    fun finishingStillRunsAndAProcessKilledThenStillOffersToContinue() {
        var merges = 0
        var during = ""
        val record = File(context.filesDir, "pending-folder-import.txt")
        installer.merges = SearchMergeSchedule(scope, 600_000L) {
            merges++
            during = record.readText()
        }
        stopAfter("b")
        assertEquals("the stopped run is finished off", 1, merges)
        assertTrue(state().resumable)

        // Killed while finishing: only the record is left.
        record.writeText(during)
        newProcess()
        FolderImportRun.restore(context)
        assertTrue(state().running)
        assertTrue(runOwed())

        assertTrue(message(), message().contains("Stopped; 2 packs were not tried."))
        assertTrue(state().resumable)
        continueImport()
        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
    }

    @Test
    fun aLostPermissionIsSaidPlainlyAndTheFolderCanBeChosenAgain() {
        stopAfter("b")
        newProcess()
        FolderImportRun.restore(context)
        FakeDocuments.refusal = { SecurityException("revoked") }

        continueImport()

        assertTrue(message(), message().contains("choose the folder"))
        assertTrue(state().unfinished)
        assertTrue(state().chooseAgain)
        assertEquals(listOf("c.wpack", "d.wpack"), PendingImport.read(context)?.names)
        assertEquals(listOf("a", "b"), installer.installed)

        newProcess()
        FolderImportRun.restore(context)
        assertTrue("also after a restart", state().chooseAgain)
    }

    @Test
    fun aMissingCardFolderIsSaidPlainly() {
        stopAfter("b")
        FakeDocuments.folder = null

        continueImport()

        assertTrue(message(), message().contains("card"))
        assertTrue(state().chooseAgain)
    }

    @Test
    fun aFileGoneSinceTheStopIsNamedAndTheFolderCanBeChosenAgain() {
        stopAfter("b")
        File(folder, "d.wpack").delete()

        continueImport()

        assertEquals(listOf("a", "b", "c"), installer.installed)
        assertTrue(message(), message().contains("d.wpack: It is no longer in the folder."))
        assertTrue(state().chooseAgain)
    }

    @Test
    fun dismissGivesUpTheOffer() {
        stopAfter("b")

        FolderImportRun.dismissResult(context)

        assertNull(state().message)
        assertFalse(state().resumable)
        assertNull(PendingImport.read(context))
        assertFalse(permissionHeld())
        newProcess()
        FolderImportRun.restore(context)
        assertNull(state().message)
        assertEquals(0, queued().size)
    }

    @Test
    fun stoppingASecondTimeOffersTheRestAgain() {
        stopAfter("a")
        FolderImportRun.retry(context)
        stopAfter("b")

        assertTrue(message(), message().contains("Stopped; 2 packs were not tried."))
        assertTrue(state().resumable)
        assertEquals(listOf("c.wpack", "d.wpack"), PendingImport.read(context)?.names)
        assertTrue(permissionHeld())
        continueImport()
        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
    }

    @Test
    fun aStoppedImportWithAFailedPackContinuesWithBoth() {
        File(folder, "a.wpack").writeText("not a pack")

        stopAfter("b")

        assertTrue(state().unfinished)
        assertTrue(state().resumable)
        assertEquals("one button for all of it", emptyList<FolderPackFile>(), state().failed)
        assertEquals(listOf("a.wpack", "c.wpack", "d.wpack"), PendingImport.read(context)?.names)
        newProcess()
        FolderImportRun.restore(context)
        assertTrue(state().unfinished)
        assertTrue(state().resumable)
        File(folder, "a.wpack").writeBytes(packBytes("a"))
        continueImport()
        assertEquals(listOf("b", "c", "d", "a").sorted(), installer.installed.sorted())
    }

    @Test
    fun anOfferStaysWhileSearchIsLeftForLaterAndDismissKeepsTheSearchOwed() {
        installer.merges = SearchMergeSchedule(scope, 600_000L) { throw IllegalStateException("full") }
        stopAfter("b")
        assertTrue(state().searchDeferred)
        assertTrue(state().resumable)
        assertTrue(state().result)

        FolderImportRun.dismissResult(context)

        assertNull(state().message)
        assertFalse(state().resumable)
        assertTrue(state().searchDeferred)
        assertFalse(permissionHeld())
        val owed = PendingImport.read(context)!!
        assertEquals(emptyList<String>(), owed.names)
        assertEquals(SearchOwed.DEFERRED, owed.search)

        installer.merges = null
        newProcess()
        FolderImportRun.resumeSearch(context)
        assertTrue(runOwed())
        assertNull("nothing is told again", state().message)
        assertNull(PendingImport.read(context))
    }

    @Test
    fun anOfferDoesNotBlockUpdateAllWhichGivesItUp() {
        stopAfter("b")
        val item = PackUpdateItem("a", "enwiki/a", "enwiki", 3u, 2u, 1L, "A")

        assertTrue(FolderImportRun.startUpdates(context, listOf(item)))

        assertFalse(permissionHeld())
        assertFalse(state().resumable)
    }

    @Test
    fun aStopAfterTheLastPackOffersNothing() {
        stopAfter("d")

        assertFalse(state().resumable)
        assertNull(PendingImport.read(context))
        assertFalse(permissionHeld())
    }

    // Stop when no job has started: after Continue, after a restart, or
    // before the first run. What is owed is kept, not dropped.

    private val stoppedLine get() = context.getString(R.string.import_stopped)

    /** The finishing job a press leaves, after which only the offer is left. */
    private fun assertFinishingThenOffered(owed: List<String>) {
        assertTrue("finishing runs", state().running)
        assertTrue(state().finishing != null)
        assertEquals(1, queued().count { !it.state.isFinished })
        assertTrue(runOwed())
        assertFalse(state().running)
        assertTrue(state().resumable)
        assertTrue(state().result)
        assertEquals(stoppedLine, message())
        assertEquals(owed, PendingImport.read(context)?.names)
        assertNull(PendingImport.read(context)?.search)
        assertTrue(permissionHeld())
    }

    @Test
    fun stopBeforeTheJobStartsKeepsWhatIsOwed() {
        PendingImport.write(context, PendingImport(tree, names))
        FolderImportRun.restore(context)

        FolderImportRun.requestStop(context)

        assertFinishingThenOffered(names)
        assertEquals(emptyList<String>(), installer.installed)
        continueImport()
        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
    }

    @Test
    fun stopRightAfterContinueKeepsTheRest() {
        stopAfter("b")
        FolderImportRun.retry(context)

        FolderImportRun.requestStop(context)

        assertFinishingThenOffered(listOf("c.wpack", "d.wpack"))
        assertEquals(listOf("a", "b"), installer.installed)
    }

    @Test
    fun aSearchLeftForLaterIsStillFinishedAfterContinueAndStop() {
        installer.merges = SearchMergeSchedule(scope, 600_000L) { throw IllegalStateException("full") }
        stopAfter("b")
        var merges = 0
        installer.merges = SearchMergeSchedule(scope, 600_000L) { merges++ }
        installer.merges!!.changed()
        FolderImportRun.retry(context)

        FolderImportRun.requestStop(context)

        assertFinishingThenOffered(listOf("c.wpack", "d.wpack"))
        assertEquals(1, merges)
    }

    @Test
    fun aJobThatStartsAsStopIsPressedInstallsNothing() {
        PendingImport.write(context, PendingImport(tree, names))
        // What the worker read before the press.
        val stale = PendingImport.read(context)!!
        FolderImportRun.requestStop(context)

        runBlocking { FolderImportRun.run(context, installer, stale, { false }) {} }

        assertEquals(emptyList<String>(), installer.installed)
        assertTrue(state().resumable)
        assertEquals(names, PendingImport.read(context)?.names)
    }

    @Test
    fun aPressIsKeptIfTheProcessDiesBeforeThePackEnds() {
        PendingImport.write(context, PendingImport(tree, names))
        var saved = ""
        val record = File(context.filesDir, "pending-folder-import.txt")
        installer.onInstall = {
            if (it == "b") {
                FolderImportRun.requestStop(context)
                saved = record.readText()
            }
        }
        assertTrue(runOwed())
        installer.onInstall = {}

        // Killed during pack b: only what the press wrote is left.
        record.writeText(saved)
        newProcess()
        FolderImportRun.restore(context)

        assertFinishingThenOffered(names)
        assertEquals("nothing went on by itself", listOf("a", "b"), installer.installed)
        continueImport()
        assertEquals(listOf("a", "b", "c", "d"), installer.installed)
    }

    @Test
    fun aPressDoesNotChangeWhatTheRunThenReports() {
        stopAfter("b")

        assertEquals(
            "Installed 2 packs.\nStopped; 2 packs were not tried.\n$NOW_SEARCHABLE_LINE",
            message(),
        )
        assertEquals(listOf("c.wpack", "d.wpack"), PendingImport.read(context)?.names)
    }

    @Test
    fun stopStillDropsAnUpdateAllThatHasNotStarted() {
        val item = PackUpdateItem("a", "enwiki/a", "enwiki", 3u, 2u, 1L, "A")
        assertTrue(FolderImportRun.startUpdates(context, listOf(item)))

        FolderImportRun.requestStop(context)

        assertFalse(state().running)
        assertNull(PendingImport.read(context))
    }
}
