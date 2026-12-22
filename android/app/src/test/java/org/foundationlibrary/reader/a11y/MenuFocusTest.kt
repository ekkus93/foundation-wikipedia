package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import org.foundationlibrary.reader.MainActivity
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3: with a keyboard, focus goes back to the button that opened the menu. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class MenuFocusTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    @Before
    fun useAKeyboard() {
        InstrumentationRegistry.getInstrumentation().setInTouchMode(false)
    }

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
    fun closingTheChatOpenedFromTheMenuFocusesTheMenuButton() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Chat").performClick()
        compose.onNodeWithText("Close").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Open reader actions").assertIsFocused()
    }
}
