package org.foundationlibrary.reader

import android.content.Context
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isToggleable
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException

/**
 * MOB-004: the reader's Bookmark action saves the open article, Settings ›
 * History & Saved Content lists bookmarks and (only with history on) the
 * articles opened, and choosing one returns to the reader showing it.
 */
@RunWith(AndroidJUnit4::class)
class SavedContentUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val consent get() =
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    private var savedConsent: String? = null
    private var savedOffline: String? = null

    @Before
    fun startEmpty(): Unit = runBlocking {
        val pack = File(context.cacheDir, "saved-sample-v2.wpack")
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
        savedConsent = consent.getString(ReaderHistoryPreference.KEY, null)
        savedOffline = consent.getString(ReaderOfflinePreference.KEY, null)
        val state = ReaderStateHolder.get(context)
        for (page in state.savedContent().bookmarks) state.removeBookmark(page.project, page.pageId.toLong())
        state.clearHistory()
        // Start with history off; the activity reads the choice when created.
        consent.edit().putString(ReaderHistoryPreference.KEY, ReaderHistoryPreference.encode(false)).commit()
        compose.activityRule.scenario.recreate()
    }

    @After
    fun restoreConsent() {
        consent.edit()
            .putString(ReaderHistoryPreference.KEY, savedConsent)
            .putString(ReaderOfflinePreference.KEY, savedOffline)
            .commit()
    }

    private fun shown(text: String) = compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    /**
     * Wait for [message]; on a timeout, fail with the texts on screen (a
     * different message, such as a reader-state error, explains an
     * intermittent failure that a bare timeout hid).
     */
    private fun waitForMessage(message: String) {
        try {
            compose.waitUntil(timeoutMillis = 30_000) { shown(message) }
        } catch (timeout: ComposeTimeoutException) {
            val texts = compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsProperties.Text))
                .fetchSemanticsNodes()
                .flatMap { node -> node.config[SemanticsProperties.Text].map { it.text } }
            throw AssertionError("“$message” not shown in 30 s; on screen: ${texts.takeLast(12)}", timeout)
        }
    }

    private fun open(query: String, title: String) {
        compose.onNode(hasSetTextAction()).performTextClearance()
        compose.onNode(hasSetTextAction()).performTextInput(query)
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown(title) }
        compose.onAllNodesWithText(title).onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodesWithContentDescription("Open reader actions").fetchSemanticsNodes().isNotEmpty() &&
                compose.onAllNodesWithContentDescription("Search results").fetchSemanticsNodes().isEmpty()
        }
        // The article loads after the results close. The bar's bookmark button
        // is enabled only once a page is shown (from the welcome page: this one;
        // after another article: possibly still that one, so wait further).
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodes(
                (hasContentDescription("Bookmark") or hasContentDescription("Remove bookmark")) and isEnabled(),
            ).fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitForIdle()
    }

    /** The bar's bookmark button offers to remove the bookmark. */
    private fun bookmarkedNow() =
        compose.onAllNodesWithContentDescription("Remove bookmark").fetchSemanticsNodes().isNotEmpty()

    private fun action(label: String) {
        compose.openReaderActions()
        compose.onNodeWithText(label).performClick()
    }

    private fun savedContentSettings() {
        action("Settings")
        compose.onNodeWithText("History & Saved Content").performScrollTo().performClick()
        compose.waitUntil(timeoutMillis = 10_000) { shown("Bookmarks") && !shown("Loading…") }
    }

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun bookmarkingAndOpeningHistoryReturnToTheReader(): Unit = runBlocking {
        // With no article shown there is nothing to bookmark.
        compose.onNodeWithContentDescription("Bookmark").assertIsNotEnabled()
        open("tide", "Tide")
        compose.onNodeWithContentDescription("Bookmark").performClick()
        // The bookmark is a library write: allow a slow CI emulator the same 30 s as other writes.
        waitForMessage("Bookmarked “Tide”.")
        assertTrue("the button now removes it", bookmarkedNow())

        // History is off: opening an article records nothing.
        savedContentSettings()
        assertTrue(shown("Tide"))
        assertTrue(shown("No saved history."))
        compose.onNode(isToggleable()).performClick() // turn history on
        compose.waitUntil(timeoutMillis = 10_000) { shown("No articles opened yet.") }
        back()
        back()
        open("moon", "Moon")
        val state = ReaderStateHolder.get(context)
        compose.waitUntil(timeoutMillis = 10_000) {
            runBlocking { state.savedContent().history.isNotEmpty() }
        }
        assertEquals(listOf(1uL), state.savedContent().history.map { it.pageId })

        // Choosing the bookmark returns to the reader showing it.
        savedContentSettings()
        assertTrue(shown("Moon"))
        compose.onAllNodesWithText("Tide").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            !shown("History & Saved Content")
        }
        compose.waitUntil(timeoutMillis = 10_000) { bookmarkedNow() }

        // Clearing history keeps bookmarks.
        savedContentSettings()
        compose.onNodeWithText("Clear history").performScrollTo().performClick()
        compose.onNodeWithText("Clear").performClick()
        compose.waitUntil(timeoutMillis = 10_000) { runBlocking { state.savedContent().history.isEmpty() } }
        assertFalse(runBlocking { state.savedContent().bookmarks.isEmpty() })
    }

    /**
     * A page bookmarked while read live keeps its title, is listed as
     * "Wikipedia online" although the pack does not have it, and opens live;
     * with Work offline on it says what is needed and requests nothing.
     */
    @Test
    fun aLiveBookmarkIsListedWithItsTitleAndOpensOnlyOnline(): Unit = runBlocking {
        val state = ReaderStateHolder.get(context)
        assertTrue(state.toggleBookmark("enwiki", 19331, 1388389273, liveTitle = "Moon (saved live)"))
        val saved = state.savedContent().bookmarks.single()
        assertEquals("Moon (saved live)", saved.liveTitle)
        assertEquals(null, saved.title) // the sample pack's Moon is page 1
        consent.edit().putString(ReaderOfflinePreference.KEY, ReaderOfflinePreference.encode(true)).commit()
        compose.activityRule.scenario.recreate()

        savedContentSettings()
        assertTrue(shown("Moon (saved live)"))
        assertTrue(shown("Wikipedia online"))
        compose.onNodeWithText("Moon (saved live)").performClick()
        compose.waitUntil(timeoutMillis = 10_000) { shown(ONLINE_NEEDS_NETWORK) }
        assertTrue(state.removeBookmark("enwiki", 19331))
    }

    /**
     * Opt-in (`-e onlineLive true`): bookmarking and visiting a live page
     * store its title, and the saved bookmark opens it live again.
     */
    @Test
    fun aLivePageIsBookmarkedAndRecordedWithItsTitle(): Unit = runBlocking {
        val live = InstrumentationRegistry.getArguments().getString("onlineLive") == "true"
        org.junit.Assume.assumeTrue("opt-in: -e onlineLive true", live)
        consent.edit()
            .putString(ReaderOfflinePreference.KEY, ReaderOfflinePreference.encode(false))
            .putString(ReaderHistoryPreference.KEY, ReaderHistoryPreference.encode(true))
            .commit()
        val state = ReaderStateHolder.get(context)
        state.setHistoryEnabled(true)
        try {
            readLiveMoonAndBookmarkIt(state)
        } finally {
            for (page in state.savedContent().bookmarks) state.removeBookmark(page.project, page.pageId.toLong())
            state.clearHistory()
            state.setHistoryEnabled(false)
        }
    }

    private suspend fun readLiveMoonAndBookmarkIt(state: org.foundationlibrary.reader.rust.RustReaderState) {
        compose.activityRule.scenario.recreate()
        compose.chooseSearchSource("Wikipedia")
        open("moon", "Moon")
        // The live page has arrived once its visit is recorded, with its title.
        compose.waitUntil(timeoutMillis = 30_000) {
            runBlocking { state.savedContent().history.any { it.liveTitle == "Moon" } }
        }
        compose.onNodeWithContentDescription("Bookmark").performClick()
        compose.waitUntil(timeoutMillis = 10_000) { shown("Bookmarked “Moon”.") }
        val bookmark = state.savedContent().bookmarks.single()
        assertEquals("Moon", bookmark.liveTitle)

        savedContentSettings()
        compose.onAllNodesWithText("Moon").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) { !shown("History & Saved Content") }
        compose.waitUntil(timeoutMillis = 30_000) { bookmarkedNow() }
    }
}
