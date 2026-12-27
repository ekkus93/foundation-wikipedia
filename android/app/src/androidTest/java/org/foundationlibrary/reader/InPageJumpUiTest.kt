package org.foundationlibrary.reader

import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlin.math.abs
import kotlinx.coroutines.Dispatchers
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.NoHandle
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfflineLibrary
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.ReaderPage
import uniffi.wiki_ffi.SearchIndexState

private const val ORIGIN = "https://foundation.invalid/wiki/"

/**
 * Long articles with two links each, fixed to half of the foot of the view so
 * that they can be tapped wherever the page is: within the page, or with
 * [toArticle2] to a section article 2 has and one it has not.
 */
private class AnchoredArticles(private val toArticle2: Boolean = false) : OfflineLibrary(NoHandle) {
    // No place stored by an earlier run is this revision's.
    private val revision = System.currentTimeMillis().toULong()

    override fun listPacks() = listOf(
        LibraryPack(
            digest = "digest", packId = "enwiki-anchors-01", kind = PackKind.ARTICLES, project = "enwiki",
            snapshot = "20261101", lineage = "enwiki/anchors/01", version = 1u,
            trust = PackTrust.CUSTOM_INTEGRITY_VERIFIED, trustLabel = "", articles = 1u, images = 0u,
            bytes = 1u, missingVolumes = emptyList(), volumes = emptyList(), textInstalled = true,
            imagesComplete = true, repairActions = emptyList(), available = true,
            condition = PackCondition.MISSING,
        ),
    )
    override fun hasLegacyPacks() = false
    override fun searchState() = SearchIndexState.READY
    override fun officialCatalog(): OfficialCatalogInfo? = null
    override fun officialVolumePackId(lineage: String): String? = null

    override fun openReaderTitle(project: String, title: String, dark: Boolean): ReaderPage =
        openReaderPage(project, title.removePrefix("Anchors").toULong(), dark)

    override fun openReaderPage(project: String, pageId: ULong, dark: Boolean): ReaderPage {
        val target = if (toArticle2) "${ORIGIN}Anchors2" else ""
        fun link(anchor: String, side: String) =
            "<a href=\"$target#$anchor\" style=\"position:fixed;$side:0;bottom:0;width:50%;height:30%;" +
                "background:#888\">$anchor</a>"
        val text = StringBuilder()
        for (n in 1..300) {
            val id = when (n) {
                120 -> " id=\"first\""
                220 -> " id=\"second\""
                else -> ""
            }
            text.append("<p$id>Paragraph $n of the article.</p>")
        }
        val document = "<html><head><title>Anchors$pageId</title></head><body><main>$text</main>" +
            link(if (toArticle2) "nothing" else "first", "left") + link("second", "right") + "</body></html>"
        return ReaderPage(
            "enwiki", pageId, revision, "Anchors$pageId", "Anchors$pageId", document,
            "${ORIGIN}Anchors$pageId", emptyList(), emptyList(),
        )
    }
}

/**
 * REM-022, found on the A54: a link within the page made WebView report the
 * page finished again, and the reader put the place from before the link back.
 * A link to a section of another article jumps the same way. Only a real
 * WebView does either, so they are checked here with real taps.
 */
