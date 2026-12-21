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
        val newerVersion = packErrorMessage(uniffi.wiki_ffi.LibraryException.NewerVersionInstalled())
        assertTrue(newerVersion, newerVersion.contains("newer version") && newerVersion.contains("Nothing was changed"))
        val reported = mutableListOf<Throwable>()
        val library = packErrorMessage(uniffi.wiki_ffi.LibraryException.LibraryNeedsNewerApp()) { reported += it }
        assertTrue(library, library.contains("newer version") && library.contains("Update the app"))
        assertTrue(library, !library.contains("damaged"))
        assertTrue("named, not reported as unexpected", reported.isEmpty())
        val inUse = packErrorMessage(uniffi.wiki_ffi.LibraryException.ImagesInUse())
        assertTrue(inUse, inUse.contains("Remove those packs first"))
    }
}
