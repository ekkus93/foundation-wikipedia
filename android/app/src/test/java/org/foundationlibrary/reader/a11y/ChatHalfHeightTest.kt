package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatSheetFrame
import org.foundationlibrary.reader.ChatSheetHeight
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** REM-016.3: the half-height chat sheet at the largest common text size. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h640dp-xhdpi")
class ChatHalfHeightTest {
    @get:Rule
    val compose = createComposeRule()

    /** A saved local model, so that the sheet offers to ask (nothing is sent). */
    @Before
    fun aModelIsSetUp() {
        ApplicationProvider.getApplicationContext<Application>()
            .getSharedPreferences("foundation_local_ai", Context.MODE_PRIVATE).edit()
            .putString("protocol", "OLLAMA")
            .putString("endpoint", "http://127.0.0.1:11434")
            .putString("model", "test")
            .commit()
    }

    @Test
    fun theQuestionAndItsButtonStayWithinTheSheet() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                var height = androidx.compose.runtime.remember {
                    androidx.compose.runtime.mutableStateOf(ChatSheetHeight.HALF)
                }
                ChatSheetFrame(height = height.value, onHeight = { height.value = it }) { compact ->
                    ArticleChatSheet(
                        target = ArticleChatTarget("enwiki", 1, 7001, "Photosynthesis"),
                        conversation = null, onConversation = {}, saveHistory = false,
                        selection = null, onClearSelection = {}, onCitation = {},
                        onOpenAiSettings = {}, onClose = {}, compact = compact,
                        onNeedRoom = { height.value = ChatSheetHeight.FULL },
                    )
                }
            }
        }
        compose.waitForIdle()
        val field = compose.onNodeWithContentDescription("Question").fetchSemanticsNode()
        val needed = with(compose.density) { 56.dp.toPx() }
        assertTrue("question field: ${field.boundsInRoot.height} px", field.boundsInRoot.height >= needed)
        val button = compose.onNodeWithText("Review request").fetchSemanticsNode()
        val smallest = with(compose.density) { 48.dp.toPx() }
        assertTrue("button: ${button.boundsInRoot.height} px", button.boundsInRoot.height >= smallest - 1)
    }
}
