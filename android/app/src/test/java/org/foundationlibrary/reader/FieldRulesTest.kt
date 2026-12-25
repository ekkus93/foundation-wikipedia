package org.foundationlibrary.reader

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextInputSelection
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextRange
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class FieldRulesTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var edits = 0

    private fun field(state: TextFieldState, limit: Int, trimmed: Boolean = false) {
        compose.runOnUiThread {
            compose.activity.setContent {
                BasicTextField(
                    state = state,
                    inputTransformation = fieldRules(limit, trimmed) { edits++ },
                    modifier = Modifier.testTag("field"),
                )
            }
        }
    }

    private fun node() = compose.onNodeWithTag("field")

    @Test
    fun whatGoesOverTheLimitIsCutFromTheEnd() {
        val state = TextFieldState()
        field(state, limit = 4)
        node().performTextInput("abcdef")
        assertEquals("abcd", state.text.toString())
        node().performTextInputSelection(TextRange(2))
        node().performTextInput("X")
        assertEquals("abXc", state.text.toString())
        assertEquals(TextRange(3), state.selection)
    }

    @Test
    fun aTrimmedFieldKeepsNoSpacesAtItsEnds() {
        val state = TextFieldState()
        field(state, limit = 20, trimmed = true)
        node().performTextReplacement("  http://10.0.0.2  ")
        assertEquals("http://10.0.0.2", state.text.toString())
    }

    @Test
    fun onlyAChangeOfTheTextByThePersonCounts() {
        val state = TextFieldState()
        field(state, limit = 20)
        node().performTextInput("Moon")
        assertEquals(1, edits)
        node().performTextInputSelection(TextRange(1))
        compose.runOnIdle { state.replaceText("Sun") }
        compose.waitForIdle()
        assertEquals(1, edits)
    }

    @Test
    fun aTextSetByTheAppPutsTheCursorAfterItAndTheSameOneMovesNothing() {
        val state = TextFieldState()
        state.replaceText("Moon")
        assertEquals(TextRange(4), state.selection)
        state.edit { selection = TextRange(2) }
        state.replaceText("Moon")
        assertEquals(TextRange(2), state.selection)
    }
}
