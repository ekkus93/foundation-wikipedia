package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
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
import java.io.ByteArrayInputStream
import java.io.File
import java.io.FileNotFoundException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.LibraryException

/**
 * REM-009.3: stream and document-provider loss during a folder import, and
 * what becomes of an owed import after the app or its work is cut off.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FolderImportRecoveryTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private lateinit var installer: FakeInstaller
    private lateinit var folder: File

    /** Enqueued work does nothing: the tests call the run themselves. */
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
        for (id in listOf("a", "b", "c")) File(folder, "$id.wpack").writeBytes(packBytes(id))
        FakeDocuments.folder = folder
        FakeDocuments.refusal = null
        installer = FakeInstaller(File(context.cacheDir, "library").apply { deleteRecursively() })
        newProcess()
    }

    /** What is left after the process is killed: only what is on disk. */
    private fun newProcess() = FolderImportRun.resetForTest()

    private val tree: Uri = FakeDocuments.tree
    private val names = listOf("a.wpack", "b.wpack", "c.wpack")

    private fun owe(tree: Uri = this.tree) = PendingImport.write(context, PendingImport(tree, names))

    private fun runOwed(systemStopped: () -> Boolean = { false }): Boolean = runBlocking {
        FolderImportRun.run(context, installer, PendingImport.read(context)!!, systemStopped) {}
    }

    private fun message() = FolderImportRun.state.value.message.orEmpty()

    private fun import(vararg files: FolderPackFile) = runBlocking {
        importPackFolder(installer, files.toList(), installer.holdingDir).map { it.second }
    }

    private fun failure(outcome: FolderImportOutcome) =
        (outcome as FolderImportOutcome.Failed).message

    // Case 1: stream loss.

    @Test
    fun aStreamThatFailsPartwayFailsThatFileAndARetryInstallsIt() {
        var lost = true
        val bytes = packBytes("b")
        val flaky = FolderPackFile("b.wpack", bytes.size.toLong()) {
            if (lost) BreakingStream(bytes, 2000, ::lostCard) else ByteArrayInputStream(bytes)
        }
        val first = import(FolderPackFile("a.wpack") { ByteArrayInputStream(packBytes("a")) }, flaky)

        assertEquals(FolderImportOutcome.Installed("a"), first[0])
        assertEquals("The selected file could not be read.", failure(first[1]))
        assertEquals(listOf("a"), installer.installed)
        assertFalse("no partial copy is left", installer.holdingDir.exists())
        lost = false
        assertEquals(listOf(FolderImportOutcome.Installed("b")), import(flaky))
    }

    @Test
    fun aStreamThatEndsEarlyIsReportedAsPartlyReadNotAsADamagedFile() {
        val bytes = packBytes("a")
        for (cut in listOf(3, 2000)) {
            val outcome = import(
                FolderPackFile("a.wpack", bytes.size.toLong()) {
                    ByteArrayInputStream(bytes, 0, cut)
                },
            ).single()

            val message = failure(outcome)
            assertTrue("cut at $cut: $message", message.startsWith("Only part of the file"))
            assertEquals(emptyList<String>(), installer.installed)
            assertFalse(installer.holdingDir.exists())
        }
    }

    // Case 4: the provider is revoked while one file is read.

    @Test
    fun aRevokedProviderIsNamedForTheFileItInterrupts() {
        val revoked = { SecurityException("Permission Denial: reading documents") }
        val bytes = packBytes("a")
        val outcomes = import(
            FolderPackFile("a.wpack") { BreakingStream(bytes, 2000, revoked) },
            FolderPackFile("b.wpack") { throw revoked() },
            FolderPackFile("c.wpack") { throw FileNotFoundException("gone") },
        )

        for (outcome in outcomes.take(2)) {
            assertTrue(failure(outcome), failure(outcome).startsWith("Access to the file"))
        }
        assertEquals("The selected file could not be read.", failure(outcomes[2]))
        assertEquals(emptyList<String>(), installer.installed)
        assertFalse(installer.holdingDir.exists())
    }

    // Case 2: the run is cut off partway.

    @Test
    fun anImportCutOffWithTheProcessResumesAndInstallsNothingTwice() {
        owe()
        installer.onInstall = { if (it == "b") throw CancellationException("killed") }
        runCatching { runOwed() }
        assertEquals(listOf("a"), installer.installed)
        assertEquals("still owed", names, PendingImport.read(context)?.names)
        assertFalse("not shown as still running", FolderImportRun.state.value.running)

        newProcess()
        installer.onInstall = {}
        assertTrue(runOwed())

        assertEquals(listOf("a", "b", "c"), installer.installed)
        assertTrue(message(), message().startsWith("Installed 2 packs.\n1 was already installed."))
        assertNull(PendingImport.read(context))
    }

    @Test
    fun aSystemStopLeavesTheImportOwed() {
        owe()
        var stopped = false
        installer.onInstall = { stopped = true }

        assertFalse(runOwed { stopped })

        assertEquals(names, PendingImport.read(context)?.names)
        assertEquals(listOf("a"), installer.installed)
    }

    @Test
    fun aFileGoneBeforeTheResumeIsReportedAndStaysOwed() {
        owe()
        File(folder, "c.wpack").delete()

        assertTrue(runOwed())

        assertEquals(listOf("a", "b"), installer.installed)
        assertTrue(message(), message().contains("c.wpack: It is no longer in the folder."))
        assertEquals(listOf("c.wpack"), PendingImport.read(context)?.names)
    }

    // Case 3: the tree or card is unavailable.

    private fun assertOwedAndExplained(owed: List<String> = names) {
        assertEquals("still owed", owed, PendingImport.read(context)?.names)
        assertTrue(message(), message().contains("card") && message().contains("choose the folder"))
        assertFalse(FolderImportRun.state.value.running)
    }

    @Test
    fun aRevokedTreeBlocksTheOwedImportInsteadOfCompletingIt() {
        for (refusal in listOf(SecurityException("revoked"), IllegalArgumentException("no root"))) {
            owe()
            FakeDocuments.refusal = { refusal }
            newProcess()

            runOwed()

            assertOwedAndExplained()
        }
    }

    @Test
    fun aProviderThatAnswersNothingDoesNotCompleteTheImport() {
        owe()
        FakeDocuments.folder = null

        runOwed()

        assertOwedAndExplained()
    }

    @Test
    fun aMissingCardFolderDoesNotCompleteTheImportAndLeavesNoCopy() {
        owe(Uri.fromFile(File(context.cacheDir, "ejected")))
        File(installer.holdingDir, "folder-import").mkdirs()
        File(installer.holdingDir, "folder-import/pack-0.part").writeText("half a pack")

        runOwed()

        assertOwedAndExplained()
        assertFalse(File(installer.holdingDir, "folder-import").exists())
    }

    @Test
    fun aCardPulledDuringTheRunLeavesTheRestOwed() {
        owe()
        installer.onInstall = { FakeDocuments.refusal = { FileNotFoundException("no volume") } }

        runOwed()

        assertEquals("a", installer.installed.first())
        // Packs already copied out of the card still install.
        val left = names - installer.installed.map { "$it.wpack" }.toSet()
        if (left.isNotEmpty()) assertOwedAndExplained(left)
    }

    @Test
    fun theLastFileLostWithItsCardStaysOwed() {
        val many = (1..9).map { "p$it" }
        folder.deleteRecursively()
        folder.mkdirs()
        for (id in many) File(folder, "$id.wpack").writeBytes(packBytes(id))
        PendingImport.write(context, PendingImport(tree, many.map { "$it.wpack" }))
        installer.onInstall = { FakeDocuments.refusal = { FileNotFoundException("no volume") } }

        runOwed()

        // The copier is at most a few packs ahead when the card goes.
        assertTrue(installer.installed.toString(), installer.installed.size < many.size)
        val owed = PendingImport.read(context)
        assertNotNull(owed)
        assertEquals(many.size - installer.installed.size, owed!!.names.size)
    }

    // What the person is left with, and what they can do about it.

    private fun queued() =
        WorkManager.getInstance(context).getWorkInfosForUniqueWork("folder-import").get()

    @Test
    fun aBlockedImportIsStillReportedByTheNextProcessAndIsNotRunByItself(): Unit = runBlocking {
        owe()
        FakeDocuments.refusal = { SecurityException("revoked") }
        runOwed()
        val told = message()
        newProcess()

        val worker = TestListenableWorkerBuilder<FolderImportWorker>(context).build()
        assertEquals(ListenableWorker.Result.success(), worker.doWork())
        assertEquals(names, PendingImport.read(context)?.names)
        FolderImportRun.restore(context)

        assertEquals(told, message())
        assertTrue(FolderImportRun.state.value.unfinished)
        assertFalse(FolderImportRun.state.value.running)
        assertEquals(0, queued().size)
    }

    @Test
    fun tryingAgainOnceTheCardIsBackFinishesTheImport() {
        owe()
        FakeDocuments.folder = null
        runOwed()
        newProcess()
        FolderImportRun.restore(context)
        FakeDocuments.folder = folder

        FolderImportRun.retry(context)

        assertNull(PendingImport.read(context)?.problem)
        assertEquals(1, queued().size)
        newProcess()
        assertTrue(runOwed())
        assertEquals(listOf("a", "b", "c"), installer.installed)
        assertNull(PendingImport.read(context))
        assertFalse(FolderImportRun.state.value.unfinished)
    }

    @Test
    fun forgettingAnUnfinishedImportDropsItAndKeepsWhatItInstalled() {
        owe()
        File(folder, "c.wpack").delete()
        runOwed()

        FolderImportRun.forget(context)

        assertNull(PendingImport.read(context))
        assertEquals(FolderImportRun.State(finished = 1), FolderImportRun.state.value)
        assertEquals(listOf("a", "b"), installer.installed)
    }

    @Test
    fun anOwedImportWithNoWorkIsHandedToWorkManagerAgain() {
        // The process died after recording the import, before enqueueing it.
        owe()

        FolderImportRun.restore(context)

        assertEquals(1, queued().size)
        assertTrue(FolderImportRun.state.value.running)
        // Stop works although nothing has run yet in this process, and
        // keeps what is owed to be continued (REM-021).
        FolderImportRun.requestStop(context)
        assertEquals(Stopped.CLEAN, PendingImport.read(context)?.stopped)
        assertEquals(names, PendingImport.read(context)?.names)
    }

    @Test
    fun aRecordedProblemSurvivesBeingWrittenAndRead() {
        val pending = PendingImport(tree, names, "Installed 1 pack.\nb.wpack: No.")
        PendingImport.write(context, pending)
        assertEquals(pending, PendingImport.read(context))
    }

    @Test
    fun aSingleFileThatEndsEarlyIsNotCalledDamaged(): Unit = runBlocking {
        val bytes = packBytes("a")
        val outcome = runCatching {
            readingWholeFile(ByteArrayInputStream(bytes, 0, 3), bytes.size.toLong()) {
                installer.packIsInstalled(it)
            }
        }
        assertTrue(outcome.exceptionOrNull().toString(), outcome.exceptionOrNull() is IncompleteFileException)
        // A whole file that fails verification is still damaged.
        val damaged = runCatching {
            readingWholeFile(ByteArrayInputStream(ByteArray(80)), 80) {
                installer.packIsInstalled(it)
            }
        }
        assertTrue(damaged.exceptionOrNull() is LibraryException.VerificationFailed)
    }
}
