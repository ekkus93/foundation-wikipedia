package org.foundationlibrary.reader

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.material3.MaterialTheme
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Owner decision 18b on device/emulator: an article read from an installed
 * pack is saved from the Offline sheet with Work offline on, by the save
 * that makes no network request.
 */
@RunWith(AndroidJUnit4::class)
class PackSaveUiTest {
    @get:Rule
    val compose = createComposeRule()

    private suspend fun library() =
        OfflineLibraryHolder.get(InstrumentationRegistry.getInstrumentation().targetContext)

    private lateinit var page: ShownPage

    @Before
    fun installThePack(): Unit = runBlocking {
        val library = library()
        installFixturePacks(library, IMAGE_VOLUME_FIXTURE, IMAGE_PACK_FIXTURE)
        val hit = library.search("triangle").first { it.title == "Right triangle" }
        page = ShownPage(
            hit.project, hit.pageId.toLong(), hit.revisionId.toLong(), hit.title, online = false,
        )
        library.removeSavedArticle(page.project, page.pageId)
    }

    @After
    fun removeTheSave(): Unit = runBlocking {
        library().removeSavedArticle(page.project, page.pageId)
    }

    private fun waitFor(text: String) = compose.waitUntil(timeoutMillis = 30_000) {
        compose.onAllNodesWithText(text).fetchSemanticsNodes().isNotEmpty()
    }

    @Test
    fun aPackArticleIsSavedWithWorkOfflineOn() {
        compose.setContent {
            MaterialTheme {
                OfflineArticleSheet(
                    page = page, workOffline = true, onWorkOffline = {},
                    onManagePacks = {}, onDismiss = {},
                )
            }
        }
        waitFor("Save offline")
        compose.onNodeWithText("Save offline").performScrollTo().performClick()
        waitFor("Saved")
        compose.onNodeWithText("Saved").assertIsNotEnabled()
        val saved = runBlocking { library().savedArticles() }.single { it.pageId.toLong() == page.pageId }
        assertEquals(page.revisionId, saved.revisionId.toLong())
    }

    /**
     * On the owner's A54 (three-button navigation) the sheet opened half
     * expanded, so after a save its lower controls ran off the screen under
     * the navigation buttons: a tap on "Remove saved copy" pressed Home. Every
     * control must be above the navigation bar without dragging the sheet.
     */
    @Test
    fun afterASaveEveryControlIsAboveTheNavigationBar() {
        var navigationBar = 0
        compose.setContent {
            navigationBar = WindowInsets.navigationBars.getBottom(LocalDensity.current)
            MaterialTheme {
                OfflineArticleSheet(
                    page = page, workOffline = true, onWorkOffline = {},
                    onManagePacks = {}, onDismiss = {},
                )
            }
        }
        waitFor("Save offline")
        compose.onNodeWithText("Save offline").performClick()
        waitFor("Remove saved copy")
        compose.waitForIdle()
        // The sheet is its own window, drawn under the system bars.
        val sheet = compose.onAllNodes(isRoot()).fetchSemanticsNodes().last()
        val limit = sheet.size.height - navigationBar
        for (label in listOf("Remove saved copy", "Manage packs", "Work offline (no network)")) {
            val bottom = compose.onNodeWithText(label).fetchSemanticsNode().boundsInRoot.bottom
            assertTrue("“$label” ends at $bottom, below $limit (navigation bar $navigationBar)", bottom <= limit)
        }
    }
}
