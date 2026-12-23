package org.foundationlibrary.reader

import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * On the owner's A54 the viewer drew the image at full width at the top of
 * an otherwise empty screen. WebView zooms and pans about the middle of the
 * view, so "+" moved the picture off the top and the arrow keys panned into
 * blank space. The page must be exactly the screen, with the whole image
 * fitted inside it and centred.
 */
class ImageViewerLayoutTest {
    private val page = ReaderLinks.viewerDocument("a".repeat(64), "#1a1c20")
    private val style = page.substringAfter("<style>").substringBefore("</style>")

    @Test
    fun thePageIsExactlyTheScreen() {
        assertTrue(style, "html,body{margin:0;height:100%;" in style)
    }

    @Test
    fun theImageIsCentredInBothDirections() {
        assertTrue(style, "display:flex;align-items:center;justify-content:center" in style)
    }

    @Test
    fun theWholeImageFitsAtTheStartingZoom() {
        val img = style.substringAfter("img{").substringBefore("}")
        // Small pack thumbnails still fill the width...
        assertTrue(img, "width:100%;height:auto" in img)
        // ...but a tall image is held to the screen's height, unstretched.
        assertTrue(img, "max-height:100%;object-fit:contain" in img)
    }
}
