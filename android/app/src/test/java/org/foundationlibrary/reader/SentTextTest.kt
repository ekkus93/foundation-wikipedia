package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.wiki_ffi.ChatPassage
import uniffi.wiki_ffi.ChatTurn

/** REM-015.5: the request review can show everything that is sent. */
class SentTextTest {
    @Test
    fun aShortenedPassageIsMarked() {
        assertEquals("abc", shortened("abc", 3))
        assertEquals("abc…", shortened("abcd", 3))
    }

    @Test
    fun theFullTextHoldsWholePassagesAndTheEarlierConversation() {
        val long = "tide ".repeat(200)
        val parts = fullSentText(
            listOf(ChatPassage("wkb:enwiki:2:7002:b0", emptyList(), long)),
            "Earlier.",
            listOf(ChatTurn("Old?", "Old answer.")),
            listOf(ChatTurn("New?", "New answer.")),
        )
        assertEquals(
            listOf(
                "Introduction: $long",
                "Summary of earlier conversation: Earlier.",
                "Summarised first: “Old?” — Old answer.",
                "Sent with the question: “New?” — New answer.",
            ),
            parts,
        )
    }
}
