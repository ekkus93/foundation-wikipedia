package org.foundationlibrary.reader

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.SearchIndexState

/**
 * REL-002 (found on the A54): after the library is closed and reopened
 * while the reader is open, as moving it between phone storage and a card
 * does (MOBPACK-004), the reader searches the reopened library instead of
 * calling the closed object ("OfflineLibrary object has already been
 * destroyed").
 */
@RunWith(AndroidJUnit4::class)
class LibraryReopenUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val prefs get() =
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    private var savedOffline: String? = null

    @Before
    fun samplePackActive(): Unit = runBlocking {
        savedOffline = prefs.getString(ReaderOfflinePreference.KEY, null)
        val library = OfflineLibraryHolder.get(context)
        val pack = File(context.cacheDir, "reopen-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample.wpack").use { input -> pack.outputStream().use { input.copyTo(it) } }
        try {
            library.installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // Installed by an earlier test.
        }
        pack.delete()
        prefs.edit().putString(ReaderOfflinePreference.KEY, ReaderOfflinePreference.encode(true)).commit()
        compose.activityRule.scenario.recreate()
    }

    @After
    fun restore(): Unit = runBlocking {
        val editor = prefs.edit()
        if (savedOffline == null) editor.remove(ReaderOfflinePreference.KEY)
        else editor.putString(ReaderOfflinePreference.KEY, savedOffline)
        editor.commit()
    }

    private fun shown(text: String) =
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()

    private fun searchTide() {
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement("tide")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown("Tide") }
    }

    @Test
    fun theReaderSearchesTheLibraryAgainAfterItIsReopened() {
        searchTide()
        // Close and reopen the library under the open reader, as a move does.
        runBlocking { OfflineLibraryHolder.whileClosed { } }
        compose.waitForIdle()
        compose.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement("moon")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown("Moon") }
    }

    @Test
    fun refusedPackSearchShowsARepairNoticeAndCanBeRetried() {
        val root = kotlin.io.path.createTempDirectory(context.cacheDir.toPath(), "stale-search-").toFile()
        try {
            val pack = File(root, "sample.wpack")
            InstrumentationRegistry.getInstrumentation().context.assets
                .open("android-sample.wpack").use { input -> pack.outputStream().use { input.copyTo(it) } }
            runBlocking {
                RustOfflineLibrary.open(root).use { it.installPack(pack, acceptCustomPack = true) }
            }
            // Mark the index stale while the library is closed. Updating
            // ordinary metadata also works without platform SQLite's FTS5.
            SQLiteDatabase.openDatabase(
                File(root, "library/library.sqlite").path, null, SQLiteDatabase.OPEN_READWRITE,
            ).use { it.execSQL("UPDATE search_meta SET value = 0 WHERE key = 'format'") }
            runBlocking { RustOfflineLibrary.open(root) }.use { library ->
                assertEquals(SearchIndexState.STALE, runBlocking { library.searchState() })
                OfflineLibraryHolder.useForTest(library)
                try {
                    compose.activityRule.scenario.recreate()
                    compose.waitUntil(timeoutMillis = 30_000) {
                        compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty()
                    }
                    compose.onAllNodes(hasSetTextAction()).onFirst().performTextReplacement("tide")
                    compose.onNodeWithContentDescription("Search").performClick()
                    compose.waitUntil(timeoutMillis = 15_000) {
                        shown(SEARCH_NEEDS_REBUILD) &&
                            compose.onAllNodesWithTag("reader-search-problem").fetchSemanticsNodes().isNotEmpty()
                    }
                    compose.openReaderActions()
                    compose.waitUntil(timeoutMillis = 10_000) { shown("Settings") }
                    compose.onNodeWithText("Settings").performClick()
                    compose.onNodeWithText("Wikipedia & Offline Data").performScrollTo().performClick()
                    compose.waitUntil(timeoutMillis = 15_000) { shown("Rebuild search") }
                    compose.onNodeWithText("Rebuild search").performScrollTo().performClick()
                    compose.waitUntil(timeoutMillis = 15_000) {
                        compose.onAllNodesWithText("Search rebuilt:", substring = true)
                            .fetchSemanticsNodes().isNotEmpty()
                    }
                    compose.onNodeWithText("← Settings").performClick()
                    compose.onNodeWithText("← Reader").performClick()
                    searchTide()
                    compose.onAllNodesWithTag("reader-search-problem").assertCountEquals(0)
                } finally {
                    OfflineLibraryHolder.useForTest(null)
                    compose.activityRule.scenario.close()
                }
            }
        } finally {
            root.deleteRecursively()
        }
    }
}
