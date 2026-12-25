package org.foundationlibrary.reader

import android.content.pm.ActivityInfo
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LocalAiProtocol

/**
 * MOB-004: after the activity is recreated (as after a configuration change
 * or process death, which restore the same saved state), the reader shows
 * the same article at the same scroll position.
 */
@RunWith(AndroidJUnit4::class)
class ReaderRestoreUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Before
    fun installFixturePack(): Unit = runBlocking {
        val pack = File(context.cacheDir, "restore-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample.wpack").use { input ->
                pack.outputStream().use { input.copyTo(it) }
            }
        val library = OfflineLibraryHolder.get(context)
        try {
            library.installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // A previous test in this process installed it.
        }
        pack.delete()
        // Start from no stored place: with history off and Moon not
        // bookmarked, no position is kept or restored unless a test sets one.
        val state = ReaderStateHolder.get(context)
        historyWasOn = state.savedContent().historyEnabled
        state.setHistoryEnabled(false)
        if (state.isBookmarked("enwiki", 1)) state.removeBookmark("enwiki", 1)
        state.clearHistory()
    }

    private var historyWasOn = false

    @After
    fun restoreHistoryChoice(): Unit = runBlocking {
        ReaderStateHolder.get(context).setHistoryEnabled(historyWasOn)
    }

    private fun <T> onWebView(block: (WebView) -> T): T? {
        var result: T? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) result = block(view)
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return result
    }

    private fun scrollable(web: WebView) =
        (web.contentHeight * web.resources.displayMetrics.density).toInt() - web.height

    private fun contentPx(web: WebView) =
        (web.contentHeight * web.resources.displayMetrics.density).toInt()

    /** How far down the page the top of the view is: what the reader keeps. */
    private fun place(): Float? = onWebView { it.scrollY.toFloat() / contentPx(it) }

    private fun openMoon() {
        compose.onNode(hasSetTextAction()).performTextInput("moon")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Moon").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onAllNodesWithText("Moon").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            onWebView { it.title == "Moon" && scrollable(it) > 2 * it.height } == true
        }
    }

    @Test
    fun aBookmarkedPageReturnsToItsStoredPlaceOnAFreshStartAndScrollingStoresIt(): Unit = runBlocking {
        // Moon (revision 7001) is bookmarked and was left half way, as if in
        // an earlier run of the app: this activity has no saved scroll state.
        val state = ReaderStateHolder.get(context)
        if (!state.isBookmarked("enwiki", 1)) state.toggleBookmark("enwiki", 1, 7001)
        assertTrue(state.savePosition("enwiki", 1, 7001, 500_000))
        try {
            openMoon()
            // Wait for the restored place itself, not just any scroll: the
            // page may still be laying out when the first scroll happens.
            val restoredNearHalf = {
                onWebView { scrollable(it) > 0 && kotlin.math.abs(it.scrollY.toFloat() / contentPx(it) - 0.5f) < 0.05f } == true
            }
            try {
                compose.waitUntil(timeoutMillis = 15_000) { restoredNearHalf() }
            } catch (error: androidx.compose.ui.test.ComposeTimeoutException) {
                val restored = place()
                throw AssertionError("not restored to half way: $restored", error)
            }
            // The place is reached before the restore ends: it keeps putting
            // the page back until its height has settled, and a scroll that
            // is not a touch is the layout's until then.
            compose.waitUntil(timeoutMillis = 10_000) {
                onWebView { (it as? SelectionWebView)?.place?.restoring == false } == true
            }
            // Scrolling elsewhere is stored once it stops.
            onWebView { it.scrollTo(0, contentPx(it) / 4) }
            compose.waitUntil(timeoutMillis = 10_000) {
                runBlocking { state.position("enwiki", 1, 7001) }?.let { it in 200_000..300_000 } == true
            }
        } finally {
            if (state.isBookmarked("enwiki", 1)) state.toggleBookmark("enwiki", 1, 7001)
        }
    }

    @Test
    fun recreationReturnsToTheSameArticleAtTheSameScrollPosition() {
        openMoon()
        // Scroll half way down, as a reader would.
        onWebView { it.scrollTo(0, scrollable(it) / 2) }
        compose.waitForIdle()
        val before = onWebView { it.scrollY.toFloat() / scrollable(it) }!!
        assertTrue("$before", before in 0.45f..0.55f)

        compose.activityRule.scenario.recreate()
        compose.waitUntil(timeoutMillis = 30_000) {
            onWebView { it.title == "Moon" && it.scrollY > 0 } == true
        }
        val after = onWebView { it.scrollY.toFloat() / scrollable(it) }!!
        assertTrue("before $before, after $after", kotlin.math.abs(after - before) < 0.05f)
    }

    /**
     * Leaving Settings returns to the same article at the same place: the
     * reader's WebView stays loaded underneath, never reloaded.
     */
    @Test
    fun leavingSettingsReturnsToTheSameArticleAtTheSameScrollPosition() {
        openMoon()
        onWebView { it.scrollTo(0, scrollable(it) / 2) }
        compose.waitForIdle()
        val before = onWebView { it.scrollY.toFloat() / scrollable(it) }!!
        assertTrue("$before", before in 0.45f..0.55f)
        val view = onWebView { it }

        compose.openReaderActions()
        compose.onAllNodesWithText("Settings").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText("Appearance & Reading").fetchSemanticsNodes().isNotEmpty()
        }
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText("Appearance & Reading").fetchSemanticsNodes().isEmpty()
        }
        compose.waitForIdle()
        val after = onWebView { it.scrollY.toFloat() / scrollable(it) }!!
        assertTrue(onWebView { it === view } == true)
        assertTrue(onWebView { it.title == "Moon" } == true)
        assertTrue("before $before, after $after", kotlin.math.abs(after - before) < 0.02f)
    }

    /**
     * REM-016.3: turning the phone keeps the same article in the same WebView,
     * the same passage at its top, and the chat open.
     */
    @Test
    fun rotationKeepsTheArticleAndTheOpenChat() {
        openMoon()
        onWebView { it.scrollTo(0, scrollable(it) / 2) }
        compose.openReaderActions()
        compose.onAllNodesWithText("Chat").onFirst().performClick()
        val chatOpen = {
            compose.onAllNodesWithText("Ask about “Moon”").fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitUntil(timeoutMillis = 10_000) { chatOpen() }
        val view = onWebView { it }
        val activity = compose.activity
        val before = place()!!
        try {
            for (orientation in listOf(
                ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE,
                ActivityInfo.SCREEN_ORIENTATION_PORTRAIT,
            )) {
                val landscape = orientation == ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
                compose.runOnUiThread { compose.activity.requestedOrientation = orientation }
                compose.waitUntil(timeoutMillis = 15_000) {
                    onWebView { (it.width > it.height) == landscape } == true
                }
                compose.waitForIdle()
                assertTrue("activity recreated", compose.activity === activity)
                assertTrue("article reloaded", onWebView { it === view && it.title == "Moon" } == true)
                try {
                    compose.waitUntil(timeoutMillis = 10_000) { kotlin.math.abs(place()!! - before) < 0.03f }
                } catch (error: androidx.compose.ui.test.ComposeTimeoutException) {
                    throw AssertionError("place $before became ${place()}", error)
                }
                assertTrue("chat closed", chatOpen())
            }
        } finally {
            compose.runOnUiThread {
                compose.activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
            }
        }
    }

    /**
     * REM-016.3: a change of font size, language or display size recreates
     * the activity; the chat and the question being typed stay.
     */
    @Test
    fun recreationKeepsTheOpenChatAndItsQuestion() {
        val saved = LocalAiPreference.profiles(context)
        // Any saved model shows the question field; nothing is contacted.
        LocalAiPreference.save(
            context, LocalAiChoice(LocalAiProtocol.OLLAMA, "http://127.0.0.1:11434", "test-model"),
        )
        try {
            openMoon()
            compose.openReaderActions()
            compose.onAllNodesWithText("Chat").onFirst().performClick()
            val shown = { text: String -> compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty() }
            val question = hasSetTextAction() and hasText("Question")
            compose.waitUntil(timeoutMillis = 10_000) {
                compose.onAllNodes(question).fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNode(question).performTextInput("How far is it?")

            compose.activityRule.scenario.recreate()

            compose.waitOrDescribe("the chat and its question after recreation") {
                shown("Ask about “Moon”") && shown("How far is it?")
            }
        } finally {
            LocalAiPreference.store(context, saved)
        }
    }
}