@RunWith(AndroidJUnit4::class)
class InPageJumpUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private var open by mutableStateOf<ReaderEntry?>(null)
    private val controls = ReaderControls()

    @After
    fun restoreLibrary() = OfflineLibraryHolder.useForTest(null)

    /** The article's view, the newest first while one is replacing another. */
    private fun webView(): WebView? {
        var found: WebView? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView && found == null) found = view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found
    }

    private fun scrollY(): Int {
        val web = webView()!!
        var y = 0
        compose.runOnUiThread { y = web.scrollY }
        return y
    }

    private fun waitFor(what: String, condition: () -> Boolean) {
        try {
            compose.waitUntil(timeoutMillis = 30_000) { condition() }
        } catch (error: Throwable) {
            var state = "no view"
            webView()?.let { web ->
                compose.runOnUiThread { state = "url=${web.url} y=${web.scrollY} title=${web.title}" }
            }
            throw AssertionError("$what; $state", error)
        }
    }

    /** Long enough for anything that would move the page again to have done so. */
    private fun rest() {
        val end = SystemClock.uptimeMillis() + 3_000
        compose.waitUntil(timeoutMillis = 10_000) { SystemClock.uptimeMillis() >= end }
    }

    /** Wait until article [n] is the one seen. */
    private fun waitForArticle(n: Int) {
        waitFor("article $n was not shown") {
            val web = webView() ?: return@waitFor false
            var shown = false
            compose.runOnUiThread {
                shown = web.url?.startsWith("${ORIGIN}Anchors$n") == true && web.title == "Anchors$n" &&
                    (web.parent as ViewGroup).childCount == 1 && web.contentHeight > 2 * web.height /
                    web.resources.displayMetrics.density
            }
            shown
        }
        rest()
    }

    /** Tap the link fixed at the foot of the view, at [across] of its width. */
    private fun tap(across: Float) {
        val web = webView()!!
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val down = SystemClock.uptimeMillis()
        fun send(action: Int) = instrumentation.runOnMainSync {
            val event = MotionEvent.obtain(
                down, SystemClock.uptimeMillis(), action, web.width * across, web.height * 0.85f, 0,
            )
            web.dispatchTouchEvent(event)
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN)
        SystemClock.sleep(50)
        send(MotionEvent.ACTION_UP)
    }

    /** Tap a link within the page; return where it lands and stays. */
    private fun jump(across: Float, anchor: String): Int {
        val before = scrollY()
        tap(across)
        waitFor("the link to #$anchor did not move the page") {
            val web = webView()!!
            var url: String? = null
            compose.runOnUiThread { url = web.url }
            url?.endsWith("#$anchor") == true && abs(scrollY() - before) > 200
        }
        val landed = scrollY()
        rest()
        assertEquals("the page moved after the jump to #$anchor", landed, scrollY())
        return landed
    }

    private fun showArticle1(articles: AnchoredArticles) {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        OfflineLibraryHolder.useForTest(
            RustOfflineLibrary(articles, Dispatchers.IO, File(context.cacheDir, "anchors")),
        )
        compose.setContent {
            ArticleReader(
                dark = false,
                hidden = false,
                workingOffline = true,
                hideFromAccessibility = false,
                onMessage = { _, _ -> },
                openEntry = open,
                onOpenConsumed = { open = null },
                controls = controls,
            )
        }
        compose.runOnUiThread { open = ReaderEntry("enwiki", 1, "Anchors1") }
        waitForArticle(1)
    }

    /** How far down the page the view's top is, from 0 to 1. */
    private fun place(): Float {
        val web = webView()!!
        var place = 0f
        compose.runOnUiThread {
            place = web.scrollY / (web.contentHeight * web.resources.displayMetrics.density)
        }
        return place
    }

    private fun back() =
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }

    @Test
    fun aLinkWithinAScrolledArticleStaysWhereItJumps() {
        showArticle1(AnchoredArticles())
        // A place to be remembered, as after a swipe.
        val web = webView()!!
        compose.runOnUiThread { web.scrollTo(0, 600) }
        rest()

        val first = jump(0.25f, "first")
        val second = jump(0.75f, "second")
        assertTrue("#second ($second) is below #first ($first)", second > first)
        val again = jump(0.25f, "first")

        // The place after the jump is the one returned to.
        compose.runOnUiThread { open = ReaderEntry("enwiki", 2, "Anchors2") }
        waitForArticle(2)
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        waitForArticle(1)
        waitFor("Back did not return to $again") { abs(scrollY() - again) <= 5 }
    }

    @Test
    fun aLinkToASectionOfAnotherArticleOpensThereAndTheReadersPlaceThenWins() {
        showArticle1(AnchoredArticles(toArticle2 = true))
        compose.runOnUiThread { webView()!!.scrollTo(0, 600) }
        rest()

        tap(0.75f)
        waitForArticle(2)
        // Paragraph 220 of 300.
        assertTrue("not at #second: ${place()}", place() in 0.65f..0.8f)
        compose.runOnUiThread { webView()!!.scrollTo(0, 900) }
        rest()
        back()
        waitForArticle(1)
        waitFor("Back did not return to 600") { abs(scrollY() - 600) <= 5 }
        compose.runOnUiThread { controls.goForward() }
        waitForArticle(2)
        waitFor("Forward did not return to 900") { abs(scrollY() - 900) <= 5 }

        // A section the article does not have: its top, though it was left
        // further down.
        back()
        waitForArticle(1)
        tap(0.25f)
        waitForArticle(2)
        assertEquals(0, scrollY())
    }
}
