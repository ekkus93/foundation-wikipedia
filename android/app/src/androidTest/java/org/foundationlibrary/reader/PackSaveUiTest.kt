package org.foundationlibrary.reader

import androidx.compose.material3.MaterialTheme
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
}
