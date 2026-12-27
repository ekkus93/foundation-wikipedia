package org.foundationlibrary.reader

import android.content.Context
import android.graphics.Rect
import android.os.SystemClock
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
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
    /** Told true when a text selection starts and false when it ends. */
    var onSelectionChanged: (Boolean) -> Unit = {}

    private var active: AskAboutThisCallback? = null

    /**
     * Replaced or destroyed; a tap still on its way must not ask it anything.
     */
    var retired = false
        private set

    /** A screen reader was in the view this one replaces. */
    var focusWanted = false

    /**
     * Put the screen reader back on the page, now that there is one: the view
     * it was in is gone. Its next swipe goes to the title, first on the page.
     */
    fun takeWantedFocus() {
        if (!focusWanted) return
        focusWanted = false
        post {
            if (!retired) performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
        }
    }

    /**
     * Take the view out of use while it may still be seen: it stays as it is,
     * and nothing moves it, leads from it, loads for it, keeps its place or
     * reads it.
     */
    fun retire() {
        if (retired) return
        retired = true
        // Its menu is a window of its own, which the host cannot cover.
        active?.finish()
        place.newPage()
        onSelectionChanged = {}
        setOnTouchListener(null)
        setOnScrollChangeListener(null)
        // A touch ends a fling still under way.
        val now = SystemClock.uptimeMillis()
        for (action in intArrayOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_CANCEL)) {
            val event = MotionEvent.obtain(now, now, action, 0f, 0f, 0)
            dispatchTouchEvent(event)
            event.recycle()
        }
        stopLoading()
        // Nothing more is fetched for it, whatever its page was.
        settings.blockNetworkLoads = true
        webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?) = true
            override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?) = refuseResource()
        }
        clearFocus()
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    /**
     * Take the view out of use for good. Until [destroy], WebView keeps what
     * it holds for the view, among it the accessibility nodes of its pages.
     */
    fun release() {
        retire()
        tag = null
        (parent as? ViewGroup)?.removeView(this)
        destroy()
    }

    /** The reader's place in the page shown, kept when the page is laid out again. */
    internal val place = ReaderPlace(
        object : PlaceView {
            override val contentPx: Int get() = (contentHeight * resources.displayMetrics.density).toInt()
            override val viewportPx: Int get() = height
            override fun scrollTo(y: Int) = this@SelectionWebView.scrollTo(0, y)
            override fun later(delayMs: Long, block: () -> Unit) {
                postDelayed(block, delayMs)
            }
        },
    )

    override fun onSizeChanged(w: Int, h: Int, ow: Int, oh: Int) {
        super.onSizeChanged(w, h, ow, oh)
        // Only a new width reflows the text; the bars and keyboard change the height.
        if (ow != 0 && w != ow) place.widthChanged()
    }

    private fun wrap(callback: ActionMode.Callback?): ActionMode.Callback? =
        callback?.let { AskAboutThisCallback(context, it, ::selectionChanged).also { wrapped -> active = wrapped } }

    private fun selectionChanged(callback: AskAboutThisCallback, selecting: Boolean) {
        if (!selecting && active !== callback) return // a newer selection already began
        if (!selecting) active = null
        onSelectionChanged(selecting)
    }

    /**
     * The same as choosing "Ask about this" in the selection menu, for the
     * reader's own button. False when no selection is active.
     */
    fun askAboutSelection(): Boolean = active?.ask() ?: false

    override fun startActionMode(callback: ActionMode.Callback?, type: Int): ActionMode? =
        super.startActionMode(wrap(callback), type)

    override fun startActionMode(callback: ActionMode.Callback?): ActionMode? =
        super.startActionMode(wrap(callback))
}

private class AskAboutThisCallback(
    private val context: Context,
    private val delegate: ActionMode.Callback,
    private val selectionChanged: (AskAboutThisCallback, Boolean) -> Unit,
) : ActionMode.Callback2() {
    /** The menu last shown, which holds the phone's "Manage apps" item. */
    private var menu: Menu? = null
    private var mode: ActionMode? = null

    override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean =
        delegate.onCreateActionMode(mode, menu).also { created ->
            offerAsk(menu)
            if (created) {
                this.mode = mode
                selectionChanged(this, true)
            }
        }

    /** Close the selection menu, if it is open. */
    fun finish() {
        mode?.finish()
    }

    /** Ask about the selection as the menu item would; false if there is none. */
    fun ask(): Boolean {
        val mode = mode ?: return false
        val menu = menu ?: return false
        val own = SelectionMenu.askItem(menu, context.packageName)
        return when (SelectionMenu.askAction(ownItem = own != null, manageApps = SelectionMenu.manageAppsItem(menu) != null)) {
            SelectionMenu.AskAction.ProcessText -> onActionItemClicked(mode, own ?: return false)
            SelectionMenu.AskAction.TurnOn -> turnOn(mode)
            SelectionMenu.AskAction.Unavailable -> false
        }
    }

    private fun turnOn(mode: ActionMode): Boolean {
        val manage = menu?.let(SelectionMenu::manageAppsItem) ?: return false
        Toast.makeText(context, R.string.ask_about_selection_turn_on, Toast.LENGTH_LONG).show()
        return delegate.onActionItemClicked(mode, manage)
    }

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
        return turnOn(mode)
    }

    override fun onDestroyActionMode(mode: ActionMode) {
        menu = null
        this.mode = null
        delegate.onDestroyActionMode(mode)
        selectionChanged(this, false)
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

    /** What the reader's own "Ask about this" button does for a menu. */
    enum class AskAction {
        /** The WebView's own item is in the menu: choose it. */
        ProcessText,

        /** The phone hides our action: say so and open its list to switch it on. */
        TurnOn,

        /** Neither is in the menu. */
        Unavailable,
    }

    fun askAction(ownItem: Boolean, manageApps: Boolean): AskAction = when {
        ownItem -> AskAction.ProcessText
        manageApps -> AskAction.TurnOn
        else -> AskAction.Unavailable
    }

    /**
     * Whether the reader shows its own "Ask about this" button: while text is
     * selected in an offline article (chat works only on those) and nothing
     * covers the reader.
     */
    fun showAskButton(selecting: Boolean, offlineArticleShown: Boolean, coveredByChatOrSettings: Boolean): Boolean =
        selecting && offlineArticleShown && !coveredByChatOrSettings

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
