package org.foundationlibrary.reader

import java.io.File
import kotlinx.coroutines.CancellationException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * REM-016.3 (found on the A54, 2026-12-20): changing the phone's font size
 * recreates the screen, Compose cancels the article's loading coroutines,
 * and a handler that caught `Exception` showed that cancellation as
 * "Something went wrong with the offline pack." A cancellation is never an
 * error: every broad handler must rethrow it before anything else.
 */
class CancellationIsNeverAnErrorTest {
    private val broadCatch = Regex("""catch \((\w+): (?:kotlin\.)?(?:Exception|Throwable)\) \{""")

    @Test
    fun everyBroadHandlerRethrowsACancellationFirst() {
        val missing = mutableListOf<String>()
        // The app's own package. Not the generated UniFFI bindings, and not
        // the `rust` native-library loader, which runs no coroutines.
        val sources = File("src/main/java/org/foundationlibrary/reader")
            .listFiles { file -> file.extension == "kt" }
            .orEmpty()
            .toList()
        assertTrue("no sources found", sources.isNotEmpty())
        for (file in sources) {
            val lines = file.readLines()
            lines.forEachIndexed { index, line ->
                val match = broadCatch.find(line) ?: return@forEachIndexed
                val name = match.groupValues[1]
                val next = lines.drop(index + 1).firstOrNull { it.isNotBlank() }?.trim()
                if (next != "$name.rethrowIfCancelled()") {
                    missing += "${file.name}:${index + 1}"
                }
            }
        }
        assertEquals("handlers that would show a cancellation as an error", emptyList<String>(), missing)
    }

    @Test
    fun aCancellationIsRethrownAndAnyOtherErrorIsNot() {
        val cancelled = CancellationException("left the composition")
        assertThrows(CancellationException::class.java) { cancelled.rethrowIfCancelled() }
        IllegalStateException("real").rethrowIfCancelled()
    }
}
