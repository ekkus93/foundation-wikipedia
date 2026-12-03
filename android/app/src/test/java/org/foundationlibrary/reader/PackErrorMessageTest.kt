package org.foundationlibrary.reader

import java.io.IOException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class PackErrorMessageTest {
    @Test
    fun anErrorThatIsNotAPackErrorIsReportedBehindTheGenericMessage() {
        val reported = mutableListOf<Throwable>()
        val error = IllegalStateException("unexpected")
        val message = packErrorMessage(error) { reported += it }
        assertEquals("Something went wrong with the offline pack.", message)
        assertEquals(1, reported.size)
        assertSame(error, reported.single())
    }

    @Test
    fun aKnownErrorIsNotReported() {
        val reported = mutableListOf<Throwable>()
        val message = packErrorMessage(IOException("unreadable")) { reported += it }
        assertEquals("The selected file could not be read.", message)
        assertTrue(reported.isEmpty())
    }

    @Test
    fun anotherFormatVersionIsNamedAndNeverCalledDamage() {
        val newer = packErrorMessage(uniffi.wiki_ffi.LibraryException.NeedsNewerApp())
        val older = packErrorMessage(uniffi.wiki_ffi.LibraryException.FormatNoLongerSupported())
        assertTrue(newer, newer.contains("newer version") && newer.contains("Update the app"))
        assertTrue(older, older.contains("older format"))
        for (text in listOf(newer, older)) assertTrue(text, !text.contains("damaged"))
        assertEquals(null, packFormatNote(uniffi.wiki_ffi.PackFormat.CURRENT))
        assertTrue(packFormatNote(uniffi.wiki_ffi.PackFormat.NEEDS_NEWER_APP)!!.contains("update the app"))
        assertTrue(packFormatNote(uniffi.wiki_ffi.PackFormat.NO_LONGER_SUPPORTED)!!.contains("current copy"))
    }
}
