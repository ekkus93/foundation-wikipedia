package org.foundationlibrary.reader

import android.content.Context
import android.widget.FrameLayout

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
 * The views are swapped here and not by Compose: an AndroidView keyed on the
 * article runs the leaving view's `update` once more with the new article.
 */
internal class ArticleViewHost(context: Context) : FrameLayout(context) {
    private var article: String? = null

    /** The view shown, once there has been one. */
    var view: SelectionWebView? = null
        private set

    /** The view for [article]: the one shown, or one from [create] in its place. */
    fun viewFor(article: String, create: (Context) -> SelectionWebView): SelectionWebView {
        val old = view
        if (old != null && this.article == article) return old
        val new = create(context)
        // Asked while the old view is still there.
        new.focusWanted = old?.isAccessibilityFocused == true
        release()
        this.article = article
        view = new
        addView(new, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        // Its size at once, so that the page loads into a view as large as
        // the last one and can go straight to a place in it.
        if (width > 0 && height > 0) {
            new.measure(
                MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY),
            )
            new.layout(0, 0, width, height)
        }
        return new
    }

    /** Destroy the view shown. */
    fun release() {
        view?.release()
        view = null
        article = null
    }
}
