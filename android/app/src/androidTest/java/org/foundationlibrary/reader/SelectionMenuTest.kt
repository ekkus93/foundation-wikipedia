package org.foundationlibrary.reader

import android.content.ComponentName
import android.content.Intent
import android.view.Menu
import android.view.View
import android.widget.PopupMenu
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOB-003: the reader's selection menu offers "Ask about this" even where the
 * phone hides apps' text actions (Samsung's "Manage apps", found on the A54).
 */
@RunWith(AndroidJUnit4::class)
class SelectionMenuTest {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val own get() = context.packageName

    private fun withMenu(block: (Menu) -> Unit) {
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            block(PopupMenu(context, View(context)).menu)
        }
    }

    private fun Menu.addCopy() = add(Menu.NONE, android.R.id.copy, 20, "Copy")

    private fun Menu.addAction(component: ComponentName, title: String) =
        add(1, Menu.NONE, 100, title).setIntent(
            Intent(Intent.ACTION_PROCESS_TEXT).setComponent(component),
        )

    private val samsungManageApps = ComponentName(
        "com.android.settings",
        "com.samsung.android.settings.display.SecProcessTextManageAppsFragment",
    )

    @Test
    fun whereThePhoneHidesTheActionAskOpensItsListToTurnItOn() = withMenu { menu ->
        menu.addCopy()
        menu.addAction(samsungManageApps, "Manage apps")
        SelectionMenu.offerAsk(menu, own, "Ask about this")
        SelectionMenu.offerAsk(menu, own, "Ask about this") // prepared again
        val asks = (0 until menu.size()).map(menu::getItem).filter { it.title == "Ask about this" }
        assertEquals(1, asks.size)
        assertEquals(SelectionMenu.ASK_ITEM_ID, asks.single().itemId)
        assertEquals("Manage apps", SelectionMenu.manageAppsItem(menu)?.title)
    }

    @Test
    fun whereTheWebViewShowsTheActionNothingIsAdded() = withMenu { menu ->
        menu.addCopy()
        val ask = menu.addAction(
            ComponentName(own, AskSelectionActivity::class.java.name), "Ask about this",
        )
        menu.addAction(samsungManageApps, "Manage apps")
        SelectionMenu.offerAsk(menu, own, "Ask about this")
        assertEquals(3, menu.size())
        assertTrue(SelectionMenu.isAskItem(ask, own))
        assertNull(menu.findItem(SelectionMenu.ASK_ITEM_ID))
    }

    @Test
    fun anotherAppsActionOrAPlainMenuIsLeftAlone() = withMenu { menu ->
        menu.addCopy()
        val other = menu.addAction(
            ComponentName("com.example", AskSelectionActivity::class.java.name), "Ask about this",
        )
        SelectionMenu.offerAsk(menu, own, "Ask about this")
        assertEquals(2, menu.size())
        assertTrue(!SelectionMenu.isAskItem(other, own))
        assertNull(SelectionMenu.manageAppsItem(menu))
    }
}
