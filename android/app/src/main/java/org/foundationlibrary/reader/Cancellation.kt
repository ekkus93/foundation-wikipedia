package org.foundationlibrary.reader

import kotlinx.coroutines.CancellationException

/**
 * Rethrows a coroutine cancellation, so a handler that catches `Exception`
 * never shows one as an error. Compose cancels a screen's coroutines when it
 * is recreated (font size, display size or language changed); that is not a
 * failure. Call it first in every broad `catch`
 * (CancellationIsNeverAnErrorTest checks).
 */
internal fun Throwable.rethrowIfCancelled() {
    if (this is CancellationException) throw this
}
