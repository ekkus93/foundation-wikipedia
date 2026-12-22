package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.text.TextLayoutResult
import org.foundationlibrary.reader.MainActivity
import org.foundationlibrary.reader.ReaderSettingsCategory
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every text shown is whole: nothing cut off, no word broken, nothing off the side. */
internal fun textProblems(root: SemanticsNode): List<String> {
    val problems = mutableListOf<String>()
    fun visit(node: SemanticsNode) {
        val layouts = mutableListOf<TextLayoutResult>()
        node.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action?.invoke(layouts)
        // A text field's layout scrolls with what is typed.
        if (node.config.getOrNull(SemanticsProperties.EditableText) == null) {
            for (layout in layouts) {
                val text = layout.layoutInput.text.text
                val last = layout.lineCount - 1
                if (layout.isLineEllipsized(last) || layout.didOverflowHeight) problems += "cut off: $text"
                for (line in 0 until last) {
                    val end = layout.getLineEnd(line)
                    if (end in 1 until text.length && text[end - 1].isLetter() && text[end].isLetter() &&
                        // A hyphenated compound wider than the line has to break.
                        '-' !in text.substring(0, end).substringAfterLast(' ') + text.substring(end).substringBefore(' ')
                    ) {
                        problems += "word broken: $text"
                        break
                    }
                }
            }
        }
        if (node.boundsInRoot.right > root.size.width + 1) problems += "off the side: ${node.config}"
        node.children.forEach(::visit)
    }
    visit(root)
    return problems
}

/** REM-016.3: each Settings page on a narrow phone with text at 2.0. */
@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w320dp-h640dp-xhdpi")
class SettingsLargeTextTest(private val page: ReaderSettingsCategory) {
    @get:Rule(order = 0)
    val largeText = object : ExternalResource() {
        override fun before() = RuntimeEnvironment.setFontScale(2f)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private fun problems() = textProblems(compose.onRoot(useUnmergedTree = true).fetchSemanticsNode())

    @Test
    fun thePageAndItsTitleAreWhole() {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Settings").performClick()
        compose.waitForIdle()
        assertEquals("the menu", emptyList<String>(), problems())
        compose.onNode(hasText(page.title) and hasClickAction()).performScrollTo().performClick()
        compose.waitForIdle()
        assertEquals(page.title, emptyList<String>(), problems())
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun pages(): List<Array<Any>> = ReaderSettingsCategory.entries.map { arrayOf<Any>(it) }
    }
}
