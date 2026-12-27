package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.WebResourceRequest
import android.view.MotionEvent
import android.webkit.WebView
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import java.io.File
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadow.api.Shadow
import org.robolectric.shadows.ShadowWebView

/**
 * A WebView that reports a draw only when the test says so, and has the page
 * height the test gives it.
 */
@Implements(WebView::class)
class DrawingShadowWebView : ShadowWebView() {
    private val waiting = mutableListOf<WebView.VisualStateCallback>()
    var pageHeight = 0

    @Implementation
    fun postVisualStateCallback(requestId: Long, callback: WebView.VisualStateCallback) {
        waiting += callback
    }

    @Implementation
    fun getContentHeight(): Int = pageHeight

    /** So that the page can be scrolled further, as the search bar asks. */
    @Implementation
    fun computeVerticalScrollRange(): Int = pageHeight

    fun draw() {
        val drawn = waiting.toList()
        waiting.clear()
        drawn.forEach { it.onComplete(0) }
    }
}

/**
 * REM-022: WebView keeps an accessibility node for everything a page had, and
 * does not let go of them when the same view loads another page; only
 * destroying the view does. So each article gets a view of its own and the one
 * before is destroyed.
 *
 * The JVM has no Chromium, so these show only what the fix relies on: which
 * view shows what, when the one before goes, and that the others are
 * destroyed. The memory itself, and what is on the screen between two
 * articles, are seen on a device.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(
    sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi",
    shadows = [DrawingShadowWebView::class],
)
class ReaderWebViewTest {
    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(LargeArticles(), Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private fun webViews(): List<WebView> {
        val found = mutableListOf<WebView>()
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) found += view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found
    }

    private fun webView(): WebView = webViews().single()

    private fun html(web: WebView): String {
        var page = ""
        compose.runOnUiThread { page = (web.tag as? LoadedPage)?.html.orEmpty() }
        return page
    }

    private fun page(): String = webViews().firstOrNull()?.let(::html).orEmpty()

    /** The newest view, once given article [n], whether or not it is seen yet. */
    private fun viewOf(n: Int): WebView {
        compose.waitUntil(10_000) { "marker$n " in page() }
        return webViews().first()
    }

    private fun shadow(web: WebView): DrawingShadowWebView = Shadow.extract(web)

    private fun finish(web: WebView, n: Int) {
        compose.runOnUiThread {
            shadowOf(web).webViewClient.onPageFinished(web, "https://foundation.invalid/wiki/Article$n")
        }
        compose.waitForIdle()
    }

    private fun draw(web: WebView) {
        compose.runOnUiThread { shadow(web).draw() }
        compose.waitForIdle()
    }

    private fun idle(ms: Long) {
        compose.runOnUiThread { shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(ms)) }
        compose.waitForIdle()
    }

    private fun waitForPage(n: Int): WebView {
        val web = viewOf(n)
        finish(web, n)
        draw(web)
        return web
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun open(n: Int): WebView {
        compose.onNode(hasSetTextAction()).performTextClearance()
        compose.onNode(hasSetTextAction()).performTextInput("q$n")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Article$n").fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithText("Article$n").onFirst().performClick()
        return waitForPage(n)
    }

    private fun tap(web: WebView, address: String) {
        compose.runOnUiThread {
            val request = object : WebResourceRequest {
                override fun getUrl() = Uri.parse(address)
                override fun isForMainFrame() = true
                override fun isRedirect() = false
                override fun hasGesture() = true
                override fun getMethod() = "GET"
                override fun getRequestHeaders() = emptyMap<String, String>()
            }
            shadowOf(web).webViewClient.shouldOverrideUrlLoading(web, request)
        }
        compose.waitForIdle()
    }

    private fun follow(web: WebView, n: Int): WebView {
        tap(web, "https://foundation.invalid/wiki/Article$n")
        return waitForPage(n)
    }

    private fun assertGone(old: WebView, shown: WebView) {
        assertNotSame(old, shown)
        compose.runOnUiThread {
            assertTrue("the old view was not destroyed", shadowOf(old).wasDestroyCalled())
            assertNull("the old view is still attached", old.parent)
            assertNull("the old view still holds its page", old.tag)
        }
    }

    @Test
    fun eachArticleHasItsOwnViewAndTheOneBeforeIsDestroyed() {
        val first = open(1)
        val second = open(2)
        assertGone(first, second)
        val linked = follow(second, 3)
        assertGone(second, linked)
        back()
        val returned = waitForPage(2)
        assertGone(linked, returned)
        compose.runOnUiThread { assertTrue(!shadowOf(returned).wasDestroyCalled()) }
    }

    @Test
    fun theSameArticleLaidOutAgainKeepsItsView() {
        val web = open(1)
        val before = page()
        tap(web, DISMISS_NOTICE_URL)
        compose.waitUntil(10_000) { page() != before }
        assertSame(web, webView())
        compose.runOnUiThread { assertTrue(!shadowOf(web).wasDestroyCalled()) }
    }

    @Test
    fun recreatingTheActivityDestroysTheView() {
        val old = open(1)
        compose.activityRule.scenario.recreate()
        compose.waitForIdle()
        compose.runOnUiThread {
            assertTrue("the view outlived its activity", shadowOf(old).wasDestroyCalled())
        }
    }

    private fun turnOnTouchExploration() = compose.runOnUiThread {
        val manager = compose.activity.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
        shadowOf(manager).setEnabled(true)
        shadowOf(manager).setTouchExplorationEnabled(true)
    }

    /** Follow a link to article 2 and return what is asked of the new view. */
    private fun askedOfTheNextView(first: WebView): List<Int> {
        tap(first, "https://foundation.invalid/wiki/Article2")
        val second = viewOf(2)
        val asked = mutableListOf<Int>()
        compose.runOnUiThread {
            second.accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
                    asked += action
                    return true
                }
            }
        }
        waitForPage(2)
        compose.runOnUiThread { shadowOf(Looper.getMainLooper()).idle() }
        return asked
    }

    @Test
    fun aScreenReaderElsewhereIsNotMovedToTheNextArticle() {
        turnOnTouchExploration()
        assertEquals(emptyList<Int>(), askedOfTheNextView(open(1)))
    }

    @Test
    fun accessibilityFocusOnTheArticleMovesToTheNextOne() {
        turnOnTouchExploration()
        val first = open(1)
        compose.runOnUiThread {
            // What TalkBack does when it lands in the page. Hidden from apps,
            // and the JVM's WebView ignores the public action.
            View::class.java.getMethod("requestAccessibilityFocus").invoke(first)
            assertTrue(first.isAccessibilityFocused)
        }
        assertEquals(listOf(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS), askedOfTheNextView(first))
    }

    private fun destroyed(web: WebView): Boolean {
        var destroyed = false
        compose.runOnUiThread { destroyed = shadowOf(web).wasDestroyCalled() }
        return destroyed
    }

    /** [old] is still seen, over [new]. */
    private fun assertStillSeen(old: WebView, new: WebView) {
        assertFalse("the old view was destroyed too soon", destroyed(old))
        compose.runOnUiThread {
            val host = old.parent as ViewGroup
            assertSame("the views are not in one place", host, new.parent)
            assertTrue("the old view is not over the new one", host.indexOfChild(old) > host.indexOfChild(new))
            assertEquals(View.VISIBLE, old.visibility)
            assertEquals(View.VISIBLE, new.visibility)
        }
    }

    private fun followUndrawn(web: WebView, n: Int): WebView {
        tap(web, "https://foundation.invalid/wiki/Article$n")
        return viewOf(n)
    }

    @Test
    fun theOldArticleStaysUntilTheNewOneIsDrawn() {
        val first = open(1)
        val second = followUndrawn(first, 2)
        assertStillSeen(first, second)
        finish(second, 2)
        assertStillSeen(first, second)
        draw(second)
        assertGone(first, second)
        assertEquals(listOf(second), webViews())
    }

    @Test
    fun onBackTheOldArticleStaysUntilTheSavedPlaceIsDrawn() {
        val first = open(1)
        compose.runOnUiThread {
            shadow(first).pageHeight = 3_000
            first.scrollTo(0, 1_200)
        }
        val second = follow(first, 2)
        back()
        val again = viewOf(1)
        compose.runOnUiThread { shadow(again).pageHeight = 3_000 }
        finish(again, 1)
        draw(again)
        // Drawn at its top, and not yet at the saved place.
        assertStillSeen(second, again)
        idle(200)
        compose.runOnUiThread { assertEquals(1_200, again.scrollY) }
        assertStillSeen(second, again)
        draw(again)
        assertGone(second, again)
    }

    @Test
    fun aPageThatNeverReportsADrawDoesNotKeepTheOldOne() {
        val first = open(1)
        val second = followUndrawn(first, 2)
        finish(second, 2)
        assertStillSeen(first, second)
        idle(2_500)
        assertGone(first, second)
        assertEquals(listOf(second), webViews())
    }

    @Test
    fun theFirstViewIsCoveredInThePageColourUntilDrawn() {
        compose.onNode(hasSetTextAction()).performTextInput("q1")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Article1").fetchSemanticsNodes().isNotEmpty() }
        // The welcome page's view was drawn over by nothing before it.
        val welcome = webView()
        compose.runOnUiThread {
            val host = welcome.parent as ViewGroup
            assertEquals(2, host.childCount)
            assertSame(welcome, host.getChildAt(0))
            val cover = host.getChildAt(1)
            assertEquals(ReaderBackground.argb(false), (cover.background as ColorDrawable).color)
            shadowOf(welcome).webViewClient.onPageFinished(welcome, ReaderLinks.ORIGIN + "/")
            shadow(welcome).draw()
            assertEquals(1, host.childCount)
        }
    }

    @Test
    fun fastNavigationEndsOnTheLastArticleAskedFor() {
        val first = open(1)
        val second = followUndrawn(first, 2)
        // Asked of the view not seen yet, as a second quick link would be.
        val third = followUndrawn(second, 3)
        assertTrue("the view never seen was kept", destroyed(second))
        assertEquals(2, webViews().size)
        assertStillSeen(first, third)
        back()
        val secondAgain = viewOf(2)
        assertTrue(destroyed(third))
        back()
        val firstAgain = viewOf(1)
        assertTrue(destroyed(secondAgain))
        assertEquals(2, webViews().size)
        assertStillSeen(first, firstAgain)
        // What the dropped views still report changes nothing.
        draw(second)
        draw(third)
        assertStillSeen(first, firstAgain)
        finish(firstAgain, 1)
        draw(firstAgain)
        assertEquals(listOf(firstAgain), webViews())
        assertTrue(destroyed(first))
    }

    @Test
    fun theViewBeingReplacedTakesNoInputLoadsNothingAndIsNotRead() {
        turnOnTouchExploration()
        val first = open(1)
        compose.runOnUiThread {
            shadow(first).pageHeight = 3_000
            first.scrollTo(0, 1_200)
        }
        val second = followUndrawn(first, 2)
        var touches = 0
        compose.runOnUiThread {
            assertEquals(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS, first.importantForAccessibility)
            assertTrue(first.settings.blockNetworkLoads)
            val client = shadowOf(first).webViewClient
            val document = object : WebResourceRequest {
                override fun getUrl() = Uri.parse("https://foundation.invalid/wiki/Article2")
                override fun isForMainFrame() = true
                override fun isRedirect() = false
                override fun hasGesture() = false
                override fun getMethod() = "GET"
                override fun getRequestHeaders() = emptyMap<String, String>()
            }
            assertEquals(403, client.shouldInterceptRequest(first, document)?.statusCode)
            assertTrue(client.shouldOverrideUrlLoading(first, document))

            first.setOnTouchListener { _, _ -> touches++; false }
            second.setOnTouchListener { _, _ -> touches++; false }
            val host = first.parent as ViewGroup
            host.measure(
                View.MeasureSpec.makeMeasureSpec(720, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(1_200, View.MeasureSpec.EXACTLY),
            )
            host.layout(0, 0, 720, 1_200)
            for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
                val event = MotionEvent.obtain(0, 0, action, 100f, 100f, 0)
                host.dispatchTouchEvent(event)
                event.recycle()
            }
            // Its scrolling is not saved over the new article's place.
            first.scrollTo(0, 3_000)
        }
        assertEquals(0, touches)
        finish(second, 2)
        draw(second)
        back()
        val again = viewOf(1)
        compose.runOnUiThread { shadow(again).pageHeight = 3_000 }
        finish(again, 1)
        draw(again)
        idle(200)
        compose.runOnUiThread { assertEquals(1_200, again.scrollY) }
    }

    private fun finishAt(web: WebView, address: String) {
        compose.runOnUiThread { shadowOf(web).webViewClient.onPageFinished(web, address) }
        compose.waitForIdle()
    }

    private fun tall(web: WebView) = compose.runOnUiThread { shadow(web).pageHeight = 3_000 }

    private fun scroll(web: WebView, y: Int) {
        compose.runOnUiThread { web.scrollTo(0, y) }
        compose.waitForIdle()
    }

    private fun assertAt(web: WebView, y: Int) = compose.runOnUiThread { assertEquals(y, web.scrollY) }

    /** Let any restoring and drawing still owed happen. */
    private fun settle(web: WebView) {
        repeat(2) {
            draw(web)
            idle(4_000)
        }
    }

    /**
     * A link within the page, as seen on the A54: WebView reports the page
     * finished again, and only then has the view scrolled.
     */
    private fun jump(web: WebView, anchor: String, y: Int) {
        finishAt(web, "https://foundation.invalid/wiki/Article1#$anchor")
        draw(web)
        scroll(web, y)
        settle(web)
    }

    /** Article 1 scrolled to 1200, then article 2 and Back: article 1 again, not yet finished. */
    private fun backToAScrolledArticle(): WebView {
        val first = open(1)
        tall(first)
        scroll(first, 1_200)
        follow(first, 2)
        back()
        return viewOf(1).also(::tall)
    }

    /** Article 1 scrolled to 1200 and given its document again, not yet finished. */
    private fun reloadedAt1200(): WebView {
        val web = open(1)
        tall(web)
        scroll(web, 1_200)
        val before = html(web)
        tap(web, DISMISS_NOTICE_URL)
        compose.waitUntil(10_000) { html(web) != before }
        return web
    }

    private fun touch(web: WebView) = compose.runOnUiThread {
        val event = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 10f, 10f, 0)
        web.dispatchTouchEvent(event)
        event.recycle()
    }

    @Test
    fun aJumpWithinThePageStaysAndIsThePlaceRemembered() {
        val web = open(1)
        tall(web)
        scroll(web, 1_200)
        jump(web, "cite_note-1", 2_400)
        assertAt(web, 2_400)
        jump(web, "cite_ref-2", 600)
        assertAt(web, 600)
        jump(web, "cite_note-2", 2_000)
        assertAt(web, 2_000)
        follow(web, 2)
        back()
        val again = viewOf(1).also(::tall)
        finish(again, 1)
        settle(again)
        assertAt(again, 2_000)
    }

    @Test
    fun aJumpBeforeTheSavedPlaceIsBackIsNotUndone() {
        val again = backToAScrolledArticle()
        finish(again, 1)
        // Loaded, and a link followed before the saved place was put back.
        finishAt(again, "https://foundation.invalid/wiki/Article1#cite_note-1")
        scroll(again, 2_400)
        settle(again)
        assertAt(again, 2_400)
        assertEquals(listOf(again), webViews())
    }

    @Test
    fun aPageTheReaderMovedBeforeItFinishedIsNotPutBack() {
        val web = reloadedAt1200()
        touch(web)
        scroll(web, 600)
        finish(web, 1)
        settle(web)
        assertAt(web, 600)
    }

    @Test
    fun aTapThatMovesNothingStillLeavesTheSavedPlaceToBePutBack() {
        val web = reloadedAt1200()
        scroll(web, 0)
        touch(web)
        finish(web, 1)
        settle(web)
        assertAt(web, 1_200)
    }

    @Test
    fun theSameArticleLaidOutAgainKeepsItsPlace() {
        val web = reloadedAt1200()
        // The new document starts at its top.
        scroll(web, 0)
        finish(web, 1)
        settle(web)
        assertAt(web, 1_200)
    }

    @Test
    fun aPageReportedFinishedTwiceStillGoesToItsSavedPlace() {
        // As for a load cut short by another of the same page.
        val again = backToAScrolledArticle()
        finish(again, 1)
        finish(again, 1)
        settle(again)
        assertAt(again, 1_200)
    }

    @Test
    fun forwardReturnsToWhereTheArticleWasLeft() {
        val first = open(1)
        val second = follow(first, 2)
        tall(second)
        scroll(second, 1_800)
        back()
        waitForPage(1)
        compose.onNodeWithContentDescription("Forward").performClick()
        val again = viewOf(2).also(::tall)
        finish(again, 2)
        settle(again)
        assertAt(again, 1_800)
    }

    @Test
    fun aLinkToASectionOfAnotherArticleOpensThatArticle() {
        val first = open(1)
        tap(first, "https://foundation.invalid/wiki/Article2#History")
        val second = waitForPage(2)
        // Seen once it has jumped to the section (ReaderSectionLinkTest).
        finishAt(second, "https://foundation.invalid/wiki/Article2#History")
        draw(second)
        assertGone(first, second)
    }

    @Test
    fun turningAfterAJumpKeepsTheNewPlace() {
        val web = open(1)
        tall(web)
        scroll(web, 1_200)
        jump(web, "cite_note-1", 2_400)
        compose.runOnUiThread {
            shadow(web).pageHeight = 2_000
            // What a new width asks for; the JVM's WebView reports no size.
            (web as SelectionWebView).place.widthChanged()
        }
        idle(4_000)
        assertAt(web, 1_600)
    }

    private fun searchFields() = compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().size

    /** An article scrolled down, so that the search bar is put away. */
    private fun readingWithTheBarHidden(): WebView {
        val web = open(1)
        tall(web)
        scroll(web, 1_200)
        assertEquals(0, searchFields())
        return web
    }

    @Test
    fun theSearchBarComesBackWithTheNewArticleNotBeforeIt() {
        val first = readingWithTheBarHidden()
        val second = followUndrawn(first, 2)
        // The old article is still seen: nothing may move it.
        assertEquals(0, searchFields())
        finish(second, 2)
        assertEquals(0, searchFields())
        draw(second)
        assertEquals(1, searchFields())
    }

    @Test
    fun theSearchBarStaysWhenAResultIsOpenedAfterGoingBackToTheResults() {
        readingWithTheBarHidden()
        back()
        assertEquals(1, searchFields())
        compose.onAllNodesWithText("Article1").onFirst().performClick()
        compose.waitForIdle()
        assertEquals(1, searchFields())
    }
}
