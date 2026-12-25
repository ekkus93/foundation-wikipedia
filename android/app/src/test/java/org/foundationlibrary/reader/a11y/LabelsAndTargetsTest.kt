package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.remember
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.ImageAvailabilityText
import org.foundationlibrary.reader.ImageNotices
import org.foundationlibrary.reader.ReaderActionsMenu
import org.foundationlibrary.reader.ReaderBottomBar
import org.foundationlibrary.reader.ReaderControls
import org.foundationlibrary.reader.ReaderSearchBar
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * REM-016.3: what a screen reader is told about the reader's controls, and
 * that they are at least 48 dp to touch.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h800dp-xhdpi")
class LabelsAndTargetsTest {
    @get:Rule
    val compose = createComposeRule()

    private fun clickable(): List<SemanticsNode> =
        compose.onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.OnClick)).fetchSemanticsNodes()

    private fun SemanticsNode.spoken(): String =
        (config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
            config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text }).joinToString(" ")

    private fun readerControls() {
        compose.setContent {
            AppTheme {
                Column {
                    ReaderSearchBar(
                        query = "", onQueryChange = {}, online = false, ready = true,
                        opening = false, busy = false, workingOffline = false,
                        onSearch = {}, onChooseSource = {},
                    )
                    ReaderActionsMenu(
                        modifier = androidx.compose.ui.Modifier, chatFocus = remember { FocusRequester() },
                        onChat = {}, onOffline = {}, onSettings = {},
                    )
                    ReaderBottomBar(
                        controls = ReaderControls().apply { canGoBack = true },
                        bookmarked = false, pageShown = true, actionsOpen = false,
                        onBookmark = {}, onActions = {},
                    )
                }
            }
        }
    }

    @Test
    fun everyControlOfTheReaderHasANameAndIsAtLeast48Dp() {
        readerControls()
        val nodes = clickable()
        assertTrue("found ${nodes.size}", nodes.size >= 10)
        val min = with(compose.density) { 48.dp.toPx() } - 0.5f
        for (node in nodes) {
            assertTrue("unnamed control at ${node.boundsInRoot}", node.spoken().isNotBlank())
            val touch = node.touchBoundsInRoot
            assertTrue("${node.spoken()}: ${touch.width} x ${touch.height}", touch.width >= min && touch.height >= min)
        }
    }

    /** The bar alone, recording which way Ask went. */
    private fun ask(selecting: Boolean, offlineArticle: Boolean): Pair<String, List<String>> {
        val went = mutableListOf<String>()
        val controls = ReaderControls().apply {
            this.selecting = selecting
            askAboutSelection = { went.add("selection") }
        }
        compose.setContent {
            AppTheme {
                ReaderBottomBar(
                    controls = controls, bookmarked = false, pageShown = offlineArticle,
                    actionsOpen = false, onBookmark = {}, onActions = {},
                    offlineArticleShown = offlineArticle, onChat = { went += "chat" },
                )
            }
        }
        val button = compose.onNodeWithContentDescription("Ask", substring = true)
        val spoken = button.fetchSemanticsNode().spoken()
        button.performClick()
        compose.waitForIdle()
        return spoken to went
    }

    @Test
    fun askWithTextSelectedAsksAboutTheSelection() {
        val (spoken, went) = ask(selecting = true, offlineArticle = true)
        assertTrue(spoken, spoken.startsWith("Ask about selection"))
        assertEquals(listOf("selection"), went)
    }

    @Test
    fun askWithNothingSelectedOpensTheChat() {
        val (spoken, went) = ask(selecting = false, offlineArticle = true)
        assertTrue(spoken, spoken.startsWith("Ask about this article"))
        assertEquals(listOf("chat"), went)
    }

    /** Chat reads only offline articles, so a selection elsewhere just opens it. */
    @Test
    fun askOutsideAnOfflineArticleOpensTheChat() {
        val (spoken, went) = ask(selecting = true, offlineArticle = false)
        assertTrue(spoken, spoken.startsWith("Ask, open chat"))
        assertEquals(listOf("chat"), went)
    }

    @Test
    fun theSourceButtonsNameContainsTheChoiceItShows() {
        readerControls()
        compose.onNodeWithContentDescription("choose where to search", substring = true, ignoreCase = true)
            .assert(
                SemanticsMatcher("names the shown source \"Packs\"") { "Packs" in it.spoken().substringBefore("hoose") },
            )
    }

    @Test
    fun theActionsMenuRowsAreAnnouncedAsButtons() {
        readerControls()
        for (label in listOf("Chat", "Offline", "Settings")) {
            compose.onNodeWithText(label).assert(
                SemanticsMatcher.expectValue(SemanticsProperties.Role, androidx.compose.ui.semantics.Role.Button),
            )
        }
    }

    @Test
    fun theOmittedImagesLineIsStillReadOut() {
        val line = "3 images were left out of this pack."
        compose.setContent { AppTheme { ImageNotices(null, line, onManagePacks = {}) } }
        // A content description replaces a text's own words for TalkBack.
        val node = compose.onAllNodesWithText(line).fetchSemanticsNodes().single()
        val description = node.config.getOrNull(SemanticsProperties.ContentDescription)
        assertTrue("replaced by $description", description == null || description.any { line in it })
    }

    @Test
    fun theImageBannerKeepsItsWords() {
        val banner = ImageAvailabilityText.ArticleBanner("2 images are not installed.", listOf("Volume A"))
        compose.setContent { AppTheme { ImageNotices(banner, null, onManagePacks = {}) } }
        compose.onNodeWithText("2 images are not installed.").assertExists()
        compose.onNodeWithText("Manage image volumes").assertExists()
    }

    @Test
    fun theImageNoticeKeepsVolumeNamesBehindADisclosureAndCanBeDismissed() {
        val banner = ImageAvailabilityText.ArticleBanner("2 images are not installed.", listOf("Volume A"))
        var dismissed = 0
        compose.setContent { AppTheme { ImageNotices(banner, null, onManagePacks = {}, onDismiss = { dismissed++ }) } }
        compose.onNodeWithText("Volume A").assertDoesNotExist()
        compose.onNodeWithText("Show volumes").performClick()
        compose.onNodeWithText("Volume A").assertExists()
        compose.onNodeWithText("Hide volumes").performClick()
        compose.onNodeWithText("Volume A").assertDoesNotExist()
        val min = with(compose.density) { 48.dp.toPx() } - 0.5f
        for (node in clickable()) {
            val touch = node.touchBoundsInRoot
            assertTrue("${node.spoken()}: ${touch.width} x ${touch.height}", touch.width >= min && touch.height >= min)
        }
        compose.onNodeWithContentDescription("Dismiss image notice").performClick()
        assertEquals(1, dismissed)
    }
}
