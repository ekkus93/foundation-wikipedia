package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PageStyleTest {
    /** The app's style follows the document's own, so that it wins. */
    @Test
    fun theAppStyleIsAddedAfterThePagesOwn() {
        val page = "<html><head><style>.a{}</style></head><body></head></body></html>"
        val styled = withAppStyle(page)
        assertTrue(styled, styled.startsWith("<html><head><style>.a{}</style><style>html{scroll-padding-bottom"))
        assertTrue(styled, styled.endsWith("</style></head><body></head></body></html>"))
        assertTrue(".foundation-image-note.foundation-image-unavailable{border:1px solid var(--rule)" in styled)
        assertEquals(1, Regex("scroll-padding-bottom").findAll(styled).count())
    }
}
