package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHasClickAction
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTouchHeightIsEqualTo
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.AccentButton
import org.foundationlibrary.reader.DangerButton
import org.foundationlibrary.reader.HeroButton
import org.foundationlibrary.reader.InkButton
import org.foundationlibrary.reader.PaperButton
import org.foundationlibrary.reader.TintButton
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The app's buttons are buttons to TalkBack and big enough to hit. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w320dp-h640dp-xhdpi")
class AppButtonsTest {
    @get:Rule
    val compose = createComposeRule()

    private val isButton = SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Button)

    @Test
    fun eachButtonIsAClickableButtonOfAtLeastItsHeight() {
        var clicks = 0
        compose.setContent {
            AppTheme {
                Column {
                    InkButton({ clicks++ }) { Text("Ink") }
                    AccentButton({ clicks++ }) { Text("Accent") }
                    PaperButton({ clicks++ }) { Text("Paper") }
                    HeroButton({ clicks++ }) { Text("Hero") }
                    DangerButton({ clicks++ }) { Text("Danger") }
                    TintButton({ clicks++ }) { Text("Tint") }
                }
            }
        }
        val heights = mapOf("Ink" to 54, "Accent" to 54, "Paper" to 50, "Hero" to 54, "Danger" to 50, "Tint" to 44)
        for ((label, height) in heights) {
            compose.onNodeWithText(label).assert(isButton).assertHasClickAction()
                .assertHeightIsAtLeast(height.dp).performClick()
        }
        assertEquals(heights.size, clicks)
        // Smaller to look at than to touch.
        compose.onNodeWithText("Tint").assertTouchHeightIsEqualTo(48.dp)
    }

    @Test
    fun aDisabledButtonSaysSo() {
        compose.setContent { AppTheme { AccentButton({}, enabled = false) { Text("Update all") } } }
        compose.onNodeWithText("Update all").assert(isButton).assertIsNotEnabled()
    }

    @Test
    fun aDialogsButtonsStayWholeWithLargeText() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                AlertDialog(
                    onDismissRequest = {},
                    confirmButton = { DangerButton({}) { Text("Remove this pack") } },
                    dismissButton = { PaperButton({}) { Text("Keep it") } },
                    title = { Text("Remove pack?") },
                )
            }
        }
        for (label in listOf("Remove this pack", "Keep it")) {
            compose.onNodeWithText(label).assertIsDisplayed().assertHeightIsAtLeast(48.dp)
            val text = compose.onNodeWithText(label, useUnmergedTree = true).textLayout()
            // Not didOverflowWidth: the semantics layout reports it for any
            // text narrower than the room it was offered.
            assertFalse(label, text.didOverflowHeight || text.isLineEllipsized(text.lineCount - 1))
        }
    }
}
