package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PageStyleTest {
    private val page =
        "<html><head><style>.a{}</style></head><body><h1>T</h1><p class=\"revision\">R</p>" +
            "<main><p>Text</p></main></body></html>"

    /** The app's style follows the document's own, so that it wins. */
    @Test
    fun theAppStyleIsAddedAfterThePagesOwn() {
        val styled = withAppStyle(page, 96)
        assertTrue(styled, styled.startsWith("<html><head><style>.a{}</style><style>body{padding-bottom:96px}"))
        assertTrue(styled, "html{scroll-padding-bottom:96px}" in styled)
        assertTrue(styled, ":root.dark ::selection{" in styled)
        assertTrue(".foundation-image-note.foundation-image-unavailable{border:1px solid var(--rule)" in styled)
    }

    /** The last line can always be scrolled clear of the floating toolbar. */
    @Test
    fun thePagesBottomPaddingClearsTheMeasuredToolbar() {
        assertEquals(96, pageBottomPaddingDp(0f))
        assertEquals(96, pageBottomPaddingDp(84f))
        assertEquals(97, pageBottomPaddingDp(84.5f))
        assertEquals(132, pageBottomPaddingDp(120f))
    }

    @Test
    fun theImagesNoticeSitsUnderTheTitleBeforeTheText() {
        val banner = ImageAvailabilityText.ArticleBanner("2 images <missing>.", listOf("Volume \"A\""))
        val shown = withImageNotice(page, banner, "Left out of this pack: map (1).")
        val notice = shown.indexOf("<aside")
        assertTrue(shown, notice > shown.indexOf("class=\"revision\"") && notice < shown.indexOf("<main>"))
        assertTrue(shown, "aria-label=\"Images not available\"" in shown)
        assertTrue(shown, "<p>2 images &lt;missing&gt;.</p>" in shown)
        assertTrue(shown, "<li>Volume &quot;A&quot;</li>" in shown)
        assertTrue(shown, "<span class=\"shut\">Show volumes</span><span class=\"open\">Hide volumes</span>" in shown)
        // Dismiss is the row's last action.
        assertTrue(shown, shown.indexOf(DISMISS_NOTICE_URL) > shown.indexOf("</details>"))
        assertTrue(shown, "href=\"$MANAGE_IMAGES_URL\">Manage image volumes</a>" in shown)
        assertTrue(shown, "href=\"$DISMISS_NOTICE_URL\"" in shown)
        assertTrue(shown, "Left out of this pack: map (1)." in shown)
    }

    /** What a pack left out has no volumes and nothing to manage. */
    @Test
    fun theOmittedLineAloneOffersOnlyToDismiss() {
        val shown = withImageNotice(page, null, "Left out of this pack: map (1).")
        assertTrue(shown, DISMISS_NOTICE_URL in shown)
        assertFalse(shown, MANAGE_IMAGES_URL in shown)
        assertFalse(shown, "<details>" in shown)
        assertEquals(page, withImageNotice(page, null, null))
    }
}
