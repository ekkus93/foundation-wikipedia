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
    private fun saved(images: ULong = 3uL, revision: ULong = 1383416967uL) = SavedArticleInfo(
        project = "enwiki",
        pageId = 251366uL,
        revisionId = revision,
        title = "Hypotenuse",
        savedAt = 1764633600uL,
        images = images,
        totalBytes = 48_200uL,
    )

    private fun status(
        availability: OfflineAvailability,
        saved: SavedArticleInfo? = null,
        packAddsImages: Boolean = false,
    ) =
        ArticleOfflineStatus(
            availability = availability,
            label = "label",
            description = "description",
            packRevision = if (availability == OfflineAvailability.PACK_OWNED) 7001uL else null,
            saved = saved,
            packAddsImages = packAddsImages,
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
    fun aPageReadOnlineOrFromASavedCopyIsSavedFromWikipedia() {
        fun offer(status: ArticleOfflineStatus, online: Boolean = true) =
            OfflineArticleText.saveOffer(status, online)
        val save = SaveOffer("Save offline", fromPack = false, done = false)
        val update = SaveOffer("Update saved copy", fromPack = false, done = false)
        assertEquals(save, offer(status(OfflineAvailability.ONLINE_ONLY)))
        assertEquals(save, offer(status(OfflineAvailability.CACHED_ONLY)))
        assertEquals(update, offer(status(OfflineAvailability.SAVED, saved())))
        // A saved copy being read, with no pack holding the page.
        assertEquals(update, offer(status(OfflineAvailability.SAVED, saved()), online = false))
        // A pack also holds it, but the page shown is the online one.
        assertEquals(save, offer(status(OfflineAvailability.PACK_OWNED)))
    }

    @Test
    fun anArticleReadFromAPackOffersSaveFromThePack() {
        fun offer(saved: SavedArticleInfo?) =
            OfflineArticleText.saveOffer(status(OfflineAvailability.PACK_OWNED, saved), online = false)
        assertEquals(SaveOffer("Save offline", fromPack = true, done = false), offer(null))
        assertEquals(SaveOffer("Saved", fromPack = true, done = true), offer(saved(revision = 7001uL)))
        assertEquals(SaveOffer("Update saved copy", fromPack = true, done = false), offer(saved()))
        // Images the saved copy lacks have been installed since.
        assertEquals(
            SaveOffer("Update saved copy", fromPack = true, done = false),
            OfflineArticleText.saveOffer(
                status(OfflineAvailability.PACK_OWNED, saved(revision = 7001uL), packAddsImages = true),
                false,
            ),
        )
    }

    @Test
    fun theSaveMessageReportsMeasuredSizeAndSharedImages() {
        assertEquals(
            "Saved offline: 48 KB with 3 images · revision 1383416967.",
            OfflineArticleText.saved(SaveOutcome(saved(), 50_000uL, 0uL, null, 0uL)),
        )
        assertEquals(
            "Updated offline: 48 KB with 3 images · revision 1383416967. " +
                "40 KB of images were already stored and not saved twice.",
            OfflineArticleText.saved(SaveOutcome(saved(), 50_000uL, 40_000uL, 1383416967uL, 0uL)),
        )
        assertEquals(
            "Updated offline: 48 KB with 3 images · revision 1383416967. It replaced revision 1. " +
                "2 images are not on this device and were not saved.",
            OfflineArticleText.saved(SaveOutcome(saved(), 0uL, 0uL, 1uL, 2uL)),
        )
    }

    @Test
    fun everyFailureSaysNothingWasSavedOrWhy() {
        for (error in listOf(
            LibraryException.Network(),
            LibraryException.Cancelled(),
            LibraryException.Storage("saving an article: SQLITE_FULL (13)"),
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
