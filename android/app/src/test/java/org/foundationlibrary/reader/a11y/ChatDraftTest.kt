package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatDraft
import org.foundationlibrary.reader.LocalAiChoice
import org.foundationlibrary.reader.LocalAiPreference
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.wiki_ffi.LocalAiProtocol

/** REM-016.3: the sheet shows the question it is handed, as after recreation. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ChatDraftTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun theQuestionFieldShowsTheDraft() {
        LocalAiPreference.save(
            ApplicationProvider.getApplicationContext<Application>(),
            LocalAiChoice(LocalAiProtocol.OLLAMA, "http://127.0.0.1:11434", "test-model"),
        )
        val draft = ChatDraft().apply { question = "How far away is it?" }
        compose.setContent {
            AppTheme {
                ArticleChatSheet(
                    target = ArticleChatTarget("enwiki", 1, 7001, "Moon"),
                    conversation = null, onConversation = {}, saveHistory = false,
                    selection = null, onClearSelection = {}, onCitation = {},
                    onOpenAiSettings = {}, onClose = {}, draft = draft,
                )
            }
        }
        compose.onNodeWithText("How far away is it?").assertIsDisplayed()
    }
}
