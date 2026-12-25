package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatRequestButtons
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** How the chat sheet's request buttons sit: inset with the question, and level. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ChatButtonsLayoutTest {
    @get:Rule
    val compose = createComposeRule()

    private fun bounds(text: String) = compose.onNodeWithText(text).fetchSemanticsNode().boundsInRoot

    @Test
    fun sendAndDontSendShareATopAndAHeight() {
        compose.setContent {
            AppTheme { ChatRequestButtons(false, true, true, {}, {}, {}, {}) }
        }
        val send = bounds("Send")
        val discard = bounds("Don't send")
        assertEquals("top", send.top, discard.top, 1f)
        assertEquals("height", send.height, discard.height, 1f)
    }

    /** The buttons' row is inside the sheet's padding, like the question. */
    @Test
    fun theRequestButtonIsInsetLikeTheQuestion() {
        ApplicationProvider.getApplicationContext<Application>()
            .getSharedPreferences("foundation_local_ai", Context.MODE_PRIVATE).edit()
            .putString("protocol", "OLLAMA")
            .putString("endpoint", "http://127.0.0.1:11434")
            .putString("model", "test")
            .commit()
        compose.setContent {
            AppTheme {
                ArticleChatSheet(
                    target = ArticleChatTarget("enwiki", 1, 7001, "Sulfur"),
                    conversation = null, onConversation = {}, saveHistory = false,
                    selection = null, onClearSelection = {}, onCitation = {},
                    onOpenAiSettings = {}, onClose = {},
                )
            }
        }
        // The question box is shown once it is known what can answer.
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithContentDescription("Question").fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitForIdle()
        val field = compose.onNodeWithContentDescription("Question").fetchSemanticsNode().boundsInRoot
        val button = bounds("Review request")
        assertTrue("field ${field.left}", field.left > 0f)
        assertTrue("button ${button.left}, field ${field.left}", button.left >= field.left)
    }
}
