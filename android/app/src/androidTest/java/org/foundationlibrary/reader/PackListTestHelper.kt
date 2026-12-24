package org.foundationlibrary.reader

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollToNode

/**
 * The pack manager's list is lazy: a row is there to be found only once it
 * is scrolled to. Waits for a row matching [matcher] and scrolls to it.
 */
fun ComposeTestRule.scrollPacksTo(matcher: SemanticsMatcher, timeoutMillis: Long = 15_000) {
    waitUntil(timeoutMillis = timeoutMillis) {
        runCatching { onNodeWithTag(PACK_LIST_TAG).performScrollToNode(matcher) }.isSuccess
    }
}
