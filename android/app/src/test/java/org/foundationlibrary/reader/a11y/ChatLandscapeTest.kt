package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatSheetFrame
import org.foundationlibrary.reader.ChatSheetHeight
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A phone on its side: the sheet's actions are in view as it opens. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h340dp-land-xhdpi")
class ChatLandscapeTest {
    @get:Rule
    val compose = createComposeRule()

    private fun open(scale: Float) = compose.setContent {
        AppTheme(fontScale = scale) {
            ChatSheetFrame(height = ChatSheetHeight.HALF, onHeight = {}) { compact ->
                ArticleChatSheet(
                    target = ArticleChatTarget("enwiki", 1, 7001, "T7 DNA polymerase"),
                    conversation = null, onConversation = {}, saveHistory = false,
                    selection = null, onClearSelection = {}, onCitation = {},
                    onOpenAiSettings = {}, onClose = {}, compact = compact,
                )
            }
        }
    }

    private fun assertWholeAndShown(text: String) {
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitForIdle()
        val button = compose.onNodeWithText(text)
        button.assertIsDisplayed()
        val height = button.fetchSemanticsNode().boundsInRoot.height
        val smallest = with(compose.density) { 48.dp.toPx() }
        assertTrue("$text: $height px", height >= smallest - 1)
    }

    @Test
    fun theSetupButtonNeedsNoDragging() {
        open(scale = 1.3f)
        assertWholeAndShown("Set up in Settings › AI Assistant")
    }

    @Test
    fun theQuestionAndItsButtonNeedNoDragging() {
        ApplicationProvider.getApplicationContext<Application>()
            .getSharedPreferences("foundation_local_ai", Context.MODE_PRIVATE).edit()
            .putString("protocol", "OLLAMA")
            .putString("endpoint", "http://127.0.0.1:11434")
            .putString("model", "test")
            .commit()
        open(scale = 1.3f)
        assertWholeAndShown("Review request")
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithContentDescription("Question").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithContentDescription("Question").assertIsDisplayed()
        compose.onNodeWithText("AI settings").assertIsDisplayed()
    }
}
