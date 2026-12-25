package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.wiki_ffi.LibraryException

/** REM-021.6: a storage error keeps its plain sentence and carries its cause. */
class ErrorTextTest {
    private val detail = "installing a pack, staging article batch 3: SQLITE_IOERR_WRITE (778)"

    @Test
    fun aStorageErrorIsItsSentenceAndThenItsDetail() {
        val message = packErrorMessage(LibraryException.Storage(detail)) { }
        assertEquals(
            listOf(
                ErrorPart("Storage error. Check free space and try again.", false),
                ErrorPart(detail, true),
            ),
            errorParts(message),
        )
    }

    @Test
    fun savingSaysNothingWasSavedBeforeTheDetail() {
        val parts = errorParts(OfflineArticleText.saveError(LibraryException.Storage(detail)))
        assertEquals(listOf(false, true), parts.map { it.isDetail })
        assertEquals(detail, parts.last().text)
    }

    @Test
    fun aSummaryOfSeveralPacksKeepsEachDetailUnderItsPack() {
        val summary = "Updated 1, failed 2.\nBiology: Storage error." + errorDetail("a") +
            "\nPhysics: Storage error." + errorDetail("b") + "\nThe old versions still work."
        assertEquals(
            listOf(
                ErrorPart("Updated 1, failed 2.\nBiology: Storage error.", false),
                ErrorPart("a", true),
                ErrorPart("Physics: Storage error.", false),
                ErrorPart("b", true),
                ErrorPart("The old versions still work.", false),
            ),
            errorParts(summary),
        )
    }

    @Test
    fun aMessageWithoutADetailIsUnchanged() {
        assertEquals("", errorDetail(""))
        assertEquals(listOf(ErrorPart("One.\nTwo.", false)), errorParts("One.\nTwo."))
    }
}
