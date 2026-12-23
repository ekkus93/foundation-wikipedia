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
        throw AssertionError(
            "Waited ${timeoutMillis} ms for $what. On screen: $screen\nBusy in the library: ${libraryThreads()}",
            timeout,
        )
    }
}

/**
 * The app's threads that are inside the Rust library or its holder, with
 * their top frames: when a screen waits on the library, this shows what
 * else holds it (a merge, a model load, an install).
 */
private fun libraryThreads(): String = Thread.getAllStackTraces().entries
    .filter { (_, stack) ->
        stack.any { it.className.startsWith("uniffi.") || it.className.contains(".reader.rust.") }
    }
    .joinToString("\n") { (thread, stack) ->
        val top = stack.take(12).joinToString(" < ") { "${it.className.substringAfterLast('.')}.${it.methodName}" }
        "${thread.name} [${thread.state}]: $top"
    }
    .ifEmpty { "nothing" }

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
