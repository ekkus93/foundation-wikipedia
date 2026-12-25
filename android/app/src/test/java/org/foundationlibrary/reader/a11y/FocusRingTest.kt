package org.foundationlibrary.reader.a11y

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.view.View
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.InkAndPaperDark
import org.foundationlibrary.reader.InkAndPaperLight
import org.foundationlibrary.reader.InkButton
import org.foundationlibrary.reader.focusRing
import org.foundationlibrary.reader.typingFocus
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * REM-016.3, WCAG 2.4.7: the focused control is outlined. The outline lies
 * outside the control, and differs by at least 3:1 from what was there.
 */
@OptIn(ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class FocusRingTest {
    @get:Rule
    val compose = createComposeRule()

    private fun changedPixelsLeftOfTheButton(scheme: ColorScheme, mode: InputMode): List<Double> {
        val requester = FocusRequester()
        lateinit var request: () -> Unit
        lateinit var view: View
        val elsewhere = FocusRequester()
        compose.setContent {
            view = LocalView.current
            val input = LocalInputModeManager.current
            request = { input.requestInputMode(mode) }
            AppTheme(scheme = scheme) {
                Box(Modifier.size(240.dp, 120.dp).focusRing(), Alignment.Center) {
                    Box(Modifier.align(Alignment.TopEnd).size(16.dp).focusRequester(elsewhere).focusable())
                    InkButton(onClick = {}, modifier = Modifier.size(120.dp, 48.dp).focusRequester(requester)) {
                        Text("Send")
                    }
                }
            }
        }
        compose.runOnIdle { request() }
        // Start with focus elsewhere: something always has it with a keyboard.
        compose.runOnIdle { elsewhere.requestFocus() }
        compose.waitForIdle()
        fun strip(): List<Color> {
            // Drawn by hand: captureToImage waits for a frame that
            // Robolectric does not deliver. The page is at the top left.
            val drawn = compose.runOnIdle {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                    .also { view.draw(Canvas(it)) }
            }
            val y = with(compose.density) { 60.dp.roundToPx() }
            // From the page's edge to just short of the button (60 dp in).
            val end = with(compose.density) { 60.dp.roundToPx() }
            return (0 until end).map { Color(drawn.getPixel(it, y)) }
        }
        val before = strip()
        compose.runOnIdle { requester.requestFocus() }
        compose.waitForIdle()
        return before.zip(strip()) { a, b -> contrast(a, b) }.filter { it > 1.0 }
    }

    private fun assertRing(changed: List<Double>) {
        // At least 2 dp of the strip, at 3:1.
        val wide = with(compose.density) { 2.dp.roundToPx() }
        assertTrue("$changed", changed.count { it >= 3.0 } >= wide)
    }

    @Test
    fun aFocusedButtonIsOutlinedInTheLightTheme() =
        assertRing(changedPixelsLeftOfTheButton(InkAndPaperLight, InputMode.Keyboard))

    @Test
    fun aFocusedButtonIsOutlinedInTheDarkTheme() =
        assertRing(changedPixelsLeftOfTheButton(InkAndPaperDark, InputMode.Keyboard))

    /** Focus moving inside the ringed content moves the outline, and leaves none behind. */
    @Test
    fun theOutlineFollowsFocusFromOneControlToAnother() {
        val first = FocusRequester()
        val second = FocusRequester()
        lateinit var request: () -> Unit
        lateinit var view: View
        compose.setContent {
            view = LocalView.current
            val input = LocalInputModeManager.current
            request = { input.requestInputMode(InputMode.Keyboard) }
            AppTheme(scheme = InkAndPaperLight) {
                Column(Modifier.size(240.dp, 160.dp).focusRing().padding(20.dp)) {
                    InkButton(onClick = {}, modifier = Modifier.size(120.dp, 48.dp).focusRequester(first)) {
                        Text("First")
                    }
                    Spacer(Modifier.height(24.dp))
                    InkButton(onClick = {}, modifier = Modifier.size(120.dp, 48.dp).focusRequester(second)) {
                        Text("Second")
                    }
                }
            }
        }
        compose.runOnIdle { request() }
        // The outline's left side, 3.5 dp out from each button's middle.
        fun outlined(middle: Int): Boolean {
            compose.waitForIdle()
            val drawn = compose.runOnIdle {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                    .also { view.draw(Canvas(it)) }
            }
            return with(compose.density) {
                Color(drawn.getPixel(16.5.dp.roundToPx(), middle.dp.roundToPx())) == InkAndPaperLight.primary
            }
        }
        compose.runOnIdle { first.requestFocus() }
        assertTrue("first", outlined(44))
        assertFalse("second before", outlined(116))
        compose.runOnIdle { second.requestFocus() }
        assertTrue("second", outlined(116))
        assertFalse("first after", outlined(44))
    }

    /**
     * A field being typed in shows its own border, not the outline; the
     * control after it, and a control inside it, are still outlined.
     */
    @Test
    fun aTextFieldBeingTypedInHasNoOutlineAndTheControlsStillDo() {
        val field = FocusRequester()
        val inside = FocusRequester()
        val after = FocusRequester()
        lateinit var request: () -> Unit
        lateinit var view: View
        compose.setContent {
            view = LocalView.current
            val input = LocalInputModeManager.current
            request = { input.requestInputMode(InputMode.Keyboard) }
            AppTheme(scheme = InkAndPaperLight) {
                Column(Modifier.size(280.dp, 200.dp).focusRing().padding(20.dp)) {
                    TextField(
                        value = "cell",
                        onValueChange = {},
                        leadingIcon = {
                            Box(Modifier.size(24.dp).focusRequester(inside).focusable())
                        },
                        modifier = Modifier.size(200.dp, 56.dp).typingFocus().focusRequester(field),
                    )
                    Spacer(Modifier.height(24.dp))
                    InkButton(onClick = {}, modifier = Modifier.size(120.dp, 48.dp).focusRequester(after)) {
                        Text("Send")
                    }
                }
            }
        }
        compose.runOnIdle { request() }
        // Any pixel of the outline's colour on a line across the outline's side.
        fun outlined(middle: Int, from: Float, to: Float): Boolean {
            compose.waitForIdle()
            val drawn = compose.runOnIdle {
                Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                    .also { view.draw(Canvas(it)) }
            }
            return with(compose.density) {
                (from.dp.roundToPx() until to.dp.roundToPx()).any {
                    Color(drawn.getPixel(it, middle.dp.roundToPx())) == InkAndPaperLight.primary
                }
            }
        }
        // The field starts 20 dp in; the outline would lie 2 to 5 dp outside it.
        compose.runOnIdle { field.requestFocus() }
        assertFalse("round the field", outlined(48, 14f, 19f))
        compose.runOnIdle { after.requestFocus() }
        assertTrue("round the button", outlined(124, 14f, 19f))
        compose.runOnIdle { inside.requestFocus() }
        compose.waitForIdle()
        assertTrue("round the control in the field", outlined(48, 20f, 44f))
    }

    @Test
    fun theOutlineColourStandsOutFromEverySurfaceInBothThemes() {
        for (scheme in listOf(InkAndPaperLight, InkAndPaperDark)) {
            val under = listOf(
                scheme.background, scheme.surface, scheme.surfaceVariant, scheme.surfaceContainerLowest,
                scheme.surfaceContainerLow, scheme.surfaceContainer, scheme.surfaceContainerHigh,
                scheme.surfaceContainerHighest, scheme.secondaryContainer,
            )
            for (surface in under) {
                assertTrue("$surface: ${contrast(scheme.primary, surface)}", contrast(scheme.primary, surface) >= 3.0)
            }
        }
        // The player is black in both themes and uses the dark palette.
        assertTrue(contrast(InkAndPaperDark.primary, Color.Black) >= 3.0)
    }
}
