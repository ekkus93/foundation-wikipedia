package org.foundationlibrary.reader

/** Where the reader's colours must already match before any page has drawn. */
object ReaderBackground {
    const val LIGHT = 0xFFFBF8F1.toInt()
    const val DARK = 0xFF1B1D21.toInt()

    fun argb(dark: Boolean): Int = if (dark) DARK else LIGHT
}

/**
 * Back is offered to one owner. The reader steps through its article history
 * only when nothing sits above it: with the chat sheet, the actions menu or
 * Settings open, the shell's own handler closes or lowers that first, so the
 * article underneath is not navigated away from.
 */
fun readerOwnsBack(hidden: Boolean, canGoBack: Boolean, overlayOpen: Boolean): Boolean =
    !hidden && canGoBack && !overlayOpen
