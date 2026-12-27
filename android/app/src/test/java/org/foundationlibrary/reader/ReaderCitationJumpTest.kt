package org.foundationlibrary.reader

import android.app.Application
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import java.io.File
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

private class CitedArticles : LargeArticles() {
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

    @Test
    fun aCitationJumpsToItsPassageAndIsThenShown() {
        val target = ArticleChatTarget("enwiki", 1, 1, "Article1")
        compose.setContent {
            ArticleReader(
                dark = false,
                hidden = false,
                workingOffline = false,
                hideFromAccessibility = false,
                onMessage = { _, _ -> },
                citation = CitationRequest(target, "block", 1),
            )
        }
        compose.waitUntil(10_000) {
            webViews().firstOrNull()?.let { (it.tag as? LoadedPage)?.html?.contains("marker1 ") } == true
        }
        val web = webViews().first()
        val document = "https://foundation.invalid/wiki/Article1"
        fun finish(address: String) {
            compose.runOnUiThread { shadowOf(web).webViewClient.onPageFinished(web, address) }
            compose.waitForIdle()
        }
        finish(document)
        compose.runOnUiThread {
            assertEquals("$document#foundation-cited", shadowOf(web).lastLoadedUrl)
        }
        finish("$document#foundation-cited")
        compose.runOnUiThread { Shadow.extract<DrawingShadowWebView>(web).draw() }
        compose.waitForIdle()
        compose.runOnUiThread { assertEquals(1, (web.parent as ViewGroup).childCount) }
    }
}
