package org.foundationlibrary.reader

import android.content.Context
import android.graphics.Rect
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.webkit.WebView
import android.widget.Toast

/**
 * The reader's WebView, whose text-selection menu always offers "Ask about
 * this".
 *
 * The WebView lists every app's PROCESS_TEXT action, which is how the selected
 * text reaches [AskSelectionActivity] without the reader running JavaScript or
 * touching the clipboard. Some phones leave out every app's action until the
 * user switches it on (Samsung's "Manage apps", off for all apps by default),
 * so the reader's own action never showed. When that happens this adds an "Ask
 * about this" item that opens the phone's own list to switch it on.
 */
class SelectionWebView(context: Context) : WebView(context) {
    override fun startActionMode(callback: ActionMode.Callback?, type: Int): ActionMode? =
        super.startActionMode(callback?.let { AskAboutThisCallback(context, it) }, type)

    override fun startActionMode(callback: ActionMode.Callback?): ActionMode? =
        super.startActionMode(callback?.let { AskAboutThisCallback(context, it) })
}

private class AskAboutThisCallback(
    private val context: Context,
    private val delegate: ActionMode.Callback,
) : ActionMode.Callback2() {
    /** The menu last shown, which holds the phone's "Manage apps" item. */
    private var menu: Menu? = null

    override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean =
        delegate.onCreateActionMode(mode, menu).also { offerAsk(menu) }

    override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean =
        delegate.onPrepareActionMode(mode, menu).also { offerAsk(menu) }

    override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
        if (SelectionMenu.isAskItem(item, context.packageName)) {
            // The selection now belongs to the chat sheet: close the menu,
            // which would otherwise stay over the sheet (the WebView keeps it
            // open for a reply that never comes; nothing in the page changes).
            return delegate.onActionItemClicked(mode, item).also { mode.finish() }
        }
        if (item.itemId != SelectionMenu.ASK_ITEM_ID) return delegate.onActionItemClicked(mode, item)
        val manage = menu?.let(SelectionMenu::manageAppsItem) ?: return false
        Toast.makeText(context, R.string.ask_about_selection_turn_on, Toast.LENGTH_LONG).show()
        return delegate.onActionItemClicked(mode, manage)
    }

    override fun onDestroyActionMode(mode: ActionMode) {
        menu = null
        delegate.onDestroyActionMode(mode)
    }

    override fun onGetContentRect(mode: ActionMode, view: View, outRect: Rect) {
        if (delegate is ActionMode.Callback2) delegate.onGetContentRect(mode, view, outRect)
        else super.onGetContentRect(mode, view, outRect)
    }

    private fun offerAsk(menu: Menu) {
        this.menu = menu
        SelectionMenu.offerAsk(menu, context.packageName, context.getString(R.string.ask_about_selection))
    }
}

/** Selection menu rules, kept apart from the WebView so they can be unit tested. */
object SelectionMenu {
    const val ASK_ITEM_ID = 0x0a5c

    private fun items(menu: Menu): List<MenuItem> = (0 until menu.size()).map(menu::getItem)

    /** Whether [item] is the WebView's own item that starts [AskSelectionActivity]. */
    fun isAskItem(item: MenuItem, ownPackage: String): Boolean =
        item.intent?.component?.let {
            it.packageName == ownPackage && it.className == AskSelectionActivity::class.java.name
        } == true

    /** The WebView's own "Ask about this" item, when the phone shows it. */
    fun askItem(menu: Menu, ownPackage: String): MenuItem? =
        items(menu).firstOrNull { isAskItem(it, ownPackage) }

    /** The phone's item for choosing which apps' text actions are shown. */
    fun manageAppsItem(menu: Menu): MenuItem? = items(menu).firstOrNull { item ->
        item.intent?.component?.let {
            it.packageName == "com.android.settings" && it.className.contains("ProcessText")
        } == true
    }

    /** What to do about "Ask about this" in a menu (see [planAsk]). */
    sealed interface AskPlan {
        /** Leave the menu as the WebView made it. */
        data object None : AskPlan

        /** The WebView's own item is shown: promote it, and drop a stale stand-in. */
        data class Promote(val removeStandIn: Boolean) : AskPlan

        /** Add the stand-in at [order]. */
        data class Add(val order: Int) : AskPlan
    }

    /**
     * The order that puts "Ask about this" straight after Copy, so it is
     * among the first items of the floating toolbar and not past the ⋮: the
     * order of Copy (a later item added with the same order sorts after it),
     * else the first item's, else 0.
     */
    fun primaryOrder(copyOrder: Int?, firstOrder: Int?): Int = copyOrder ?: firstOrder ?: 0

    /**
     * The decision, kept free of the Android menu: [webViewItem] is the
     * WebView's own item, [standIn] ours from an earlier prepare, [manageApps]
     * the phone's list for switching actions on.
     */
    fun planAsk(webViewItem: Boolean, standIn: Boolean, manageApps: Boolean, copyOrder: Int?, firstOrder: Int?): AskPlan =
        when {
            webViewItem -> AskPlan.Promote(removeStandIn = standIn)
            standIn || !manageApps -> AskPlan.None
            else -> AskPlan.Add(primaryOrder(copyOrder, firstOrder))
        }

    // On the primary floating toolbar where the platform allows it; the
    // toolbar keeps the rest in its ⋮ when it runs out of room.
    private const val PRIMARY = MenuItem.SHOW_AS_ACTION_ALWAYS or MenuItem.SHOW_AS_ACTION_WITH_TEXT

    /**
     * Make "Ask about this" show on the primary toolbar, once. Where the
     * phone shows the WebView's own item, that item is promoted (and no second
     * one is added). Where the phone left out the reader's own action but
     * offers its list to switch actions on, an item that opens that list is
     * added, right after Copy. Otherwise the menu is left as the WebView made it.
     */
    fun offerAsk(menu: Menu, ownPackage: String, title: CharSequence) {
        val all = items(menu)
        val own = all.firstOrNull { isAskItem(it, ownPackage) }
        val copy = all.firstOrNull { it.itemId == android.R.id.copy }
        val plan = planAsk(
            webViewItem = own != null,
            standIn = menu.findItem(ASK_ITEM_ID) != null,
            manageApps = manageAppsItem(menu) != null,
            copyOrder = copy?.order,
            firstOrder = all.minOfOrNull { it.order },
        )
        when (plan) {
            AskPlan.None -> Unit
            is AskPlan.Promote -> {
                own?.setShowAsAction(PRIMARY)
                if (plan.removeStandIn) menu.removeItem(ASK_ITEM_ID)
            }
            is AskPlan.Add -> {
                val manage = manageAppsItem(menu) ?: return
                menu.add(manage.groupId, ASK_ITEM_ID, plan.order, title).setShowAsAction(PRIMARY)
            }
        }
    }
}
