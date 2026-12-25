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
        // Closed until asked for.
        assertTrue(shown, "href=\"$TOGGLE_VOLUMES_URL\" aria-expanded=\"false\">Show volumes</a>" in shown)
        assertFalse(shown, "<li>" in shown)
        val open = withImageNotice(page, banner, null, volumesOpen = true)
        assertTrue(open, "<li>Volume &quot;A&quot;</li>" in open)
        // Dismiss is the row's last action.
        assertTrue(open, open.indexOf(DISMISS_NOTICE_URL) > open.indexOf("</ul>"))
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
        assertFalse(shown, TOGGLE_VOLUMES_URL in shown)
        assertEquals(page, withImageNotice(page, null, null))
    }

    /** The volume's short name only; the notice has the rest. */
    @Test
    fun theNoteInPlaceOfAnImageIsShort() {
        fun note(text: String) = "<span class=\"foundation-image-note foundation-image-unavailable\">$text</span>"
        assertEquals(
            note("Image not installed · biology 03") + note("Image not installed"),
            withShortImageNotes(
                note("Image not installed: it is in image volume enwiki/images/biology/03.") +
                    note("Image not installed: its image volume is not installed."),
            ),
        )
        // A volume that is there but wrong keeps its explanation.
        val damaged = note("Image not installed: image volume e is installed, but its file is damaged.")
        assertEquals(damaged, withShortImageNotes(damaged))
    }
}
