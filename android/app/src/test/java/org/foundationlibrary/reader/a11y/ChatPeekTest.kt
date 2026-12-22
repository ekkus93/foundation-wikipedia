package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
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

/** REM-016.3: the lowered chat sheet at the largest common text size. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w320dp-h640dp-xhdpi")
class ChatPeekTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun theLoweredSheetShowsItsWholeStatusLine() {
        compose.setContent {
            AppTheme(fontScale = 2f) {
                ChatSheetFrame(height = ChatSheetHeight.PEEK, onHeight = {}) { compact ->
                    ArticleChatSheet(
                        target = ArticleChatTarget("enwiki", 1, 7001, "Photosynthesis"),
                        conversation = null, onConversation = {}, saveHistory = false,
                        selection = null, onClearSelection = {}, onCitation = {},
                        onOpenAiSettings = {}, onClose = {}, compact = compact,
                    )
                }
            }
        }
        val line = compose.onNodeWithText("Drag up to ask about this article.", useUnmergedTree = true)
        val shown = line.fetchSemanticsNode().boundsInRoot.height
        // The height its lines need, whatever height it was given.
        val full = line.textLayout().multiParagraph.height
        assertTrue("$shown of $full px shown", shown >= full - 1)
    }
}
