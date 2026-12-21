package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReaderBackTest {
    @Test
    fun theReaderStepsHistoryOnlyWhenNothingIsOpenAboveIt() {
        assertTrue(readerOwnsBack(hidden = false, canGoBack = true, overlayOpen = false))
        assertFalse(readerOwnsBack(hidden = false, canGoBack = true, overlayOpen = true))
        assertFalse(readerOwnsBack(hidden = true, canGoBack = true, overlayOpen = false))
        assertFalse(readerOwnsBack(hidden = false, canGoBack = false, overlayOpen = false))
    }

    @Test
    fun backWithTheChatOpenLowersThenClosesItAndOnlyThenNavigates() {
        var shell = ReaderShellState(offline = true).showChat()
        val overlay = { s: ReaderShellState -> s.chatOpen || s.actionsOpen || s.settingsOpen }
        var navigated = 0
        repeat(2) {
            if (readerOwnsBack(false, true, overlay(shell))) navigated++ else shell = shell.back()
        }
        assertFalse(shell.chatOpen)
        assertEquals(0, navigated)
        assertTrue(readerOwnsBack(false, true, overlay(shell)))
    }

    @Test
    fun theFirstFrameColoursMatchTheReaderPage() {
        assertEquals(0xFF1B1D21.toInt(), ReaderBackground.argb(true))
        assertEquals(0xFFFBF8F1.toInt(), ReaderBackground.argb(false))
    }
}
