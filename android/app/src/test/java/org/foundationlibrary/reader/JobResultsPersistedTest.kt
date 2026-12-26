package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * REM-021.6: what a finished import or removal had to say outlives the
 * process and the screen, until it is dismissed. On the A54 the summary of an
 * import that ended in the background was gone with the process, and a
 * removal's result with the screen.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class JobResultsPersistedTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private lateinit var installer: FakeInstaller
    private lateinit var folder: File
    private val names = listOf("a.wpack", "b.wpack")

    @Before
    fun setUp() {
        context.filesDir.mkdirs()
        folder = File(context.cacheDir, "card").apply { deleteRecursively(); mkdirs() }
        for (name in names) File(folder, name).writeBytes(packBytes(name.substringBefore('.')))
        installer = FakeInstaller(File(context.cacheDir, "library").apply { deleteRecursively() })
        PendingImport.clear(context)
        removalFile.delete()
        newProcess()
    }

    @After
    fun tearDown() {
        PendingImport.clear(context)
        removalFile.delete()
        newProcess()
    }

    /** What is left after the process is killed: only what is on disk. */
    private fun newProcess() {
        FolderImportRun.resetForTest()
        PackRemovalRun.resetForTest()
    }

    private val importFile get() = File(context.filesDir, "pending-folder-import.txt")
    private val removalFile get() = File(context.filesDir, "pack-removal-result.txt")

    private fun importAll() = runBlocking {
        PendingImport.write(context, PendingImport(Uri.fromFile(folder), names))
        FolderImportRun.run(context, installer, PendingImport.read(context)!!, { false }) {}
    }

    private fun shown() = FolderImportRun.state.value

    @Test
    fun theSummaryOfAFinishedImportIsShownByTheNextProcess() {
        assertTrue(importAll())
        val told = shown().message!!
        assertTrue(told, told.startsWith("Installed 2 packs."))

        newProcess()
        FolderImportRun.restore(context)

        assertEquals(told, shown().message)
    }

    @Test
    fun aDismissedSummaryStaysGone() {
        importAll()
        assertTrue("it can be dismissed", shown().result)

        FolderImportRun.dismissResult(context)
        assertNull(shown().message)
        newProcess()
        FolderImportRun.restore(context)

        assertNull(shown().message)
        assertFalse(importFile.exists())
    }

    @Test
    fun aSummaryIsNotAnOwedImportAndTheNextImportReplacesIt() {
        importAll()
        assertNull("nothing is owed", PendingImport.read(context))
        assertNotNull(PendingImport.readResult(context))

        PendingImport.write(context, PendingImport(Uri.fromFile(folder), names))

        assertNull(PendingImport.readResult(context))
    }

    @Test
    fun whatNeedsReviewIsStillMarkedByTheNextProcess() {
        PendingImport.writeResult(context, ImportResult("1 pack needs review.", review = 1))

        FolderImportRun.restore(context)

        assertEquals("1 pack needs review.", shown().message)
        assertTrue(shown().troubled)
    }

    @Test
    fun aBadImportRecordIsIgnoredAndCleared() {
        val bad = listOf("", "half a li", "\u0002", "\u0002x\n\u0000a", "\u00020\nplain", "\u0003" + "9\nlater")
        for (text in bad) {
            importFile.writeText(text)
            newProcess()

            FolderImportRun.restore(context)

            assertNull(text, shown().message)
            assertFalse(text, importFile.exists())
        }
    }

    private fun remove(name: String = "moon-pack", work: suspend () -> Unit = {}) =
        PackRemovalRun.start(context, "digest-$name", name, work)

    private fun removal() = PackRemovalRun.state.value

    @Test
    fun aRemovalUnderWayIsStillShownAndItsResultOutlivesTheScreen(): Unit = runBlocking {
        val mayEnd = CompletableDeferred<Unit>()
        val job = remove { mayEnd.await() }!!
        // What a screen opened again reads.
        PackRemovalRun.restore(context)
        assertEquals("moon-pack", removal().removing?.name)
        assertNull("one at a time", remove("other"))

        mayEnd.complete(Unit)
        job.join()

        assertNull(removal().removing)
        assertEquals(RemovalOutcome("Removed moon-pack.", failed = false), removal().outcome)
        assertEquals(1, removal().finished)
    }

    @Test
    fun aRemovalResultIsShownByTheNextProcessUntilDismissed(): Unit = runBlocking {
        remove()!!.join()
        newProcess()
        PackRemovalRun.restore(context)
        assertEquals(RemovalOutcome("Removed moon-pack.", failed = false), removal().outcome)

        PackRemovalRun.dismiss(context)
        newProcess()
        PackRemovalRun.restore(context)

        assertNull(removal().outcome)
    }

    @Test
    fun aFailedRemovalIsKeptAsAFailureAndTheNextRemovalReplacesIt(): Unit = runBlocking {
        remove { throw java.io.IOException("gone") }!!.join()
        newProcess()
        PackRemovalRun.restore(context)
        assertEquals(RemovalOutcome("The selected file could not be read.", failed = true), removal().outcome)

        val mayEnd = CompletableDeferred<Unit>()
        val job = remove("other") { mayEnd.await() }!!
        assertNull(removal().outcome)
        assertFalse(removalFile.exists())
        mayEnd.complete(Unit)
        job.join()
    }

    @Test
    fun aBadRemovalRecordIsIgnoredAndCleared() {
        for (text in listOf("", "1", "1\nok", "1\nma", "2\nok\nLater.", "nonsense")) {
            removalFile.writeText(text)
            newProcess()

            PackRemovalRun.restore(context)

            assertNull(text, removal().outcome)
            assertFalse(text, removalFile.exists())
        }
    }
}
