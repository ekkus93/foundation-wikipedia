package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ImageViewerBackgroundTest {
    private val digest = "a".repeat(64)

    @Test
    fun theViewerBackgroundIsTheThemeColourAsOpaqueCss() {
        assertEquals("#fbf8f1", viewerBackgroundCss(0xFFFBF8F1.toInt()))
        assertEquals("#000000", viewerBackgroundCss(0xFF000000.toInt()))
        assertEquals("#1a1c20", viewerBackgroundCss(0x801A1C20.toInt()))
    }

    @Test
    fun theViewerPageUsesTheGivenBackgroundAndRejectsAnythingElse() {
        assertTrue("background:#1a1c20}" in ReaderLinks.viewerDocument(digest, "#1a1c20"))
        assertTrue("background:#fff}" in ReaderLinks.viewerDocument(digest))
        // A transparent diagram stays legible on a dark viewer page.
        assertTrue("img{display:block;width:100%;height:auto;background:#fff}" in ReaderLinks.viewerDocument(digest, "#1a1c20"))
        for (bad in listOf("red", "#fff;}</style>", "url(x)")) {
            val failed = runCatching { ReaderLinks.viewerDocument(digest, bad) }.isFailure
            assertTrue(bad, failed)
        }
    }
}
