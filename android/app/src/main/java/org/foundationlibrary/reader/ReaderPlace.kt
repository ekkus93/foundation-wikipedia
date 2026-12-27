package org.foundationlibrary.reader

/** What keeping the reader's place needs of the article's view. */
internal interface PlaceView {
    val contentPx: Int
    val viewportPx: Int
    fun scrollTo(y: Int)
    fun later(delayMs: Long, block: () -> Unit)
}

/**
 * The reader's place in the shown page, as the fraction of the page above the
 * view ([ReaderScroll.fraction]), put back whenever the page is laid out
 * again: turning the phone, resizing the window, or loading it after the
 * activity was recreated (REM-016.3).
 *
 * The article runs no scripts, so no element can be asked where it is; the
 * fraction holds the passage as long as the text above it reflows evenly, and
 * drifts where images above it scale differently from the text.
 */
internal class ReaderPlace(private val view: PlaceView) {
    private var fraction: Float? = null

    /** Where this class last scrolled to, until the reader scrolls elsewhere. */
    private var placed: Int? = null

    /** Counts restorings; a later one, or a touch, ends an earlier one. */
    private var turn = 0

    /** This load has been reported finished, and dealt with. */
    var finished = false

    private var touched = false
    private var jumped = false

    /** Run once, when [restore] first puts the page in its place or gives up. */
    var whenPlaced: (() -> Unit)? = null

    /** The page is being put back: its scrolling is not the reader's. */
    var restoring = false
        private set

    /**
     * The view scrolled to [y]: the fraction to remember, or null when the
     * scroll is the page being laid out again and not the reader's.
     */
    fun scrolled(y: Int): Float? {
        if (restoring || y == placed) return null
        placed = null
        return ReaderScroll.fraction(y, view.contentPx, view.viewportPx).also { fraction = it }
    }

    /** A load ended with the view at [y] and no earlier place to return to. */
    fun loaded(y: Int): Float? = if (y > 0) scrolled(y) else null

    /** The view's width changed, so the page is about to be laid out again. */
    fun widthChanged() {
        fraction?.let { restore(it) }
    }

    /** The reader is moving the page: leave it where they put it. */
    fun cancel() {
        turn++
        restoring = false
        placed = null
    }

    /** A finger is on the page: end any restoring. */
    fun touched() {
        touched = true
        cancel()
    }

    /** A link within the page moves it: nothing puts it back. */
    fun jumped() {
        jumped = true
        cancel()
        placedOnce()
    }

    /**
     * Whether the reader has moved this load of the page, now at [y], so that
     * a saved place must no longer be put over it. A touch that left the page
     * at its top moved nothing.
     */
    fun moved(y: Int): Boolean = jumped || touched && y > 0

    /** Another document: it has no place yet. */
    fun newPage() {
        cancel()
        fraction = null
        whenPlaced = null
        finished = false
        touched = false
        jumped = false
    }

    /**
     * Go to [target] once the page has a height, and again each time that
     * height changes: it can still read 0, be the old one, or be growing when
     * the view is first drawn (slow devices). Ends when it has stayed the same
     * for half a second, or after three.
     */
    fun restore(target: Float, done: () -> Unit = {}) {
        cancel()
        fraction = target
        restoring = true
        val mine = turn
        var lastPx = -1
        var steady = 0
        fun poll(attempt: Int) {
            if (mine != turn) return
            val contentPx = view.contentPx
            steady = if (contentPx == lastPx) steady + 1 else 0
            lastPx = contentPx
            val tall = contentPx > view.viewportPx
            if (tall && steady == SETTLED_POLLS) place(target, contentPx)
            if (tall && steady >= DONE_POLLS || attempt >= MAX_POLLS) {
                if (tall) place(target, contentPx)
                restoring = false
                placedOnce()
                done()
                return
            }
            view.later(POLL_MS) { poll(attempt + 1) }
        }
        poll(0)
    }

    private fun place(target: Float, contentPx: Int) {
        val y = ReaderScroll.offset(target, contentPx, view.viewportPx)
        placed = y
        view.scrollTo(y)
        placedOnce()
    }

    private fun placedOnce() {
        val told = whenPlaced ?: return
        whenPlaced = null
        told()
    }

    private companion object {
        const val POLL_MS = 50L
        const val SETTLED_POLLS = 2
        const val DONE_POLLS = 10
        const val MAX_POLLS = 60
    }
}
