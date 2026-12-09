package org.foundationlibrary.reader

import android.content.Context
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException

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
    private var savedActive: String? = null

    @Before
    fun samplePackActive(): Unit = runBlocking {
        savedOffline = prefs.getString(ReaderOfflinePreference.KEY, null)
        val library = OfflineLibraryHolder.get(context)
        savedActive = library.activeSnapshot()
        val pack = File(context.cacheDir, "reopen-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample-v2.wpack").use { input -> pack.outputStream().use { input.copyTo(it) } }
        try {
            library.installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // Installed by an earlier test.
        }
        pack.delete()
        library.activate("android-sample")
        prefs.edit().putString(ReaderOfflinePreference.KEY, ReaderOfflinePreference.encode(true)).commit()
        compose.activityRule.scenario.recreate()
    }

    @After
    fun restore(): Unit = runBlocking {
        val editor = prefs.edit()
        if (savedOffline == null) editor.remove(ReaderOfflinePreference.KEY)
        else editor.putString(ReaderOfflinePreference.KEY, savedOffline)
        editor.commit()
        savedActive?.takeIf { it != "android-sample" }?.let { OfflineLibraryHolder.get(context).activate(it) }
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
}
