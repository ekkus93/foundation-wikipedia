package org.foundationlibrary.reader

import android.content.Context
import android.os.Environment
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.IOException
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-004: a library move cut short by a killed process. An [Error]
 * thrown from inside the move skips its own clean-up exactly as a kill would
 * (it catches only exceptions); [LibraryLocation.recoverInterruptedMove] must
 * then leave the old location in use (or finish a move already switched)
 * and nothing in the way of the next move. The target is the removable card
 * when one is mounted (the owner's A54), otherwise the app's cache folder.
 */
@RunWith(AndroidJUnit4::class)
class LibraryMoveRecoveryTest {
    private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext
    private val prefs = context.getSharedPreferences("foundation_reader_settings", Context.MODE_PRIVATE)
    private lateinit var saved: Map<String, *>
    private lateinit var root: File
    private lateinit var from: StorageChoice
    private lateinit var to: StorageChoice
    private var onCard = false

    /** Stands in for a killed process. */
    private class Killed : Error("killed")

    @Before
    fun setUp() {
        saved = prefs.all.toMap()
        val card = context.getExternalFilesDirs(null).filterNotNull().firstOrNull {
            Environment.isExternalStorageRemovable(it) &&
                Environment.getExternalStorageState(it) == Environment.MEDIA_MOUNTED
        }
        onCard = card != null
        val stamp = System.nanoTime()
        root = File(context.cacheDir, "move-test-$stamp")
        val fromBase = File(root, "phone").apply { mkdirs() }
        val toBase = File(card ?: root, if (card != null) "move-test-$stamp" else "card").apply { mkdirs() }
        from = StorageChoice("test-from", "Test phone", fromBase, removable = false, freeBytes = Long.MAX_VALUE / 4)
        to = StorageChoice("test-to", "Test card", toBase, removable = true, freeBytes = Long.MAX_VALUE / 4)
        prefs.edit().putString("library_volume", from.id).commit()
        val library = from.libraryDir!!
        File(library, "snapshots/pack-a").mkdirs()
        File(library, "snapshots/pack-a/catalog.sqlite").writeBytes(ByteArray(300_000) { (it % 251).toByte() })
        File(library, "media/ab").mkdirs()
        File(library, "media/ab/abcdef.png").writeBytes(ByteArray(90_000) { (it % 13).toByte() })
        File(library, "saved.sqlite").writeText("saved articles")
        File(library, "staging/half").apply { parentFile!!.mkdirs(); writeText("residue") }
    }

    @After
    fun tearDown() {
        to.base?.deleteRecursively()
        root.deleteRecursively()
        prefs.edit().clear().apply {
            for ((key, value) in saved) {
                when (value) {
                    is String -> putString(key, value)
                    is Boolean -> putBoolean(key, value)
                    is Int -> putInt(key, value)
                    is Long -> putLong(key, value)
                    is Float -> putFloat(key, value)
                }
            }
        }.commit()
    }

    private fun move(
        onProgress: (Long, Long) -> Unit = { _, _ -> },
        verifyOpens: (File) -> Unit = {},
        deleteOld: (File) -> Unit = { it.deleteRecursively() },
    ) = LibraryLocation.move(context, from, to, onProgress, verifyOpens, deleteOld)

    private fun interrupted(block: () -> Unit) {
        try {
            block()
            fail("the move should have been cut short")
        } catch (_: Killed) {
        }
    }

    private fun sourceIntact() {
        val library = from.libraryDir!!
        assertEquals(300_000L, File(library, "snapshots/pack-a/catalog.sqlite").length())
        assertEquals(90_000L, File(library, "media/ab/abcdef.png").length())
        assertEquals("saved articles", File(library, "saved.sqlite").readText())
    }

    @Test
    fun killedWhileCopyingLeavesTheOldLocationAndCleansTheCopy() {
        var calls = 0
        interrupted { move(onProgress = { _, _ -> if (++calls == 2) throw Killed() }) }
        assertEquals(from.id, LibraryLocation.chosenId(context))
        assertTrue("the half copy is still there", File(to.base, "offline-library.moving").exists())

        assertEquals(
            "An interrupted move was undone; the offline data stayed where it was.",
            LibraryLocation.recoverInterruptedMove(context),
        )
        assertFalse(File(to.base, "offline-library.moving").exists())
        assertFalse(to.libraryDir!!.exists())
        assertEquals(from.id, LibraryLocation.chosenId(context))
        sourceIntact()
        assertNull("nothing left to do", LibraryLocation.recoverInterruptedMove(context))
    }

    @Test
    fun killedAfterTheCopyButBeforeTheSwitchIsUndoneAndCanMoveAgain() {
        interrupted { move(verifyOpens = { throw Killed() }) }
        // The complete copy is in place but not chosen: before, this folder
        // blocked every later move to the card.
        assertTrue(to.libraryDir!!.exists())
        assertEquals(from.id, LibraryLocation.chosenId(context))

        // Opening the library recovers first (`libraryDir` does).
        LibraryLocation.recoverInterruptedMove(context)
        assertFalse(to.libraryDir!!.exists())
        sourceIntact()

        move()
        assertEquals(to.id, LibraryLocation.chosenId(context))
        assertFalse(from.libraryDir!!.exists())
        assertEquals(300_000L, File(to.libraryDir, "snapshots/pack-a/catalog.sqlite").length())
        assertFalse("interrupted-install residue is not copied", File(to.libraryDir, "staging").exists())
    }

    @Test
    fun killedWhileRemovingTheOldCopyIsFinished() {
        interrupted {
            move(deleteOld = { old ->
                File(old, "saved.sqlite").delete()
                throw Killed()
            })
        }
        assertEquals("the switch happened", to.id, LibraryLocation.chosenId(context))
        assertTrue("part of the old copy is left", from.libraryDir!!.exists())

        assertEquals(
            "An interrupted move was finished; the old copy was removed.",
            LibraryLocation.recoverInterruptedMove(context),
        )
        assertFalse(from.libraryDir!!.exists())
        val moved = to.libraryDir!!
        assertEquals(300_000L, File(moved, "snapshots/pack-a/catalog.sqlite").length())
        assertEquals(90_000L, File(moved, "media/ab/abcdef.png").length())
        assertEquals("saved articles", File(moved, "saved.sqlite").readText())
    }

    @Test
    fun aFailedCheckAfterCopyingKeepsTheOldLocationWithNothingToRecover() {
        try {
            move(verifyOpens = { throw IOException("A pack did not verify after copying; nothing was moved.") })
            fail("the move should fail")
        } catch (error: IOException) {
            assertEquals("A pack did not verify after copying; nothing was moved.", error.message)
        }
        assertEquals(from.id, LibraryLocation.chosenId(context))
        assertFalse(to.libraryDir!!.exists())
        assertFalse(File(to.base, "offline-library.moving").exists())
        assertNull(LibraryLocation.recoverInterruptedMove(context))
        sourceIntact()
    }

    @Test
    fun theTargetIsTheCardWhenOneIsMounted() {
        // Recorded so a run's log says where the moves went.
        android.util.Log.i("LibraryMoveRecoveryTest", "target on removable card: $onCard (${to.base})")
        assertTrue(to.base!!.isDirectory)
    }
}
