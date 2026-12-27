package org.foundationlibrary.reader

import android.app.Application
import android.view.View
import android.view.ViewGroup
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
import java.lang.ref.WeakReference
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.NoHandle
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfflineLibrary
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.ReaderPage
import uniffi.wiki_ffi.SearchHit
import uniffi.wiki_ffi.SearchIndexState
import uniffi.wiki_ffi.UnavailableImage

private const val ARTICLES = 60
private const val ARTICLE_CHARS = 500_000

/** A library of large articles, each made anew when opened, as from Rust. */
internal open class LargeArticles : OfflineLibrary(NoHandle) {
    val documents = mutableListOf<WeakReference<String>>()

    override fun listPacks() = listOf(
        LibraryPack(
            digest = "digest", packId = "enwiki-large-01", kind = PackKind.ARTICLES, project = "enwiki",
            snapshot = "20261101", lineage = "enwiki/large/01", version = 1u,
            trust = PackTrust.CUSTOM_INTEGRITY_VERIFIED, trustLabel = "", articles = 1u, images = 0u,
            bytes = 1u, missingVolumes = emptyList(), volumes = emptyList(), textInstalled = true,
            imagesComplete = true, repairActions = emptyList(), available = true,
            // So that no trust badge is drawn: its words come from Rust.
            condition = PackCondition.MISSING,
        ),
    )
    override fun hasLegacyPacks() = false
    override fun searchState() = SearchIndexState.READY
    override fun officialCatalog(): OfficialCatalogInfo? = null
    override fun officialVolumePackId(lineage: String): String? = null

    override fun search(query: String, limit: UInt): List<SearchHit> {
        val n = query.removePrefix("q").toULong()
        return listOf(SearchHit("enwiki", n, n, "Article$n", "digest"))
    }

    override fun openReaderTitle(project: String, title: String, dark: Boolean): ReaderPage =
        openReaderPage(project, title.removePrefix("Article").toULong(), dark)

    override fun openReaderPage(project: String, pageId: ULong, dark: Boolean): ReaderPage {
        // Not Latin-1, so two bytes a character, as most articles are.
        val document = "<html><head></head><body><main><p>marker$pageId \u2013 " +
            "x".repeat(ARTICLE_CHARS) + "</p></main></body></html>"
        synchronized(documents) { documents += WeakReference(document) }
        return ReaderPage(
            "enwiki", pageId, pageId, "Article$pageId", "Article$pageId", document,
            "https://foundation.invalid/wiki/Article$pageId",
            // So that the images notice is added to the page.
            listOf(UnavailableImage("A.png", "aa", null)), emptyList(),
        )
    }
}

/**
 * REM-022: opening article after article in one process (search, first result,
 * search again) keeps only the page shown, not the ones before it, and Back
 * reads an earlier one again. This is what the app's own code holds: the JVM
 * has no real WebView and no accessibility service.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ReaderMemoryTest {
    private val articles = LargeArticles()

    /** Each document as given to the WebView, with the app's additions. */
    private val shown = mutableListOf<WeakReference<String>>()

    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(articles, Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private fun webView(): WebView {
        var found: WebView? = null
        compose.runOnUiThread {
            fun search(view: View) {
                // The newest view is the first child: the one before it
                // is over it until it has drawn.
                if (view is WebView && found == null) found = view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found!!
    }

    private fun waitForPage(n: Int) {
        // Looked up each time: another article is shown in another view.
        compose.waitUntil(10_000) { (webView().tag as? LoadedPage)?.html?.contains("marker$n ") == true }
        val web = webView()
        compose.runOnUiThread {
            shadowOf(web).webViewClient.onPageFinished(web, "https://foundation.invalid/wiki/Article$n")
        }
        compose.waitForIdle()
    }

    private fun open(n: Int) {
        compose.onNode(hasSetTextAction()).performTextClearance()
        compose.onNode(hasSetTextAction()).performTextInput("q$n")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Article$n").fetchSemanticsNodes().isNotEmpty() }
        compose.onAllNodesWithText("Article$n").onFirst().performClick()
        waitForPage(n)
        shown += WeakReference((webView().tag as LoadedPage).html)
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun held(references: List<WeakReference<String>>): Int {
        var held = references.size
        repeat(20) {
            System.gc()
            held = synchronized(references) { references.count { it.get() != null } }
            if (held <= 1) return held
            Thread.sleep(50)
        }
        return held
    }

    @Test
    fun openedPagesAreReleased() {
        for (n in 1..ARTICLES) open(n)
        // The page shown, and at most one on its way out.
        val documents = held(articles.documents)
        assertTrue("$documents article documents held after $ARTICLES opens", documents <= 2)
        val pages = held(shown)
        assertTrue("$pages shown pages held after $ARTICLES opens", pages <= 2)

        // Back to the results, then to the article before: read again.
        back()
        back()
        waitForPage(ARTICLES - 1)
        assertTrue(held(articles.documents) <= 2)
    }
}
