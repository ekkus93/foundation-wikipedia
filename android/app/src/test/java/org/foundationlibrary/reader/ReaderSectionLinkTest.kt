package org.foundationlibrary.reader

import android.app.Application
import android.net.Uri
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import java.io.File
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadow.api.Shadow
import uniffi.wiki_ffi.ReaderPage

private const val WIKI = "https://foundation.invalid/wiki/"

/** Pages that differ between themes, and one redirect title of article 1. */
private class SectionArticles : LargeArticles() {
    override fun openReaderPage(project: String, pageId: ULong, dark: Boolean): ReaderPage {
        val page = super.openReaderPage(project, pageId, dark)
        return page.copy(document = page.document.replace("<main>", "<main><p>dark=$dark</p>"))
    }

    override fun openReaderTitle(project: String, title: String, dark: Boolean): ReaderPage =
        if (title == "Nickname") openReaderPage(project, 1u, dark) else super.openReaderTitle(project, title, dark)
}

/**
 * REM-022: a link to a section of another article opens that article at the
 * section, once; afterwards the reader's own place wins.
 *
 * The JVM has no Chromium, so the tests stand in for it: WebView reports the
 * plain page finished, then the jump to the fragment, and scrolls.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(
    sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi",
    shadows = [DrawingShadowWebView::class],
)
class ReaderSectionLinkTest {
    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(SectionArticles(), Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var open by mutableStateOf<ReaderEntry?>(null)
    private var dark by mutableStateOf(false)
    private val controls = ReaderControls()

    /** The newest view first. */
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

    private fun html(web: WebView): String {
        var page = ""
        compose.runOnUiThread { page = (web.tag as? LoadedPage)?.html.orEmpty() }
        return page
    }

    private fun viewOf(n: Int): WebView {
        compose.waitUntil(10_000) { webViews().firstOrNull()?.let { "marker$n " in html(it) } == true }
        return webViews().first().also { web ->
            compose.runOnUiThread { shadow(web).pageHeight = 3_000 }
        }
    }

    private fun shadow(web: WebView): DrawingShadowWebView = Shadow.extract(web)

    private fun loadedUrl(web: WebView): String? {
        var url: String? = null
        compose.runOnUiThread { url = shadowOf(web).lastLoadedUrl }
        return url
    }

    private fun finish(web: WebView, address: String) {
        compose.runOnUiThread { shadowOf(web).webViewClient.onPageFinished(web, address) }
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

    private fun settle(web: WebView) = repeat(2) {
        draw(web)
        idle(4_000)
    }

    private fun scroll(web: WebView, y: Int) {
        compose.runOnUiThread { web.scrollTo(0, y) }
        compose.waitForIdle()
    }

    private fun assertAt(web: WebView, y: Int) = compose.runOnUiThread { assertEquals(y, web.scrollY) }

    private fun views(web: WebView): Int {
        var count = 0
        compose.runOnUiThread { count = (web.parent as ViewGroup).childCount }
        return count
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

    private fun show() {
        compose.setContent {
            ArticleReader(
                dark = dark,
                hidden = false,
                workingOffline = true,
                hideFromAccessibility = false,
                onMessage = { _, _ -> },
                openEntry = open,
                onOpenConsumed = { open = null },
                controls = controls,
            )
        }
    }

    /** Article [n] loaded plain and seen. */
    private fun shown(n: Int): WebView {
        val web = viewOf(n)
        finish(web, "${WIKI}Article$n")
        settle(web)
        return web
    }

    private fun first(): WebView {
        show()
        compose.runOnUiThread { open = ReaderEntry("enwiki", 1, "Article1") }
        return shown(1)
    }

    /** As WebView does: the page finished, then the jump to [fragment], at [y]. */
    private fun arrive(web: WebView, n: Int, fragment: String, y: Int) {
        finish(web, "${WIKI}Article$n")
        assertEquals("${WIKI}Article$n#$fragment", loadedUrl(web))
        finish(web, "${WIKI}Article$n#$fragment")
        scroll(web, y)
        settle(web)
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun forward() {
        compose.runOnUiThread { controls.goForward() }
        compose.waitForIdle()
    }

    private fun searchFields() = compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().size

    @Test
    fun aSectionLinkShowsTheArticleOnlyOnceItIsAtTheSection() {
        val first = first()
        tap(first, "${WIKI}Article2#History")
        val second = viewOf(2)
        finish(second, "${WIKI}Article2")
        // A load reported finished twice must not show the top first.
        finish(second, "${WIKI}Article2")
        draw(second)
        assertEquals("shown before the jump", 2, views(second))
        assertEquals("${WIKI}Article2#History", loadedUrl(second))
        finish(second, "${WIKI}Article2#History")
        scroll(second, 1_500)
        // The old article is still seen: the jump may not move it.
        assertEquals(1, searchFields())
        draw(second)
        assertEquals(1, views(second))
        assertAt(second, 1_500)
    }

    @Test
    fun backAndForwardReturnToTheReadersOwnPlaces() {
        val first = first()
        scroll(first, 1_200)
        tap(first, "${WIKI}Article2#History")
        val second = viewOf(2)
        arrive(second, 2, "History", 1_500)
        scroll(second, 2_100)
        back()
        val again = shown(1)
        assertAt(again, 1_200)
        forward()
        val secondAgain = shown(2)
        assertEquals("${WIKI}Article2", loadedUrl(secondAgain))
        assertAt(secondAgain, 2_100)
    }

    @Test
    fun theSectionIsThePlaceKeptWhenTheReaderDoesNotScroll() {
        val first = first()
        tap(first, "${WIKI}Article2#History")
        val second = viewOf(2)
        finish(second, "${WIKI}Article2")
        finish(second, "${WIKI}Article2#History")
        // Scrolled by the jump with nothing to say so.
        compose.runOnUiThread {
            second.setOnScrollChangeListener(null)
            second.scrollY = 1_500
        }
        settle(second)
        back()
        shown(1)
        forward()
        assertAt(shown(2), 1_500)
    }

    @Test
    fun aThemeChangeAfterTheJumpKeepsTheReadersPlace() {
        val first = first()
        tap(first, "${WIKI}Article2#History")
        val second = viewOf(2)
        arrive(second, 2, "History", 1_500)
        scroll(second, 2_100)
        compose.runOnUiThread { dark = true }
        compose.waitUntil(10_000) { "dark=true" in html(second) }
        assertSame(second, webViews().single())
        assertEquals("${WIKI}Article2", loadedUrl(second))
        scroll(second, 0)
        finish(second, "${WIKI}Article2")
        settle(second)
        assertEquals("${WIKI}Article2", loadedUrl(second))
        assertAt(second, 2_100)
    }

    @Test
    fun aSectionThatIsNotThereOpensTheTopWithoutWaiting() {
        val first = first()
        // Article 2 read before, and left far down.
        tap(first, "${WIKI}Article2")
        val second = shown(2)
        scroll(second, 1_800)
        back()
        val again = shown(1)
        tap(again, "${WIKI}Article2#Gone")
        val third = viewOf(2)
        finish(third, "${WIKI}Article2")
        finish(third, "${WIKI}Article2#Gone")
        draw(third)
        // At once, not by the host giving up.
        assertEquals(1, views(third))
        idle(4_000)
        assertAt(third, 0)
    }

    @Test
    fun aLinkThroughARedirectToTheSameArticleJumpsWithinIt() {
        val first = first()
        tap(first, "${WIKI}Nickname#History")
        compose.waitUntil(10_000) { loadedUrl(first) == "${WIKI}Article1#History" }
        assertSame(first, webViews().single())
    }

    @Test
    fun aPageTheReaderMovedBeforeItFinishedIsNotTakenToTheSection() {
        val first = first()
        tap(first, "${WIKI}Article2#History")
        val second = viewOf(2)
        // Seen before it finished loading, and moved.
        idle(2_500)
        compose.runOnUiThread {
            val event = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 10f, 10f, 0)
            second.dispatchTouchEvent(event)
            event.recycle()
        }
        scroll(second, 600)
        finish(second, "${WIKI}Article2")
        settle(second)
        assertEquals("${WIKI}Article2", loadedUrl(second))
        assertAt(second, 600)
    }

    @Test
    fun theSectionIsEncodedForTheAddress() {
        val first = first()
        tap(first, "${WIKI}Article2#6.5%_salt_%E2%80%93_{broth}")
        val second = viewOf(2)
        assertNotSame(first, second)
        finish(second, "${WIKI}Article2")
        assertEquals("${WIKI}Article2#6.5%25_salt_%E2%80%93_%7Bbroth%7D", loadedUrl(second))
    }
}
