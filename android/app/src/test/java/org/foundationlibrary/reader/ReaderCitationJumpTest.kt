package org.foundationlibrary.reader

import android.app.Application
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import java.io.File
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadow.api.Shadow
import uniffi.wiki_ffi.CitedReaderPage
import uniffi.wiki_ffi.ReaderPage

private class CitedArticles : LargeArticles() {
    /** Pages that differ between themes. */
    override fun openReaderPage(project: String, pageId: ULong, dark: Boolean): ReaderPage {
        val page = super.openReaderPage(project, pageId, dark)
        return page.copy(document = page.document.replace("<main>", "<main><p>dark=$dark</p>"))
    }

    override fun openReaderCitation(
        project: String,
        pageId: ULong,
        revisionId: ULong,
        blockId: String,
        dark: Boolean,
    ) = CitedReaderPage(openReaderPage(project, pageId, dark), "foundation-cited", true)
}

/**
 * A chat citation loads its article and then jumps to the passage, so WebView
 * reports the page finished twice; the second is the one that shows it.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(
    sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi",
    shadows = [DrawingShadowWebView::class],
)
class ReaderCitationJumpTest {
    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(CitedArticles(), Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<ComponentActivity>()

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

    private var citation by mutableStateOf<CitationRequest?>(null)
    private var open by mutableStateOf<ReaderEntry?>(null)
    private var dark by mutableStateOf(false)
    private val controls = ReaderControls()
    private val document = "https://foundation.invalid/wiki/Article1"

    private fun cite(nonce: Long) = compose.runOnUiThread {
        citation = CitationRequest(ArticleChatTarget("enwiki", 1, 1, "Article1"), "block", nonce)
    }

    private fun show() {
        compose.setContent {
            ArticleReader(
                dark = dark,
                hidden = false,
                workingOffline = false,
                hideFromAccessibility = false,
                onMessage = { _, _ -> },
                citation = citation,
                onCitationConsumed = { citation = null },
                openEntry = open,
                onOpenConsumed = { open = null },
                controls = controls,
            )
        }
    }

    private fun html(web: WebView): String {
        var page = ""
        compose.runOnUiThread { page = (web.tag as? LoadedPage)?.html.orEmpty() }
        return page
    }

    private fun viewOf(n: Int): WebView {
        compose.waitUntil(10_000) { webViews().firstOrNull()?.let { "marker$n " in html(it) } == true }
        return webViews().first().also { web ->
            compose.runOnUiThread { Shadow.extract<DrawingShadowWebView>(web).pageHeight = 3_000 }
        }
    }

    private fun finish(web: WebView, address: String) {
        compose.runOnUiThread { shadowOf(web).webViewClient.onPageFinished(web, address) }
        compose.waitForIdle()
    }

    private fun settle(web: WebView) = repeat(2) {
        compose.runOnUiThread {
            Shadow.extract<DrawingShadowWebView>(web).draw()
            shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(4_000))
        }
        compose.waitForIdle()
    }

    private fun scroll(web: WebView, y: Int) {
        compose.runOnUiThread { web.scrollTo(0, y) }
        compose.waitForIdle()
    }

    private fun loadedUrl(web: WebView): String? {
        var url: String? = null
        compose.runOnUiThread { url = shadowOf(web).lastLoadedUrl }
        return url
    }

    /** The cited passage of article 1, jumped to at [y]. */
    private fun cited(y: Int): WebView {
        cite(1)
        val web = viewOf(1)
        finish(web, document)
        finish(web, "$document#foundation-cited")
        scroll(web, y)
        settle(web)
        return web
    }

    @Test
    fun aCitationJumpsToItsPassageAndIsThenShown() {
        show()
        cite(1)
        val web = viewOf(1)
        finish(web, document)
        assertEquals("$document#foundation-cited", loadedUrl(web))
        finish(web, "$document#foundation-cited")
        compose.runOnUiThread { Shadow.extract<DrawingShadowWebView>(web).draw() }
        compose.waitForIdle()
        compose.runOnUiThread { assertEquals(1, (web.parent as ViewGroup).childCount) }
    }

    @Test
    fun backToACitedArticleReturnsToWhereTheReaderScrolled() {
        show()
        compose.runOnUiThread { open = ReaderEntry("enwiki", 2, "Article2") }
        finish(viewOf(2), "https://foundation.invalid/wiki/Article2")
        val web = cited(1_500)
        scroll(web, 2_100)
        compose.runOnUiThread { controls.goBack() }
        compose.waitForIdle()
        finish(viewOf(2), "https://foundation.invalid/wiki/Article2")
        compose.runOnUiThread { controls.goForward() }
        compose.waitForIdle()
        val again = viewOf(1)
        finish(again, document)
        settle(again)
        assertEquals(document, loadedUrl(again))
        compose.runOnUiThread { assertEquals(2_100, again.scrollY) }
    }

    @Test
    fun aThemeChangeKeepsTheReadersPlaceAndACitationTappedAgainJumpsAgain() {
        show()
        val web = cited(1_500)
        scroll(web, 2_100)
        val light = html(web)
        compose.runOnUiThread { dark = true }
        compose.waitUntil(10_000) { html(web) != light }
        scroll(web, 0)
        finish(web, document)
        settle(web)
        assertEquals(document, loadedUrl(web))
        compose.runOnUiThread { assertEquals(2_100, web.scrollY) }

        val before = html(web)
        cite(2)
        // Read on an I/O thread, which waitForIdle does not wait for; and
        // waitUntil by itself does not run what the main thread has queued.
        compose.waitUntil(10_000) {
            compose.waitForIdle()
            var nonce: Long? = null
            compose.runOnUiThread { nonce = (web.tag as? LoadedPage)?.nonce }
            nonce == 2L
        }
        assertEquals(before, html(web))
        finish(web, document)
        assertEquals("$document#foundation-cited", loadedUrl(web))
    }
}
