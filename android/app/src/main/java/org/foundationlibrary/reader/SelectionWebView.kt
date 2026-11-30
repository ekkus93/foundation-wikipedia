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

    /**
     * Add "Ask about this", once, when the phone left out the reader's own
     * action but offers its list to switch actions on. Otherwise the menu is
     * left as the WebView made it.
     */
    fun offerAsk(menu: Menu, ownPackage: String, title: CharSequence) {
        if (askItem(menu, ownPackage) != null || menu.findItem(ASK_ITEM_ID) != null) return
        val manage = manageAppsItem(menu) ?: return
        menu.add(manage.groupId, ASK_ITEM_ID, manage.order - 1, title)
    }
}
