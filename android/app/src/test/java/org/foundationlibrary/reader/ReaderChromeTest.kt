package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReaderChromeTest {
    @Test
    fun onlyShortWindowsAreCompact() {
        assertFalse(ReaderChrome.isCompact(891)) // A54 portrait
        assertFalse(ReaderChrome.isCompact(480))
        assertTrue(ReaderChrome.isCompact(411)) // A54 landscape
    }

    @Test
    fun portraitSizesAreUnchanged() {
        assertEquals(56, ReaderChrome.bottomBarMinHeightDp(false))
        assertNull(ReaderChrome.searchFieldHeightDp(false))
        assertEquals(8, ReaderChrome.searchTopPaddingDp(false))
        assertEquals(6, ReaderChrome.searchBottomPaddingDp(false))
    }

    @Test
    fun compactChromeIsSmallerButKeepsTouchTargets() {
        assertTrue(ReaderChrome.bottomBarMinHeightDp(true) < ReaderChrome.bottomBarMinHeightDp(false))
        assertTrue(ReaderChrome.bottomBarMinHeightDp(true) >= ReaderChrome.MIN_TARGET_DP)
        assertTrue(ReaderChrome.searchFieldHeightDp(true)!! >= ReaderChrome.MIN_TARGET_DP)
        assertTrue(ReaderChrome.searchTopPaddingDp(true) < ReaderChrome.searchTopPaddingDp(false))
        assertTrue(ReaderChrome.searchBottomPaddingDp(true) < ReaderChrome.searchBottomPaddingDp(false))
    }
}
