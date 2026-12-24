package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import org.foundationlibrary.reader.AvPlayer
import org.foundationlibrary.reader.CHAT_HANDLE_ALPHA
import org.foundationlibrary.reader.InkAndPaperDark
import org.foundationlibrary.reader.InkAndPaperLight
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * REM-016.3: colours as they are actually drawn, where a screen does not use
 * a plain pair of theme colours (see ThemeContrastTest for those).
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ContrastInUseTest {
    @get:Rule
    val compose = createComposeRule()

    private fun handle(s: ColorScheme) = contrast(
        s.onSurfaceVariant.copy(alpha = CHAT_HANDLE_ALPHA).compositeOver(s.surfaceContainerLowest),
        s.surfaceContainerLowest,
    )

    @Test
    fun theChatSheetsDragHandleStandsOut() {
        val light = handle(InkAndPaperLight)
        val dark = handle(InkAndPaperDark)
        assertTrue("light %.2f, dark %.2f, need 3".format(light, dark), light >= 3.0 && dark >= 3.0)
    }

    /** The player is black in both themes; in the light theme too its link must be readable. */
    @Test
    fun thePlayersBrowserLinkIsReadableOnBlackInTheLightTheme() {
        compose.setContent {
            AppTheme(scheme = InkAndPaperLight) {
                AvPlayer(title = "Tide", video = false, streams = emptyList(), onOpenInBrowser = {}, onClose = {})
            }
        }
        val colour = compose.onNodeWithText("Open in browser", useUnmergedTree = true).textLayout().layoutInput.style.color
        val ratio = contrast(colour, Color.Black)
        assertTrue("%.2f".format(ratio), ratio >= 4.5)
    }
}
