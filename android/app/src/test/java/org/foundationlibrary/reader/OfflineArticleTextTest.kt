package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.ArticleOfflineStatus
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OfflineAvailability
import uniffi.wiki_ffi.SaveOutcome
import uniffi.wiki_ffi.SavedArticleInfo

class OfflineArticleTextTest {
    private fun saved(images: ULong = 3uL) = SavedArticleInfo(
        project = "enwiki",
        pageId = 251366uL,
        revisionId = 1383416967uL,
        title = "Hypotenuse",
        savedAt = 1764633600uL,
        images = images,
        totalBytes = 48_200uL,
    )

    private fun status(availability: OfflineAvailability, saved: SavedArticleInfo? = null) =
        ArticleOfflineStatus(
            availability = availability,
            label = "label",
            description = "description",
            packRevision = if (availability == OfflineAvailability.PACK_OWNED) 7001uL else null,
            saved = saved,
        )

    @Test
    fun sizesReadNaturally() {
        assertEquals("0 bytes", OfflineArticleText.bytes(0))
        assertEquals("1 byte", OfflineArticleText.bytes(1))
        assertEquals("999 bytes", OfflineArticleText.bytes(999))
        assertEquals("4.2 KB", OfflineArticleText.bytes(4_200))
        assertEquals("48 KB", OfflineArticleText.bytes(48_200))
        assertEquals("1.5 MB", OfflineArticleText.bytes(1_500_000))
        assertEquals("3.2 GB", OfflineArticleText.bytes(3_200_000_000))
        assertEquals("48 KB with 3 images · revision 1383416967", OfflineArticleText.summary(saved()))
        assertTrue(OfflineArticleText.summary(saved(images = 1uL)).contains("1 image "))
    }

    @Test
    fun aPackArticleIsManagedWithItsPack() {
        assertEquals("Save offline", OfflineArticleText.saveLabel(status(OfflineAvailability.ONLINE_ONLY)))
        assertEquals("Save offline", OfflineArticleText.saveLabel(status(OfflineAvailability.CACHED_ONLY)))
        assertEquals("Update saved copy", OfflineArticleText.saveLabel(status(OfflineAvailability.SAVED, saved())))
        assertNull(OfflineArticleText.saveLabel(status(OfflineAvailability.PACK_OWNED)))
        assertEquals(
            "Update saved copy",
            OfflineArticleText.saveLabel(status(OfflineAvailability.PACK_OWNED, saved())),
        )
    }

    @Test
    fun theSaveMessageReportsMeasuredSizeAndSharedImages() {
        assertEquals(
            "Saved offline: 48 KB with 3 images · revision 1383416967.",
            OfflineArticleText.saved(SaveOutcome(saved(), 50_000uL, 0uL, null)),
        )
        assertEquals(
            "Updated offline: 48 KB with 3 images · revision 1383416967. " +
                "40 KB of images were already stored and not saved twice.",
            OfflineArticleText.saved(SaveOutcome(saved(), 50_000uL, 40_000uL, 1383416967uL)),
        )
    }

    @Test
    fun everyFailureSaysNothingWasSavedOrWhy() {
        for (error in listOf(
            LibraryException.Network(),
            LibraryException.Cancelled(),
            LibraryException.Storage(),
        )) {
            assertTrue(error.toString(), OfflineArticleText.saveError(error).contains("Nothing was saved"))
        }
        for (error in listOf(
            LibraryException.MediaInvalid(),
            LibraryException.ArticleTooComplex(),
            LibraryException.VerificationFailed(),
        )) {
            assertTrue(error.toString(), OfflineArticleText.saveError(error).contains("not saved"))
        }
    }
}
