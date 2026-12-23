package org.foundationlibrary.reader

import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.ComposeTestRule

/**
 * Wait like [ComposeTestRule.waitUntil]; on timeout, fail with [what] and the
 * text of every window on screen, so a CI failure shows what was there
 * instead of only that a condition never held.
 */
fun ComposeTestRule.waitOrDescribe(what: String, timeoutMillis: Long = 30_000, condition: () -> Boolean) {
    try {
        waitUntil(timeoutMillis = timeoutMillis, condition = condition)
    } catch (timeout: ComposeTimeoutException) {
        val screen = try {
            onAllNodes(isRoot(), useUnmergedTree = true).fetchSemanticsNodes()
                .joinToString(" | ") { root -> visibleText(root).joinToString(" · ") }
        } catch (error: Throwable) {
            "(screen not readable: $error)"
        }
        throw AssertionError("Waited ${timeoutMillis} ms for $what. On screen: $screen", timeout)
    }
}

private fun visibleText(node: SemanticsNode): List<String> {
    val config = node.config
    val own = listOfNotNull(
        config.getOrNull(SemanticsProperties.Text)?.joinToString(" "),
        config.getOrNull(SemanticsProperties.EditableText)?.let { "[field: $it]" },
        config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")?.let { "<$it>" },
        config.getOrNull(SemanticsProperties.StateDescription)?.let { "($it)" },
    ).filter { it.isNotBlank() }
    return own + node.children.flatMap(::visibleText)
}
