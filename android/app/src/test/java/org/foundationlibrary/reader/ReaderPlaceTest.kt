package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** REM-016.3: the same passage after the page is laid out again. */
class ReaderPlaceTest {
    /** A page whose new height arrives some polls after the view's. */
    private class Page(override var contentPx: Int, override var viewportPx: Int) : PlaceView {
        var y = 0
        private val pending = ArrayDeque<() -> Unit>()
        var polls = 0

        /** Heights the page takes on at these polls. */
        val reflows = mutableMapOf<Int, Int>()

        override fun scrollTo(y: Int) {
            this.y = y
        }

        override fun later(delayMs: Long, block: () -> Unit) {
            pending.add(block)
        }

        fun run(steps: Int = 1000) {
            repeat(steps) {
                val next = pending.removeFirstOrNull() ?: return
                reflows[++polls]?.let { contentPx = it }
                next()
            }
        }
    }

    /** Portrait, scrolled to 4000 of 10000 by the reader. */
    private fun read(): Pair<Page, ReaderPlace> {
        val page = Page(contentPx = 10_000, viewportPx = 2_000)
        val place = ReaderPlace(page)
        page.y = 4_000
        assertEquals(0.4f, place.scrolled(4_000)!!, 1e-6f)
        return page to place
    }

    private fun turn(page: Page, place: ReaderPlace, content: Int, viewport: Int, after: Int = 3) {
        page.viewportPx = viewport
        page.reflows[page.polls + after] = content
        place.widthChanged()
    }

    @Test
    fun turningKeepsThePassageAtTheTopOfTheView() {
        val (page, place) = read()
        turn(page, place, content = 6_000, viewport = 900)
        // The view reports the clamped scroll while the page is laid out.
        assertNull(place.scrolled(1_234))
        page.run()
        assertEquals(2_400, page.y)
        turn(page, place, content = 10_000, viewport = 2_000)
        page.run()
        assertEquals(4_000, page.y)
    }

    @Test
    fun aScrollMadeBeforeThePageFinishedLoadingIsKept() {
        // The reader ignores scrolling while a document loads, so it asks
        // where the view is when the load ends.
        val page = Page(contentPx = 10_000, viewportPx = 2_000)
        val place = ReaderPlace(page)
        assertNull("nothing was scrolled", place.loaded(0))
        assertEquals(0.4f, place.loaded(4_000)!!, 1e-6f)
        turn(page, place, content = 6_000, viewport = 900)
        page.run()
        assertEquals(2_400, page.y)
    }

    @Test
    fun aLateLayoutIsFollowed() {
        val (page, place) = read()
        turn(page, place, content = 6_000, viewport = 900, after = 8)
        page.run()
        assertEquals(2_400, page.y)
    }

    @Test
    fun aPlaceTheTurnedViewCannotReachIsNotForgotten() {
        val page = Page(contentPx = 10_000, viewportPx = 1_000)
        val place = ReaderPlace(page)
        place.scrolled(8_500)
        // A taller view cannot start so far down.
        turn(page, place, content = 10_000, viewport = 2_000)
        page.run()
        assertEquals(8_000, page.y)
        assertNull("our own scroll is not the reader's", place.scrolled(8_000))
        turn(page, place, content = 10_000, viewport = 1_000)
        page.run()
        assertEquals(8_500, page.y)
    }

    @Test
    fun aTouchStopsTheRestoring() {
        val (page, place) = read()
        turn(page, place, content = 6_000, viewport = 900)
        place.cancel()
        page.y = 100
        page.run()
        assertEquals(100, page.y)
        assertEquals(100f / 10_000, place.scrolled(100)!!, 1e-6f)
    }

    @Test
    fun aNewPageStartsWithNoPlace() {
        val (page, place) = read()
        place.newPage()
        turn(page, place, content = 6_000, viewport = 900)
        page.run()
        assertEquals(4_000, page.y)
    }

    @Test
    fun aPageShorterThanTheViewStopsAsking() {
        val page = Page(contentPx = 500, viewportPx = 2_000)
        val place = ReaderPlace(page)
        place.restore(0.5f)
        page.run(steps = 1_000)
        assertEquals(0, page.y)
        assert(page.polls < 100) { "${page.polls} polls" }
    }

    @Test
    fun aJumpEndsRestoringAndTellsWhoWaitsForThePlace() {
        val page = Page(contentPx = 10_000, viewportPx = 2_000)
        val place = ReaderPlace(page)
        var told = 0
        place.whenPlaced = { told++ }
        place.restore(0.4f)
        place.jumped()
        page.y = 7_000
        page.run()
        assertEquals(7_000, page.y)
        assertEquals(1, told)
        assertEquals(0.7f, place.scrolled(7_000)!!, 1e-6f)
    }

    @Test
    fun aPageIsMovedByAJumpOrByATouchThatScrolledItUntilTheNextLoad() {
        val place = ReaderPlace(Page(contentPx = 10_000, viewportPx = 2_000))
        assertFalse(place.moved(500))
        place.touched()
        assertFalse(place.moved(0))
        assertTrue(place.moved(500))
        place.finished = true
        place.newPage()
        assertFalse(place.finished)
        assertFalse(place.moved(500))
        place.jumped()
        assertTrue(place.moved(0))
    }
}

