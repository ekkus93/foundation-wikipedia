@file:OptIn(ExperimentalFoundationApi::class)

package org.foundationlibrary.reader

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.onFocusedBoundsChanged
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.unit.dp

private val RING_WIDTH = 3.dp
private val RING_GAP = 2.dp

/**
 * REM-016.3, WCAG 2.4.7: an outline round whatever has keyboard or D-pad
 * focus inside this node. Material shows focus only as a faint tint of the
 * control, so the outline is drawn here, once per window, over everything:
 * 3 dp of the theme's ink, 2 dp outside the control (inside it at the
 * window's edge). Nothing is drawn while the screen is being touched.
 */
fun Modifier.focusRing(): Modifier = composed {
    val color = MaterialTheme.colorScheme.primary
    val input = LocalInputModeManager.current
    var own by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var focused by remember { mutableStateOf<Rect?>(null) }
    onGloballyPositioned { own = it }
        .onFocusedBoundsChanged { child ->
            val root = own
            focused = if (child != null && child.isAttached && root != null && root.isAttached) {
                root.localBoundingBoxOf(child)
            } else {
                null
            }
        }
        .drawWithContent {
            drawContent()
            val bounds = focused ?: return@drawWithContent
            // Clipped away entirely: scrolled out of sight.
            if (input.inputMode != InputMode.Keyboard || bounds.isEmpty) return@drawWithContent
            val width = RING_WIDTH.toPx()
            // The stroke is centred on its rectangle.
            val out = RING_GAP.toPx() + width / 2
            val ring = bounds.inflate(out).intersect(Rect(0f, 0f, size.width, size.height).deflate(width / 2))
            drawRoundRect(
                color = color,
                topLeft = ring.topLeft,
                size = ring.size,
                cornerRadius = CornerRadius(10.dp.toPx()),
                style = Stroke(width),
            )
        }
}
