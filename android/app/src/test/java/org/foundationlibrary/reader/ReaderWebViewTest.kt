package org.foundationlibrary.reader

import android.app.Application
import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.WebResourceRequest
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
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertEquals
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

/**
 * REM-022: WebView keeps an accessibility node for everything a page had, and
 * does not let go of them when the same view loads another page; only
 * destroying the view does. So each article gets a view of its own and the one
 * before is destroyed.
 *
 * The JVM has no Chromium, so these show only what the fix relies on: which
 * view shows what, and that the others are destroyed. The memory itself is
 * measured on a device.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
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

    private fun page(): String {
        val web = webViews().singleOrNull() ?: return ""
        var page = ""
        compose.runOnUiThread { page = (web.tag as? LoadedPage)?.html.orEmpty() }
        return page
    }

    private fun waitForPage(n: Int): WebView {
        compose.waitUntil(10_000) { "marker$n " in page() }
        val web = webView()
        compose.runOnUiThread {
            shadowOf(web).webViewClient.onPageFinished(web, "https://foundation.invalid/wiki/Article$n")
        }
        compose.waitForIdle()
        return web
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
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        val back = waitForPage(2)
        assertGone(linked, back)
        compose.runOnUiThread { assertTrue(!shadowOf(back).wasDestroyCalled()) }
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
        compose.waitUntil(10_000) { "marker2 " in page() }
        val second = webView()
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
}
