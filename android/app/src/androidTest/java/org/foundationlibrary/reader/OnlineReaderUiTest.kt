package org.foundationlibrary.reader

import android.net.Uri
import android.view.View
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOB-002: reading Wikipedia online. Work offline always keeps search on the
 * pack. The live part (opt-in: `-e onlineLive true`) searches and reads real
 * Wikipedia and checks that a live page may load Wikimedia images and
 * nothing else, and nothing at all once Work offline is on.
 */
@RunWith(AndroidJUnit4::class)
class OnlineReaderUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var offline by mutableStateOf(false)
    private val messages = mutableListOf<String>()

    private fun show() {
        compose.setContent {
            ArticleReader(
                dark = false,
                hidden = false,
                workingOffline = offline,
                hideFromAccessibility = false,
                onMessage = { message, _ -> messages += message },
            )
        }
    }

    @Test
    fun workOfflineKeepsSearchOnThePack() {
        show()
        compose.chooseSearchSource("Wikipedia")
        compose.onNodeWithText("Search Wikipedia").assertExists()
        offline = true
        compose.onNodeWithContentDescription("choose where to search", substring = true).performClick()
        compose.waitUntil(5_000) {
            compose.onAllNodesWithText("Wikipedia (Work offline is on)").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText("Wikipedia (Work offline is on)").assertIsNotEnabled()
        compose.onNodeWithText("Offline packs").performClick()
        // "Opening your offline library…" until the library is open.
        compose.waitUntil(10_000) {
            compose.onAllNodesWithText("Search offline articles").fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue(compose.onAllNodesWithText("Search Wikipedia").fetchSemanticsNodes().isEmpty())
    }

    private fun webView(): WebView {
        var found: WebView? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) found = view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found ?: error("no article WebView")
    }

    private fun waitForTitle(title: String) {
        compose.waitUntil(timeoutMillis = 60_000) {
            var current: String? = null
            compose.runOnUiThread { current = webView().title }
            current == title
        }
    }

    private fun request(url: String, mainFrame: Boolean) = object : WebResourceRequest {
        override fun getUrl(): Uri = Uri.parse(url)
        override fun isForMainFrame() = mainFrame
        override fun isRedirect() = false
        override fun hasGesture() = mainFrame
        override fun getMethod() = "GET"
        override fun getRequestHeaders(): Map<String, String> = emptyMap()
    }

    /** What the reader answers for a subresource: null means "fetch it". */
    private fun intercept(url: String): Int? {
        val view = webView()
        var client: android.webkit.WebViewClient? = null
        compose.runOnUiThread { client = view.webViewClient }
        // Called off the UI thread, as the WebView calls it.
        return client!!.shouldInterceptRequest(view, request(url, mainFrame = false))?.statusCode
    }

    private fun tap(url: String) {
        compose.runOnUiThread {
            val view = webView()
            assertTrue(view.webViewClient.shouldOverrideUrlLoading(view, request(url, mainFrame = true)))
        }
    }

    @Test
    fun searchAndReadLiveWikipedia() {
        val live = InstrumentationRegistry.getArguments().getString("onlineLive") == "true"
        assumeTrue("opt-in: -e onlineLive true", live)
        show()
        compose.chooseSearchSource("Wikipedia")
        compose.onNode(hasSetTextAction()).performTextInput("Moon")
        compose.onNodeWithContentDescription("Search").performClick()
        val result = hasText("Moon") and !hasSetTextAction()
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodes(result).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onAllNodes(result)[0].performClick()
        waitForTitle("Moon")
        var settings = false
        compose.runOnUiThread { settings = webView().settings.blockNetworkLoads }
        assertEquals("a live page may load its images", false, settings)

        // Only Wikimedia's image hosts are fetched; anything else is refused.
        val image = "https://upload.wikimedia.org/wikipedia/commons/thumb/e/e1/FullMoon2010.jpg/250px-FullMoon2010.jpg"
        assertNull(intercept(image))
        assertEquals(403, intercept("https://evil.example/x.png"))
        assertEquals(403, intercept("https://en.wikipedia.org/w/api.php?action=query"))
        assertEquals(403, intercept("https://maps.wikimedia.org/img/osm-intl,8,35,139,300x200.png"))

        // An article link opens the live article it names.
        tap("https://foundation.invalid/wiki/Earth")
        waitForTitle("Earth")

        // Work offline: no image is fetched any more, and returning to a
        // live page says what is needed instead of requesting it.
        offline = true
        compose.waitForIdle()
        assertEquals(403, intercept(image))
        compose.runOnUiThread { settings = webView().settings.blockNetworkLoads }
        assertEquals(true, settings)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitUntil(timeoutMillis = 10_000) { ONLINE_NEEDS_NETWORK in messages }
        assertNotNull(messages.find { it == ONLINE_NEEDS_NETWORK })
    }
}
