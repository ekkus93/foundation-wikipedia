package org.foundationlibrary.reader

import org.foundationlibrary.reader.SelectionMenu.AskPlan
import org.junit.Assert.assertEquals
import org.junit.Test

class SelectionMenuPlanTest {
    @Test
    fun theStandInGoesRightAfterCopyElseFirst() {
        assertEquals(20, SelectionMenu.primaryOrder(copyOrder = 20, firstOrder = 5))
        assertEquals(5, SelectionMenu.primaryOrder(copyOrder = null, firstOrder = 5))
        assertEquals(0, SelectionMenu.primaryOrder(null, null))
    }

    @Test
    fun theStandInIsAddedOnlyWhereThePhoneOffersItsListAndHidesTheAction() {
        assertEquals(
            AskPlan.Add(20),
            SelectionMenu.planAsk(webViewItem = false, standIn = false, manageApps = true, copyOrder = 20, firstOrder = 3),
        )
        assertEquals(
            AskPlan.None,
            SelectionMenu.planAsk(webViewItem = false, standIn = false, manageApps = false, copyOrder = 20, firstOrder = 3),
        )
    }

    @Test
    fun preparingAgainNeverAddsASecondStandIn() {
        assertEquals(
            AskPlan.None,
            SelectionMenu.planAsk(webViewItem = false, standIn = true, manageApps = true, copyOrder = 20, firstOrder = 3),
        )
    }

    @Test
    fun theWebViewsOwnItemIsPromotedAndNeverDuplicated() {
        assertEquals(
            AskPlan.Promote(removeStandIn = false),
            SelectionMenu.planAsk(webViewItem = true, standIn = false, manageApps = true, copyOrder = 20, firstOrder = 3),
        )
        assertEquals(
            AskPlan.Promote(removeStandIn = true),
            SelectionMenu.planAsk(webViewItem = true, standIn = true, manageApps = true, copyOrder = 20, firstOrder = 3),
        )
    }
}
