package org.foundationlibrary.reader

import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type

internal const val IMAGE_AREA_TAG = "image-area"

/** What a keyboard can do to the full-screen image. */
internal interface ZoomTarget {
    fun zoomIn()
    fun zoomOut()
    fun reset()

    /**
     * Move one step (-1, 0 or 1 each way). False when the image cannot move
     * that way, so the key can move focus instead.
     */
    fun pan(right: Int, down: Int): Boolean
}

/** +, − and 0 zoom; the arrows move a zoomed image (REM-016.3, WCAG 2.1.1). */
internal fun Modifier.zoomKeys(target: () -> ZoomTarget?): Modifier = onPreviewKeyEvent { event ->
    if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
    val image = target() ?: return@onPreviewKeyEvent false
    when (event.key) {
        // "=" is the unshifted "+" key.
        Key.Plus, Key.Equals, Key.NumPadAdd, Key.ZoomIn -> image.zoomIn()
        Key.Minus, Key.NumPadSubtract, Key.ZoomOut -> image.zoomOut()
        Key.Zero, Key.NumPad0 -> image.reset()
        Key.DirectionLeft -> return@onPreviewKeyEvent image.pan(-1, 0)
        Key.DirectionRight -> return@onPreviewKeyEvent image.pan(1, 0)
        Key.DirectionUp -> return@onPreviewKeyEvent image.pan(0, -1)
        Key.DirectionDown -> return@onPreviewKeyEvent image.pan(0, 1)
        else -> return@onPreviewKeyEvent false
    }
    true
}
