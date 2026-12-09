package org.foundationlibrary.reader

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import org.junit.Assert.assertEquals
import org.junit.Test

class ChatMarkdownTest {
    private fun AnnotatedString.styled(): List<Pair<String, String>> = spanStyles.map { range ->
        val kind = when {
            range.item.fontWeight == FontWeight.Bold -> "bold"
            range.item.fontStyle == FontStyle.Italic -> "italic"
            range.item.fontFamily == FontFamily.Monospace -> "code"
            else -> "other"
        }
        kind to text.substring(range.start, range.end)
    }

    @Test
    fun boldItalicAndCodeLoseTheirMarkers() {
        // As written by the on-device model on the A54 (2026-12-09).
        val shown = chatMarkdown("Specifically, **Passage [2]** gives *the* definition of `Q(i)`.")
        assertEquals("Specifically, Passage [2] gives the definition of Q(i).", shown.text)
        assertEquals(
            listOf("bold" to "Passage [2]", "italic" to "the", "code" to "Q(i)"),
            shown.styled(),
        )
        assertEquals(listOf("bold" to "both"), chatMarkdown("__both__").styled())
        assertEquals(listOf("italic" to "one"), chatMarkdown("_one_").styled())
    }

    @Test
    fun headingsAndBulletsBecomeBoldLinesAndDots() {
        val shown = chatMarkdown("## Examples\n- imaginary quadratic fields\n  * cyclotomic fields\n1. CM fields")
        assertEquals(
            "Examples\n• imaginary quadratic fields\n  • cyclotomic fields\n1. CM fields",
            shown.text,
        )
        assertEquals(listOf("bold" to "Examples"), shown.styled())
    }

    @Test
    fun ordinaryTextAndUnclosedMarkersStayAsWritten() {
        for (plain in listOf(
            "2 * 3 = 6 and 4 * 5 = 20",
            "snake_case_name stays",
            "an **unclosed marker",
            "a lone ` backtick",
            "a #hashtag is not a heading",
            "** spaced **",
        )) {
            val shown = chatMarkdown(plain)
            assertEquals(plain, shown.text)
            assertEquals(emptyList<Pair<String, String>>(), shown.styled())
        }
    }

    @Test
    fun emphasisNestsInsideBold() {
        val shown = chatMarkdown("**a *b* c**")
        assertEquals("a b c", shown.text)
        assertEquals(listOf("bold" to "a b c", "italic" to "b"), shown.styled().sortedBy { it.first })
    }
}
