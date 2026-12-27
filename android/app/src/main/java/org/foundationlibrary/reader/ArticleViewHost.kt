package org.foundationlibrary.reader

import android.annotation.SuppressLint
import android.content.Context
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout

/**
 * The longest the view before stays over a new one that reports no draw. Well
 * over the blank seen on the A54 (under 0.3 s, 2026-12-27).
 */
internal const val DRAW_TIMEOUT_MS = 2_000L

/** What a reader's view was last given to show: its tag. */
internal data class LoadedPage(val nonce: Long, val html: String)

/**
 * Holds the reader's WebView, and replaces it for another article (REM-022).
 *
 * With an accessibility service on, WebView keeps a node for everything each
 * page had and lets go of none while the view lives: article after article in
 * one view ran out of memory. So each article gets a view of its own and the
 * one before is destroyed. The same article laid out again (theme, images
 * notice, a volume installed) keeps its view, and with it its place.
 *
 * A new view has nothing to show until its page is drawn, so it goes under
 * the one before, which stays on the screen, out of use, until [reveal]. A
 * view with none before it goes under a blank of the page's colour: WebView
 * would show its own near-black (#121212) for a dark page without its style.
 * There are never more than the two.
 *
 * The views are swapped here and not by Compose: an AndroidView keyed on the
 * article runs the leaving view's `update` once more with the new article.
 */
internal class ArticleViewHost(context: Context) : FrameLayout(context) {
    private var article: String? = null

    /** The view shown, once there has been one. */
    var view: SelectionWebView? = null
        private set

    /** What is seen over [view] until it has drawn: the view before, or a blank. */
    private var cover: View? = null

    /** [view] is not yet seen. */
    val covered get() = cover != null

    private val giveUp = Runnable {
        Log.i("FoundationLibrary", "Showed the article without a report that it was drawn")
        view?.let(::reveal)
    }

    /** Told the article of [view] when it is first seen in place of what was there. */
    var onRevealed: (String) -> Unit = {}

    /** The colour of the blank. */
    var pageColor = 0
        set(value) {
            field = value
            cover?.takeUnless { it is SelectionWebView }?.setBackgroundColor(value)
        }

    /** The view for [article]: the one shown, or one from [create] in its place. */
    fun viewFor(article: String, create: (Context) -> SelectionWebView): SelectionWebView {
        val old = view
        if (old != null && this.article == article) return old
        // Asked while the old view can still be read.
        var focusWanted = old?.isAccessibilityFocused == true
        if (old != null) {
            if (cover == null) {
                old.retire()
                cover = old
            } else {
                // Never seen: what covers it stays.
                focusWanted = focusWanted || old.focusWanted
                old.release()
            }
        } else {
            cover = View(context).also {
                it.setBackgroundColor(pageColor)
                it.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                addView(it, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
            }
        }
        // No key reaches a page that is not seen.
        descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
        val new = create(context)
        new.focusWanted = focusWanted
        this.article = article
        view = new
        addView(new, 0, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        // Its size at once, so that the page loads into a view as large as
        // the last one and can go straight to a place in it.
        if (width > 0 && height > 0) {
            new.measure(
                MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY),
            )
            new.layout(0, 0, width, height)
        }
        removeCallbacks(giveUp)
        postDelayed(giveUp, DRAW_TIMEOUT_MS)
        return new
    }

    /**
     * [drawn] has its page on the screen, under what covers it: take that
     * away. Nothing happens for a view since replaced.
     */
    fun reveal(drawn: SelectionWebView) {
        if (drawn !== view || cover == null) return
        uncover()
        drawn.takeWantedFocus()
        article?.let(onRevealed)
    }

    private fun uncover() {
        removeCallbacks(giveUp)
        val over = cover ?: return
        cover = null
        if (over is SelectionWebView) over.release() else removeView(over)
        descendantFocusability = ViewGroup.FOCUS_BEFORE_DESCENDANTS
    }

    /** Destroy the view shown, and the one over it if there is one. */
    fun release() {
        uncover()
        view?.release()
        view = null
        article = null
    }

    // While covered, the finger and pointer reach neither view.
    override fun onInterceptTouchEvent(event: MotionEvent): Boolean = cover != null

    @SuppressLint("ClickableViewAccessibility") // nothing here to click
    override fun onTouchEvent(event: MotionEvent): Boolean = cover != null

    override fun onInterceptHoverEvent(event: MotionEvent): Boolean = cover != null

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
        cover != null || super.dispatchGenericMotionEvent(event)

    override fun dispatchKeyEvent(event: KeyEvent): Boolean =
        cover == null && super.dispatchKeyEvent(event)
}
