package org.foundationlibrary.reader.a11y

import android.app.Application
import android.net.Uri
import android.view.View
import android.view.ViewGroup
import android.webkit.WebResourceRequest
import android.webkit.WebView
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextInput
import java.io.File
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.MANAGE_IMAGES_URL
import org.foundationlibrary.reader.LoadedPage
import org.foundationlibrary.reader.MainActivity
import org.foundationlibrary.reader.OfflineLibraryHolder
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.ExternalResource
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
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
import uniffi.wiki_ffi.RepairAction
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.SearchHit
import uniffi.wiki_ffi.SearchIndexState
import uniffi.wiki_ffi.UnavailableImage
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

private const val VOLUMES = 2

private val missing = (1..VOLUMES).map { VolumeDependency("enwiki/images/moon/0$it", VolumeStatus.NOT_INSTALLED) }

private fun articlePack(n: Int, volumes: List<VolumeDependency>) = LibraryPack(
    digest = "digest-$n", packId = "enwiki-moon-0$n", kind = PackKind.ARTICLES, project = "enwiki",
    snapshot = "20261101", lineage = "enwiki/moon/0$n", version = 1u,
    trust = PackTrust.CUSTOM_INTEGRITY_VERIFIED, trustLabel = "", articles = 1u, images = 0u,
    bytes = 1u, missingVolumes = volumes.map { it.lineage }, volumes = volumes,
    textInstalled = true, imagesComplete = volumes.isEmpty(),
    repairActions = volumes.map { RepairAction(RepairKind.IMPORT_VOLUME_FILE, it.lineage) },
    // MISSING only so that no trust badge is drawn: its words come from Rust,
    // which these tests do not load.
    available = true, condition = PackCondition.MISSING,
)

/** A library with one article, "Moon", in the second of two packs. */
internal class MoonLibrary : OfflineLibrary(NoHandle) {
    override fun listPacks() = listOf(articlePack(1, emptyList()), articlePack(2, missing))
    override fun hasLegacyPacks() = false
    override fun searchState() = SearchIndexState.READY
    override fun officialCatalog(): OfficialCatalogInfo? = null
    override fun officialVolumePackId(lineage: String): String? = null
    override fun search(query: String, limit: UInt) =
        listOf(SearchHit("enwiki", 1u, 7001u, "Moon", "digest-2"))
    override fun openReaderPage(project: String, pageId: ULong, dark: Boolean) = ReaderPage(
        "enwiki", 1u, 7001u, "Moon", "Moon",
        "<html><head></head><body><h1>Moon</h1><main><p>moon body</p></main></body></html>",
        "https://foundation.invalid/wiki/Moon",
        missing.map { UnavailableImage("A.png", "aa", it) }, emptyList(),
    )
}

/**
 * The open article outlives the activity being recreated (a font size
 * change), with Settings in front or not; and the images notice leads to the
 * article's own pack and back.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class ReaderRecreationTest {
    @get:Rule(order = 0)
    val library = object : ExternalResource() {
        override fun before() = OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(MoonLibrary(), Dispatchers.IO, File("unused")),
        )

        override fun after() = OfflineLibraryHolder.useForTest(null)
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    @After
    fun normalText() = RuntimeEnvironment.setFontScale(1f)

    private fun webView(): WebView? {
        var found: WebView? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) found = view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found
    }

    private fun page(): String {
        val web = webView() ?: return ""
        var tag = ""
        compose.runOnUiThread { tag = (web.tag as? LoadedPage)?.html.orEmpty() }
        return tag
    }

    private fun shown(text: String) =
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    private fun described(text: String) =
        compose.onAllNodesWithContentDescription(text).fetchSemanticsNodes().isNotEmpty()

    private fun openMoon() {
        compose.onNode(hasSetTextAction()).performTextInput("moon")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(10_000) { shown("Moon") }
        compose.onAllNodesWithText("Moon").onFirst().performClick()
        compose.waitUntil(10_000) { "moon body" in page() }
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    private fun largerText() {
        RuntimeEnvironment.setFontScale(1.3f)
        compose.activityRule.scenario.recreate()
        compose.waitForIdle()
        assertTrue(compose.activity.resources.configuration.fontScale == 1.3f)
    }

    private fun tapManageImages() {
        val web = webView()!!
        compose.runOnUiThread {
            val request = object : WebResourceRequest {
                override fun getUrl() = Uri.parse(MANAGE_IMAGES_URL)
                override fun isForMainFrame() = true
                override fun isRedirect() = false
                override fun hasGesture() = true
                override fun getMethod() = "GET"
                override fun getRequestHeaders() = emptyMap<String, String>()
            }
            shadowOf(web).webViewClient.shouldOverrideUrlLoading(web, request)
        }
    }

    @Test
    fun aFontSizeChangeKeepsTheOpenArticle() {
        openMoon()
        largerText()
        compose.waitUntil(10_000) { "moon body" in page() }
    }

    @Test
    fun manageImageVolumesShowsTheArticlesPackAndBackReturnsToTheArticle() {
        openMoon()
        tapManageImages()
        compose.waitUntil(10_000) { described("Hide volumes of enwiki-moon-02") }
        assertTrue(shown("← Reader"))
        back()
        assertTrue(!shown("← Reader"))
        assertTrue("moon body" in page())
    }

    @Test
    fun aFontSizeChangeUnderThePackManagerKeepsTheArticleAndTheWayBack() {
        openMoon()
        tapManageImages()
        compose.waitUntil(10_000) { described("Hide volumes of enwiki-moon-02") }
        largerText()
        compose.waitUntil(10_000) { shown("← Reader") }
        back()
        compose.waitUntil(10_000) { "moon body" in page() }
    }

    /** A Settings page leaves the reader as it is, and so does recreating there. */
    @Test
    fun aSettingsPageKeepsTheReaderThroughAFontSizeChange() {
        openMoon()
        val before = webView()
        openSettingsPage("Appearance & Reading")
        assertTrue("the reader was rebuilt", webView() === before)
        largerText()
        compose.waitUntil(10_000) { shown("← Settings") }
        back()
        back()
        compose.waitUntil(10_000) { "moon body" in page() }
    }

    private fun openSettingsPage(title: String) {
        compose.onNodeWithContentDescription("Open reader actions").performClick()
        compose.onNodeWithText("Settings").performClick()
        compose.onNodeWithText(title).performScrollTo().performClick()
        compose.waitForIdle()
    }
}
