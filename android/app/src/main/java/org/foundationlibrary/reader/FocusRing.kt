package org.foundationlibrary.reader

import android.view.View
import android.view.ViewTreeObserver
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusEventModifierNode
import androidx.compose.ui.focus.FocusState
import androidx.compose.ui.focus.FocusTargetModifierNode
import androidx.compose.ui.focus.Focusability
import androidx.compose.ui.focus.getFocusedRect
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.ContentDrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.InputModeManager
import androidx.compose.ui.node.CompositionLocalConsumerModifierNode
import androidx.compose.ui.node.DelegatingNode
import androidx.compose.ui.node.DrawModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.TraversableNode
import androidx.compose.ui.node.TraversableNode.Companion.TraverseDescendantsAction
import androidx.compose.ui.node.currentValueOf
import androidx.compose.ui.node.invalidateDraw
import androidx.compose.ui.node.requireView
import androidx.compose.ui.node.traverseDescendants
import androidx.compose.ui.platform.InspectorInfo
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.unit.dp

private val RING_WIDTH = 3.dp
private val RING_GAP = 2.dp
private val RING_EDGE = 1.dp

/** Follows a button's 14 dp corners at this distance outside it. */
private val RING_CORNER = 16.dp

/**
 * REM-016.3, WCAG 2.4.7: an outline round whatever has keyboard or D-pad
 * focus inside this node. Material shows focus only as a faint tint of the
 * control, so the outline is drawn here, once per window, over everything:
 * 3 dp of the theme's `primary`, 2 dp outside the control (inside it at
 * the window's edge), edged with 1 dp of `onPrimary` so that it still shows
 * on the dark hero card in the light theme. Nothing is drawn while the screen
 * is being touched, or round a text field (see [typingFocus]).
 */
fun Modifier.focusRing(): Modifier = composed {
    this then FocusRingElement(MaterialTheme.colorScheme.primary)
}

/**
 * For every text field: while the field itself has focus the outline above is
 * not drawn round it. A field being typed in shows its own border turned to
 * ink, at least 1.5 dp, which is its visible focus (WCAG 2.4.7). The controls
 * inside a field (the search button, the source chip) are still outlined.
 * Typing on the on-screen keyboard can put the window in keyboard mode, so
 * the input mode cannot tell typing from moving about with keys.
 */
fun Modifier.typingFocus(): Modifier = this then TypingFieldElement

private const val TYPING_FIELD = "org.foundationlibrary.reader.typingField"

private data object TypingFieldElement : ModifierNodeElement<TypingFieldNode>() {
    override fun create() = TypingFieldNode()

    override fun update(node: TypingFieldNode) = Unit

    override fun InspectorInfo.inspectableProperties() {
        name = "typingFocus"
    }
}

private class TypingFieldNode : Modifier.Node(), FocusEventModifierNode, TraversableNode {
    override val traverseKey: Any = TYPING_FIELD

    /** The field itself, not a control inside it. */
    var focused = false
        private set

    override fun onFocusEvent(focusState: FocusState) {
        focused = focusState.isFocused
    }

    override fun onReset() {
        focused = false
    }
}

private data class FocusRingElement(val color: Color) : ModifierNodeElement<FocusRingNode>() {
    override fun create() = FocusRingNode(color)

    override fun update(node: FocusRingNode) {
        node.color = color
        node.invalidateDraw()
    }

    override fun InspectorInfo.inspectableProperties() {
        name = "focusRing"
        properties["color"] = color
    }
}

/**
 * Compose no longer reports where focus is as it moves, only on request. So
 * after every frame the window draws (which a focus move or a scroll causes)
 * the focused rectangle is asked for again, and the ring redrawn if it moved.
 */
private class FocusRingNode(var color: Color) :
    DelegatingNode(), DrawModifierNode, CompositionLocalConsumerModifierNode {
    // Never focused itself: it only asks which part of its content is.
    private val target = delegate(FocusTargetModifierNode(focusability = Focusability.Never))
    private var view: View? = null
    private var drawn: Rect? = null

    private val check = Runnable {
        if (isAttached && ringBounds() != drawn) invalidateDraw()
    }

    // Runs before the frame is laid out; the check is posted to run after it.
    private val onFrame = ViewTreeObserver.OnPreDrawListener {
        view?.run {
            removeCallbacks(check)
            post(check)
        }
        true
    }

    override fun onAttach() {
        view = requireView().also { it.viewTreeObserver.addOnPreDrawListener(onFrame) }
    }

    override fun onDetach() {
        view?.run {
            removeCallbacks(check)
            viewTreeObserver.removeOnPreDrawListener(onFrame)
        }
        view = null
        drawn = null
    }

    /** The focused control, or null when there is no ring to draw. */
    private fun ringBounds(): Rect? {
        val input: InputModeManager = currentValueOf(LocalInputModeManager)
        if (input.inputMode != InputMode.Keyboard || typingInAField()) return null
        // Empty: scrolled out of sight.
        return target.getFocusedRect()?.takeUnless { it.isEmpty }
    }

    private fun typingInAField(): Boolean {
        var typing = false
        traverseDescendants(TYPING_FIELD) { node ->
            if (node is TypingFieldNode && node.focused) {
                typing = true
                TraverseDescendantsAction.CancelTraversal
            } else {
                TraverseDescendantsAction.ContinueTraversal
            }
        }
        return typing
    }

    override fun ContentDrawScope.draw() {
        drawContent()
        val bounds = ringBounds()
        drawn = bounds
        if (bounds == null) return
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
