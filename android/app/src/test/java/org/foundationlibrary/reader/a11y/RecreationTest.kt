package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.ViewModelProvider
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatConversation
import org.foundationlibrary.reader.ChatSession
import org.foundationlibrary.reader.MainActivity
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * REM-016.3: a change of system font size, language or display size recreates
 * the activity. An open chat stays open.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class RecreationTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private fun session() = ViewModelProvider(compose.activity)[ChatSession::class.java]

    private fun openChat() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Chat").performClick()
        compose.onNodeWithText("Article chat").assertExists()
    }

    @Test
    fun anOpenChatSurvivesRecreation() {
        openChat()
        val conversation = ChatConversation(ArticleChatTarget("enwiki", 1, 7001, "Moon"))
        compose.runOnIdle {
            session().draft.question = "How far away is it?"
            session().conversation = conversation
        }
        compose.activityRule.scenario.recreate()
        compose.waitForIdle()
        compose.onNodeWithText("Article chat").assertExists()
        assertEquals("How far away is it?", session().draft.question)
        assertEquals(conversation, session().conversation)
    }

    @Test
    fun closingTheChatDropsTheUnsentQuestion() {
        openChat()
        compose.runOnIdle { session().draft.question = "How far away is it?" }
        compose.onNodeWithText("Close").performClick()
        compose.waitForIdle()
        assertEquals("", session().draft.question)
    }

    @Test
    fun backKeepsTheUnsentQuestionForNextTime() {
        openChat()
        compose.runOnIdle { session().draft.question = "How far away is it?" }
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        compose.onNodeWithText("Article chat").assertDoesNotExist()
        openChat()
        assertEquals("How far away is it?", session().draft.question)
    }
}
