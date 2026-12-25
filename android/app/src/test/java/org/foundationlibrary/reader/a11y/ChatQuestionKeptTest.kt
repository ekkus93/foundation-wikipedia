package org.foundationlibrary.reader.a11y

import android.app.Application
import android.content.Context
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.AnnotatedString
import androidx.test.core.app.ApplicationProvider
import org.foundationlibrary.reader.ArticleChatSheet
import org.foundationlibrary.reader.ArticleChatTarget
import org.foundationlibrary.reader.ChatDraft
import org.foundationlibrary.reader.ChatSheetFrame
import org.foundationlibrary.reader.ChatSheetHeight
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The question being typed is kept when the sheet is laid out again between a
 * keystroke and the next frame, as it is in every frame while the keyboard
 * slides in, and then the field loses focus (as it does when the activity is
 * recreated) or another keystroke arrives.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h640dp-xhdpi")
class ChatQuestionKeptTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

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
    fun aResizeOfTheSheetBeforeTheFieldLosesFocusKeepsTheQuestion() {
        val draft = ChatDraft()
        val field = focusedQuestion(draft)
        // One turn of the main thread, so that no frame comes in between:
        // the text arrives, the window shrinks, the field loses focus.
        compose.runOnUiThread {
            field.config[SemanticsActions.InsertTextAtCursor].action!!
                .invoke(AnnotatedString("How far is it?"))
            layOutSmaller()
            focus!!.clearFocus(force = true)
        }
        compose.waitForIdle()
        assertEquals("How far is it?", draft.question)
    }

    /** No focus loss is needed: the next keystroke lands in what is left. */
    @Test
    fun aKeystrokeAfterTheSheetIsResizedKeepsWhatWasTypedBefore() {
        val draft = ChatDraft()
        val field = focusedQuestion(draft)
        compose.runOnUiThread {
            val type = field.config[SemanticsActions.InsertTextAtCursor].action!!
            type.invoke(AnnotatedString("How far is it"))
            layOutSmaller()
            type.invoke(AnnotatedString("?"))
        }
        compose.waitForIdle()
        assertEquals("How far is it?", draft.question)
    }

    private var focus: FocusManager? = null

    private fun focusedQuestion(draft: ChatDraft): SemanticsNode {
        compose.runOnUiThread {
            compose.activity.setContent {
                focus = LocalFocusManager.current
                AppTheme(fontScale = 1f) {
                    ChatSheetFrame(height = ChatSheetHeight.HALF, onHeight = {}) { compact ->
                        ArticleChatSheet(
                            target = ArticleChatTarget("enwiki", 1, 7001, "Moon"),
                            conversation = null, onConversation = {}, saveHistory = false,
                            selection = null, onClearSelection = {}, onCitation = {},
                            onOpenAiSettings = {}, onClose = {}, compact = compact,
                            draft = draft,
                        )
                    }
                }
            }
        }
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithContentDescription("Question").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithContentDescription("Question").performClick()
        compose.waitForIdle()
        return compose.onNodeWithContentDescription("Question").fetchSemanticsNode()
    }

    private fun layOutSmaller() {
        val view = compose.activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        val width = view.width
        val height = view.height - 200
        view.measure(
            View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY),
        )
        view.layout(0, 0, width, height)
    }
}
