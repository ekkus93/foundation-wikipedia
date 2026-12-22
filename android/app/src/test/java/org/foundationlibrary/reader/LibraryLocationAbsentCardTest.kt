package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.File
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

/**
 * REM-009.4: a library move interrupted while its card is out waits for the
 * card, and a chosen card that is out is never replaced by a new library.
 * (Taking the A54's card out was skipped by the owner; this is the host check.)
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class LibraryLocationAbsentCardTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val prefs = context.getSharedPreferences("foundation_reader_settings", Context.MODE_PRIVATE)
    private lateinit var card: File
    private val internalLibrary get() = File(context.filesDir, LibraryLocation.LIBRARY)

    @Before
    fun setUp() {
        card = File(context.cacheDir, "card-${System.nanoTime()}")
        prefs.edit().clear().commit()
        internalLibrary.deleteRecursively()
    }

    @After
    fun tearDown() {
        prefs.edit().clear().commit()
        internalLibrary.deleteRecursively()
        card.deleteRecursively()
    }

    private fun journal(phase: String, from: File, toBase: File) = check(
        prefs.edit().putString("library_move_phase", phase)
            .putString("library_move_from", from.absolutePath)
            .putString("library_move_to", toBase.absolutePath).commit(),
    )

    private fun libraryWith(dir: File, name: String) = File(dir, name).apply {
        parentFile!!.mkdirs()
        writeText(name)
    }

    @Test
    fun aCopyToACardThatIsOutWaitsAndIsUndoneWhenItIsBack() {
        libraryWith(internalLibrary, "pack.wpack")
        journal("copying", internalLibrary, card)

        // The card is out: its folder does not exist.
        assertNull(LibraryLocation.recoverInterruptedMove(context))
        assertEquals("copying", prefs.getString("library_move_phase", null))
        assertTrue(File(internalLibrary, "pack.wpack").isFile)

        // Back in, holding the partial copy and a renamed one.
        libraryWith(File(card, "offline-library.moving"), "pack.wpack")
        libraryWith(File(card, LibraryLocation.LIBRARY), "pack.wpack")
        assertTrue(LibraryLocation.recoverInterruptedMove(context)!!.contains("undone"))
        assertFalse(File(card, "offline-library.moving").exists())
        assertFalse(File(card, LibraryLocation.LIBRARY).exists())
        assertNull(prefs.getString("library_move_phase", null))
        assertEquals("pack.wpack", File(internalLibrary, "pack.wpack").readText())
    }

    @Test
    fun aSwitchedMoveOffACardThatIsOutRemovesTheOldCopyOnlyWhenItIsBack() {
        // Moved from the card to phone storage; switched, old copy not yet removed.
        val old = File(card, LibraryLocation.LIBRARY)
        libraryWith(internalLibrary, "pack.wpack")
        prefs.edit().putString("library_volume", LibraryLocation.INTERNAL).commit()
        journal("switched", old, context.filesDir)

        // The card is out: nothing to remove yet, and the new library is kept.
        assertNull(LibraryLocation.recoverInterruptedMove(context))
        assertEquals("switched", prefs.getString("library_move_phase", null))
        assertTrue(File(internalLibrary, "pack.wpack").isFile)

        libraryWith(old, "pack.wpack")
        assertTrue(LibraryLocation.recoverInterruptedMove(context)!!.contains("finished"))
        assertFalse(old.exists())
        assertNull(prefs.getString("library_move_phase", null))
        assertEquals("pack.wpack", File(internalLibrary, "pack.wpack").readText())
    }

    @Test
    fun aChosenCardThatIsOutIsReportedAndNotReplacedByANewLibrary() {
        prefs.edit().putString("library_volume", "05D9-2CD6").putString("library_volume_name", "SD card").commit()

        val error = runCatching { LibraryLocation.libraryDir(context) }.exceptionOrNull()
        assertTrue("$error", error is LibraryUnavailableException)
        assertEquals("SD card", (error as LibraryUnavailableException).volumeName)
        assertFalse(LibraryLocation.chosen(context).available)
        // Still the card, and nothing was made on phone storage in its place.
        assertEquals("05D9-2CD6", LibraryLocation.chosenId(context))
        assertFalse(internalLibrary.exists())
    }
}
