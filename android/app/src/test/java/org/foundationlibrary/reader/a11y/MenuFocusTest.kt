package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import org.foundationlibrary.reader.ASK_CHAT
import org.foundationlibrary.reader.MainActivity
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3: with a keyboard, focus goes back to the button that opened what closed. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class MenuFocusTest {
    // Before the activity starts: Compose reads the touch mode once attached.
    @get:Rule(order = 0)
    val keyboard = object : ExternalResource() {
        override fun before() = InstrumentationRegistry.getInstrumentation().setInTouchMode(false)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun closingTheMenuFocusesItsButton() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.waitForIdle()
        back()
        compose.onNodeWithContentDescription("Open reader actions").assertIsFocused()
    }

    @Test
    fun escapeClosesTheMenuAndFocusesItsButton() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.waitForIdle()
        // Opening the menu puts focus on its first item, as on the A54.
        compose.onNodeWithText("Chat").assertIsFocused().performKeyInput { pressKey(Key.Escape) }
        compose.waitForIdle()
        compose.onNodeWithText("Chat").assertDoesNotExist()
        compose.onNodeWithContentDescription("Open reader actions").assertIsFocused()
    }

    @Test
    fun closingTheChatOpenedFromTheMenuFocusesTheMenuButton() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Chat").performClick()
        compose.onNodeWithText("Close").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Open reader actions").assertIsFocused()
    }

    @Test
    fun backClosesTheChatOpenedWithAskAndFocusesAsk() {
        compose.onNodeWithContentDescription(ASK_CHAT).performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Article chat").assertExists()
        back()
        compose.onNodeWithText("Article chat").assertDoesNotExist()
        compose.onNodeWithContentDescription(ASK_CHAT).assertIsFocused()
    }
}
