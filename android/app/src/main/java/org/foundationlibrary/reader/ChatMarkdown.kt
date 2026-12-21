package org.foundationlibrary.reader

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight

/**
 * The light Markdown that chat models write, as styled text: `**bold**`,
 * `__bold__`, `*italic*`, `_italic_`, `` `code` ``, `#` headings (bold) and
 * `-`/`*`/`+` bullets (•). Anything else, including an unclosed marker,
 * stays as written. TeX math (`$\pi$`, `\(x^2\)`) is written as plain text
 * first (see [chatTextWithMath]). Only styles are produced: never links or HTML.
 */
fun chatMarkdown(text: String): AnnotatedString = buildAnnotatedString {
    // TeX math first (`$\pi$` becomes `π`), so the markers below see plain text.
    val lines = chatTextWithMath(text).split('\n')
    lines.forEachIndexed { index, line ->
        val heading = HEADING.matchEntire(line)
        val bullet = BULLET.matchEntire(line)
        when {
            heading != null -> {
                pushStyle(SpanStyle(fontWeight = FontWeight.Bold))
                inline(heading.groupValues[1])
                pop()
            }
            bullet != null -> {
                append(bullet.groupValues[1])
                append("• ")
                inline(bullet.groupValues[2])
            }
            else -> inline(line)
        }
        if (index < lines.lastIndex) append('\n')
    }
}

private val HEADING = Regex("""^\s{0,3}#{1,6}\s+(.*?)\s*#*\s*$""")
private val BULLET = Regex("""^(\s*)[-*+]\s+(.*)$""")

private val BOLD = SpanStyle(fontWeight = FontWeight.Bold)
private val ITALIC = SpanStyle(fontStyle = FontStyle.Italic)
private val CODE = SpanStyle(fontFamily = FontFamily.Monospace)

/** Append one line's text with its inline emphasis and code applied. */
private fun AnnotatedString.Builder.inline(line: String) {
    var i = 0
    while (i < line.length) {
        val span = spanAt(line, i)
        if (span == null) {
            append(line[i])
            i++
            continue
        }
        val (marker, style) = span
        val start = i + marker.length
        val end = line.indexOf(marker, start)
        pushStyle(style)
        if (style == CODE) append(line.substring(start, end)) else inline(line.substring(start, end))
        pop()
        i = end + marker.length
    }
}

/**
 * The emphasis or code span opening at [i], if it is closed later on the
 * line and not empty. `_` opens only at a word start and `*` only before
 * non-space text, so `snake_case` and `2 * 3` stay as written.
 */
private fun spanAt(line: String, i: Int): Pair<String, SpanStyle>? {
    val candidates = listOf("**" to BOLD, "__" to BOLD, "`" to CODE, "*" to ITALIC, "_" to ITALIC)
    for ((marker, style) in candidates) {
        if (!line.startsWith(marker, i)) continue
        val start = i + marker.length
        if (start >= line.length || line[start].isWhitespace()) continue
        if (marker.startsWith("_") && i > 0 && line[i - 1].isLetterOrDigit()) continue
        val end = line.indexOf(marker, start)
        if (end <= start || line[end - 1].isWhitespace()) continue
        if (marker.startsWith("_")) {
            val after = end + marker.length
            if (after < line.length && line[after].isLetterOrDigit()) continue
        }
        return marker to style
    }
    return null
}
