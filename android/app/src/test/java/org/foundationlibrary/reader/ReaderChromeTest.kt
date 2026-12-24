package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
    fun portraitSizes() {
        assertEquals(64, ReaderChrome.bottomBarMinHeightDp(false))
        assertEquals(8, ReaderChrome.searchTopPaddingDp(false))
        assertEquals(6, ReaderChrome.searchBottomPaddingDp(false))
    }

    @Test
    fun theFloatingBarsMarginShrinksSideways() {
        assertTrue(ReaderChrome.bottomBarMarginDp(true) < ReaderChrome.bottomBarMarginDp(false))
    }

    @Test
    fun compactChromeIsSmallerButKeepsTouchTargets() {
        assertTrue(ReaderChrome.bottomBarMinHeightDp(true) < ReaderChrome.bottomBarMinHeightDp(false))
        assertTrue(ReaderChrome.bottomBarMinHeightDp(true) >= ReaderChrome.MIN_TARGET_DP)
        assertTrue(ReaderChrome.searchTopPaddingDp(true) < ReaderChrome.searchTopPaddingDp(false))
        assertTrue(ReaderChrome.searchBottomPaddingDp(true) < ReaderChrome.searchBottomPaddingDp(false))
    }
}
