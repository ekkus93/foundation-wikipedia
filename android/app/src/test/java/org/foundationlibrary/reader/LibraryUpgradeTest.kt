package org.foundationlibrary.reader

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.wiki_ffi.LibraryException

/** REM-021.4: the one opening of the library, and what the screens show of it. */
class LibraryUpgradeTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @After
    fun tearDown() = scope.cancel()

    /** An open that upgrades and then waits to be told how it ends. */
    private class SlowOpen {
        var opens = 0
        val reporting = CompletableDeferred<(Long, Long) -> Unit>()
        val end = CompletableDeferred<String>()
        val open: suspend ((Long, Long) -> Unit) -> String = { report ->
            opens += 1
            report(1, 4)
            reporting.complete(report)
            end.await()
        }
    }

    @Test
    fun theUpgradeIsShownUntilTheLibraryIsOpen(): Unit = runBlocking {
        val opening = SharedOpening<String>(scope)
        val slow = SlowOpen()
        assertNull(opening.upgrade.value)
        val first = async(Dispatchers.Default) { opening.get(slow.open) }
        val report = slow.reporting.await()
        assertEquals(LibraryUpgrade.Running(1, 4), opening.upgrade.value)
        report(3, 4)
        assertEquals(LibraryUpgrade.Running(3, 4), opening.upgrade.value)
        slow.end.complete("library")
        assertEquals("library", first.await())
        assertNull(opening.upgrade.value)
    }

    /** A recreated activity gives up waiting; the upgrade goes on, once. */
    @Test
    fun aCallerThatGivesUpNeitherStopsNorRepeatsTheUpgrade(): Unit = runBlocking {
        val opening = SharedOpening<String>(scope)
        val slow = SlowOpen()
        val gone = launch(Dispatchers.Default) { opening.get(slow.open) }
        slow.reporting.await()
        gone.cancelAndJoin()
        assertEquals(LibraryUpgrade.Running(1, 4), opening.upgrade.value)
        val back = async(Dispatchers.Default) { opening.get(slow.open) }
        slow.end.complete("library")
        assertEquals("library", back.await())
        assertEquals("library", opening.get(slow.open))
        assertEquals(1, slow.opens)
    }

    @Test
    fun noRoomIsKeptOnScreenAndALaterTryOpens(): Unit = runBlocking {
        var recovered = 0
        val opening = SharedOpening<String>(scope) { recovered += 1 }
        val refused = runCatching {
            opening.get { throw LibraryException.NoRoomToUpgrade(2_000u, 500u) }
        }
        assertTrue(refused.exceptionOrNull() is LibraryException.NoRoomToUpgrade)
        assertEquals(LibraryUpgrade.NoRoom(2_000, 500), opening.upgrade.value)
        assertEquals(0, recovered)
        assertEquals("library", opening.get { "library" })
        assertNull(opening.upgrade.value)
        assertEquals(1, recovered)
    }

    @Test
    fun anotherFailureShowsNoUpgradeAndIsTriedAgain(): Unit = runBlocking {
        val opening = SharedOpening<String>(scope)
        val failed = runCatching {
            opening.get { report ->
                report(0, 0)
                throw LibraryException.Storage("opening the library: SQLITE_FULL (13)")
            }
        }
        assertTrue(failed.exceptionOrNull() is LibraryException.Storage)
        assertNull(opening.upgrade.value)
        assertEquals("library", opening.get { "library" })
    }

    /** Moving the library waits for the upgrade before closing what it opened. */
    @Test
    fun closingWaitsForARunningUpgrade(): Unit = runBlocking {
        val opening = SharedOpening<String>(scope)
        val slow = SlowOpen()
        launch(Dispatchers.Default) { opening.get(slow.open) }
        slow.reporting.await()
        val closed = mutableListOf<String>()
        var worked = false
        val moving = launch(Dispatchers.Default, CoroutineStart.UNDISPATCHED) {
            opening.whileClosed(close = { closed += it }) { worked = true }
        }
        delay(100)
        assertFalse(worked)
        slow.end.complete("library")
        withTimeout(5_000) { moving.join() }
        assertTrue(worked)
        assertEquals(listOf("library"), closed)
        assertEquals("again", opening.get { "again" })
    }

    @Test
    fun thePercentageIsUnknownUntilTheRowsAreCounted() {
        assertNull(LibraryUpgrade.Running(0, 0).percent)
        assertEquals(0, LibraryUpgrade.Running(0, 900).percent)
        assertEquals(33, LibraryUpgrade.Running(1, 3).percent)
        assertEquals(100, LibraryUpgrade.Running(3, 3).percent)
    }

    /** A library not open yet is not an empty one. */
    @Test
    fun theReaderGoesOnlineByItselfOnlyWhenTheLibraryIsKnownToHaveNoPacks() {
        assertFalse(searchesOnline(chosen = null, hasPacks = null, workingOffline = false))
        assertTrue(searchesOnline(chosen = null, hasPacks = false, workingOffline = false))
        assertFalse(searchesOnline(chosen = null, hasPacks = true, workingOffline = false))
        assertTrue(searchesOnline(chosen = true, hasPacks = null, workingOffline = false))
        assertFalse(searchesOnline(chosen = true, hasPacks = false, workingOffline = true))
    }

    @Test
    fun noRoomElsewhereSaysHowMuchAndThatThePacksAreUntouched() {
        assertEquals(
            "There is not enough free space to upgrade your library: 1.5 GB is needed and " +
                "200 MB is free. Your packs are untouched.",
            packErrorMessage(LibraryException.NoRoomToUpgrade(1_500_000_000u, 200_000_000u)),
        )
    }
}
