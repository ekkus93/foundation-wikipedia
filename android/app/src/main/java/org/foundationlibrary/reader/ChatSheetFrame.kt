package org.foundationlibrary.reader

import androidx.compose.foundation.BorderStroke
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.foundation.focusGroup
import android.provider.Settings
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** The chat sheet's height at each state, in pixels of the space it opens in. */
data class ChatSheetAnchors(val peek: Float, val half: Float, val full: Float) {
    fun of(height: ChatSheetHeight): Float = when (height) {
        ChatSheetHeight.PEEK -> peek
        ChatSheetHeight.HALF -> half
        ChatSheetHeight.FULL -> full
    }

    /**
     * Where a drag released at [heightPx] settles: a fling (upward velocity
     * is positive here) moves one step that way, otherwise the nearest state.
     */
    fun settle(heightPx: Float, velocityPx: Float, flingPx: Float): ChatSheetHeight {
        val ordered = ChatSheetHeight.entries.sortedBy { of(it) }
        if (velocityPx > flingPx) return ordered.firstOrNull { of(it) > heightPx } ?: ordered.last()
        if (velocityPx < -flingPx) return ordered.lastOrNull { of(it) < heightPx } ?: ordered.first()
        return ordered.minBy { kotlin.math.abs(of(it) - heightPx) }
    }

    companion object {
        val PEEK_HEIGHT: Dp = 152.dp

        /** Larger text needs a taller lowered sheet to show its title and status. */
        fun peekHeight(fontScale: Float): Dp = PEEK_HEIGHT + 96.dp * (fontScale - 1f).coerceAtLeast(0f)

        /** "Half" grows with the text size, so the question and buttons still fit. */
        /**
         * [short]: a window too low to divide (a phone on its side). Half
         * then takes all of it, so that what the sheet offers is in view
         * without dragging.
         */
        fun forSpace(spacePx: Float, peekPx: Float, fontScale: Float = 1f, short: Boolean = false): ChatSheetAnchors {
            val peek = peekPx.coerceAtMost(spacePx)
            val part = if (short) 1f else (fontScale / 2).coerceIn(0.5f, 0.85f)
            return ChatSheetAnchors(peek, (spacePx * part).coerceAtLeast(peek), spacePx.coerceAtLeast(peek))
        }

        /** Under this much space the sheet does not stop half way. */
        val SHORT_SPACE: Dp = 480.dp
    }
}

/** How strong the drag handle is drawn: 3:1 against the sheet. */
internal const val CHAT_HANDLE_ALPHA = 0.7f

private fun ChatSheetHeight.label() = when (this) {
    ChatSheetHeight.PEEK -> "collapsed"
    ChatSheetHeight.HALF -> "half height"
    ChatSheetHeight.FULL -> "full height"
}

/**
 * A non-modal bottom sheet with peek, half and full heights over the reader
 * (MOB-003). Its content stays composed at every height, so a request in
 * flight continues while the sheet is lowered. Drag the handle to resize, or
 * tap it to step up; TalkBack offers Expand/Collapse actions on it. Motion is
 * skipped when the system turns animations off. [hidden] keeps it composed
 * but invisible and inert (under Settings).
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun ChatSheetFrame(
    height: ChatSheetHeight,
    onHeight: (ChatSheetHeight) -> Unit,
    modifier: Modifier = Modifier,
    hidden: Boolean = false,
    content: @Composable (compact: Boolean) -> Unit,
) {
    val context = LocalContext.current
    val density = LocalDensity.current
    val fontScale = density.fontScale
    val reduceMotion = remember {
        Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
    }
    val cover = if (hidden) {
        // Invisible, silent to accessibility, out of the keyboard's reach and
        // ignoring touches.
        Modifier.focusProperties { enter = { FocusRequester.Cancel } }.focusGroup().alpha(0f).clearAndSetSemantics {}.pointerInput(Unit) {
            awaitPointerEventScope {
                while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
            }
        }
    } else {
        Modifier
    }
    BoxWithConstraints(
        modifier = modifier.fillMaxSize().then(cover).imePadding(),
        contentAlignment = Alignment.BottomCenter,
    ) {
        val space = constraints.maxHeight.toFloat()
        val anchors = ChatSheetAnchors.forSpace(
            space,
            with(density) { ChatSheetAnchors.peekHeight(fontScale).toPx() },
            fontScale,
            short = space < with(density) { ChatSheetAnchors.SHORT_SPACE.toPx() },
        )
        // Where half is all there is, the handle steps between it and the
        // lowered sheet.
        val twoSteps = anchors.half >= anchors.full
        val up = when {
            height == ChatSheetHeight.PEEK -> ChatSheetHeight.HALF
            height == ChatSheetHeight.HALF && !twoSteps -> ChatSheetHeight.FULL
            else -> null
        }
        val down = when {
            height == ChatSheetHeight.PEEK -> null
            height == ChatSheetHeight.FULL && !twoSteps -> ChatSheetHeight.HALF
            else -> ChatSheetHeight.PEEK
        }
        var dragging by remember { mutableStateOf(false) }
        var dragged by remember { mutableFloatStateOf(0f) }
        // Typing at half height would leave too little room above the
        // keyboard, so the sheet uses all of it while the keyboard is open.
        val typing = WindowInsets.ime.getBottom(density) > 0
        val shown = if (typing && height != ChatSheetHeight.PEEK) ChatSheetHeight.FULL else height
        val target = if (dragging) dragged else anchors.of(shown)
        val animated by animateDpAsState(
            targetValue = with(density) { target.toDp() },
            animationSpec = if (dragging || reduceMotion) snap() else spring(dampingRatio = 1f, stiffness = 700f),
            label = "chat sheet height",
        )
        val drag = rememberDraggableState { delta ->
            dragged = (dragged - delta).coerceIn(anchors.peek, anchors.full)
        }
        val flingPx = with(density) { 600.dp.toPx() }
        Surface(
            modifier = Modifier.fillMaxWidth().height(animated),
            shape = RoundedCornerShape(topStart = 24.dp, topEnd = 24.dp),
            color = MaterialTheme.colorScheme.surfaceContainerLowest,
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
            shadowElevation = 8.dp,
        ) {
            Column {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        // 48 dp: the minimum touch target.
                        .height(48.dp)
                        .draggable(
                            state = drag,
                            orientation = Orientation.Vertical,
                            onDragStarted = {
                                dragged = anchors.of(shown)
                                dragging = true
                            },
                            onDragStopped = { velocity ->
                                dragging = false
                                // Screen velocity is positive downward.
                                onHeight(anchors.settle(dragged, -velocity, flingPx))
                            },
                        )
                        .clickable(role = Role.Button) {
                            // Up a step, and from the top back down one.
                            onHeight(up ?: down!!)
                        }
                        .semantics {
                            contentDescription = "Chat sheet size"
                            stateDescription =
                                (if (twoSteps && height == ChatSheetHeight.HALF) ChatSheetHeight.FULL else height).label()
                            customActions = buildList {
                                up?.let { next -> add(CustomAccessibilityAction("Expand") { onHeight(next); true }) }
                                down?.let { next -> add(CustomAccessibilityAction("Collapse") { onHeight(next); true }) }
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        Modifier
                            .padding(vertical = 12.dp)
                            .size(width = 32.dp, height = 4.dp)
                            .background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = CHAT_HANDLE_ALPHA), RoundedCornerShape(2.dp)),
                    )
                }
                content(height == ChatSheetHeight.PEEK && !dragging)
            }
        }
    }
}
