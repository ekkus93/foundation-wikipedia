package org.foundationlibrary.reader

import kotlin.concurrent.thread
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import org.foundationlibrary.reader.rust.awaitDecision
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * A pack install waits on a Rust thread, holding the library, for the answer
 * to its review. If the screen that asked goes away (the activity is
 * recreated), nothing can answer any more.
 */
class PackReviewWaitTest {
    @Test
    fun cancellingTheCallerEndsTheWaitAsARefusal() {
        val caller = Job()
        val asked = CompletableDeferred<Unit>()
        var answer: Boolean? = null
        val installer = thread(isDaemon = true) {
            answer = awaitDecision(caller) {
                asked.complete(Unit)
                CompletableDeferred<Boolean>().await()
            }
        }
        kotlinx.coroutines.runBlocking { asked.await() }
        caller.cancel()
        installer.join(5_000)
        assertFalse("the installing thread still waits", installer.isAlive)
        assertEquals(false, answer)
    }

    @Test
    fun theAnswerIsGivenToRust() {
        assertEquals(true, awaitDecision(Job()) { true })
        assertEquals(false, awaitDecision(Job()) { false })
    }
}
