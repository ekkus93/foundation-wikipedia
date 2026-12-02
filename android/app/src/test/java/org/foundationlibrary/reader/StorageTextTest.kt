package org.foundationlibrary.reader

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StorageTextTest {
    @Test
    fun aChoiceSaysWhereItIsAndHowMuchIsFree() {
        val card = StorageChoice("1234-ABCD", "SD card", File("/storage/1234-ABCD/x"), true, 2_500_000_000)
        assertEquals("SD card · 2.5 GB free", StorageText.choiceLine(card))
        assertEquals(File("/storage/1234-ABCD/x/offline-library"), card.libraryDir)
        val out = card.copy(base = null, freeBytes = 0)
        assertFalse(out.available)
        assertEquals(null, out.libraryDir)
        assertTrue(StorageText.choiceLine(out).contains("not available"))
    }

    @Test
    fun aMissingCardIsUnavailableNeverDamaged() {
        val text = StorageText.unavailable("SD card")
        assertTrue(text.contains("not available"))
        assertTrue(text.contains("kept"))
        assertFalse(text.contains("damaged"))
        val error = packErrorMessage(LibraryUnavailableException("SD card")) { }
        assertTrue(error.contains("SD card, which is not available"))
        assertFalse(error.contains("could not be read"))
        assertTrue(StorageText.moved("SD card", 20_000_000).contains("20 MB"))
    }
}
