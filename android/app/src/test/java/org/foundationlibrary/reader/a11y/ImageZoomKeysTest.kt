package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.IMAGE_AREA_TAG
import org.foundationlibrary.reader.ImageViewer
import org.foundationlibrary.reader.ZoomTarget
import org.foundationlibrary.reader.zoomKeys
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3, WCAG 2.1.1: the full-screen image zooms and pans from the keyboard. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ImageZoomKeysTest {
    @get:Rule
    val compose = createComposeRule()

    private val done = mutableListOf<String>()

    private val image = object : ZoomTarget {
        override fun zoomIn() { done += "in" }
        override fun zoomOut() { done += "out" }
        override fun reset() { done += "reset" }
        override fun pan(right: Int, down: Int): Boolean {
            done += "pan $right $down"
            return true
        }
    }

    private fun press(keys: List<Key>): List<String> {
        val focus = FocusRequester()
        compose.setContent {
            Box(Modifier.size(100.dp).testTag("image").zoomKeys { image }.focusRequester(focus).focusable())
        }
        compose.runOnIdle { focus.requestFocus() }
        compose.onNodeWithTag("image").performKeyInput { keys.forEach { pressKey(it) } }
        return done
    }

    @Test
    fun plusMinusAndZeroZoom() {
        assertEquals(
            listOf("in", "in", "in", "out", "out", "reset", "reset"),
            press(listOf(Key.Plus, Key.Equals, Key.NumPadAdd, Key.Minus, Key.NumPadSubtract, Key.Zero, Key.NumPad0)),
        )
    }

    @Test
    fun arrowsPan() {
        assertEquals(
            listOf("pan -1 0", "pan 1 0", "pan 0 -1", "pan 0 1"),
            press(listOf(Key.DirectionLeft, Key.DirectionRight, Key.DirectionUp, Key.DirectionDown)),
        )
    }

    @Test
    fun theOpenedImageHasKeyboardFocus() {
        compose.setContent { AppTheme { ImageViewer("0".repeat(64), library = null, onClose = {}) } }
        compose.waitForIdle()
        compose.onNodeWithTag(IMAGE_AREA_TAG).assertIsFocused()
    }
}
