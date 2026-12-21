package org.foundationlibrary.reader

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** REM-019.4: the notices the APK ships can be read in Settings › About. */
class OpenSourceNoticesTest {
    private val notices = File("src/main/assets/$NOTICES_ASSET").readText()

    @Test
    fun theWholeFileIsShownInListSizedBlocks() {
        val blocks = noticeBlocks(notices)
        // Long paragraphs are split, so compare the lines, not the blank ones.
        fun lines(text: String) = text.split('\n').filter { it.isNotEmpty() }
        assertEquals(lines(notices), lines(blocks.joinToString("\n")))
        assertTrue(blocks.size > 100)
        assertTrue(blocks.all { it.length <= MAX_NOTICE_BLOCK })
    }

    @Test
    fun aVeryLongParagraphIsSplitBetweenLines() {
        val long = List(400) { "line $it of one paragraph" }.joinToString("\n")
        val blocks = noticeBlocks(long)
        assertTrue(blocks.size > 1)
        assertEquals(long, blocks.joinToString("\n"))
    }
}
