package org.foundationlibrary.reader.a11y

import android.app.Application
import android.provider.Settings
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ChatSheetFrame
import org.foundationlibrary.reader.ChatSheetHeight
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3: where the keyboard can go, and motion with animations removed. */
@OptIn(ExperimentalComposeUiApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class FocusAndMotionTest {
    @get:Rule
    val compose = createComposeRule()

    private fun keyboardFocuses(hidden: Boolean): Boolean {
        val requester = FocusRequester()
        var focused = false
        lateinit var keyboard: () -> Unit
        compose.setContent {
            val input = LocalInputModeManager.current
            keyboard = { input.requestInputMode(InputMode.Keyboard) }
            AppTheme {
                ChatSheetFrame(height = ChatSheetHeight.HALF, onHeight = {}, hidden = hidden) {
                    TextButton(
                        onClick = {},
                        modifier = Modifier.focusRequester(requester).onFocusChanged { focused = it.isFocused },
                    ) { Text("Send") }
                }
            }
        }
        compose.runOnIdle {
            keyboard()
            requester.requestFocus()
        }
        compose.waitForIdle()
        return focused
    }

    @Test
    fun theShownChatSheetTakesKeyboardFocus() {
        assertEquals(true, keyboardFocuses(hidden = false))
    }

    @Test
    fun theChatSheetHiddenUnderSettingsCannotBeFocused() {
        assertEquals("focus went to an invisible control", false, keyboardFocuses(hidden = true))
    }

    @Test
    fun withAnimationsRemovedTheSheetChangesHeightAtOnce() {
        val context = ApplicationProvider.getApplicationContext<Application>()
        Settings.Global.putFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 0f)
        var height by mutableStateOf(ChatSheetHeight.HALF)
        val tops = mutableListOf<Float>()
        compose.setContent {
            AppTheme {
                ChatSheetFrame(height = height, onHeight = {}) {
                    Text("Chat", Modifier.onGloballyPositioned { tops += it.positionInRoot().y })
                }
            }
        }
        compose.runOnIdle { height = ChatSheetHeight.FULL }
        compose.waitForIdle()
        // Only where it was and where it goes: no frames in between.
        assertEquals("positions $tops", 2, tops.distinct().size)
    }
}
