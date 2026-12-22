package org.foundationlibrary.reader

/** What keeping the reader's place needs of the article's view. */
internal interface PlaceView {
    val contentPx: Int
    val viewportPx: Int
    fun scrollTo(y: Int)
    fun later(delayMs: Long, block: () -> Unit)
}

internal class ReaderPlace(private val view: PlaceView) {
    fun scrolled(y: Int): Float? = ReaderScroll.fraction(y, view.contentPx, view.viewportPx)
    fun widthChanged() {}
    fun restore(fraction: Float) {}
    fun cancel() {}
    fun newPage() {}
}
