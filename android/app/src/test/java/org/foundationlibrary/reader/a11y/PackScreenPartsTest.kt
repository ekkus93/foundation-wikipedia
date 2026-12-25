package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.CardRow
import org.foundationlibrary.reader.DockedList
import org.foundationlibrary.reader.OfficialPackRow
import org.foundationlibrary.reader.PACK_DOCK_TAG
import org.foundationlibrary.reader.PACK_EDGE_TAG
import org.foundationlibrary.reader.PACK_LIST_TAG
import org.foundationlibrary.reader.PackAttention
import org.foundationlibrary.reader.PackFilter
import org.foundationlibrary.reader.PackFilterBar
import org.foundationlibrary.reader.packAttention
import org.foundationlibrary.reader.packSummary
import org.foundationlibrary.reader.packUpdates
import org.foundationlibrary.reader.updateBytes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfficialPackInfo
import uniffi.wiki_ffi.PackKind

/** The pack manager's layout: its docked button, filter, cards and what it says first. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], application = Application::class, qualifiers = "w360dp-h640dp-xhdpi")
class PackScreenPartsTest {
    @get:Rule
    val compose = createComposeRule()

    private fun list() = compose.setContent {
        AppTheme {
            DockedList(dock = { Text("Dock", Modifier.fillMaxWidth().height(54.dp)) }) {
                items(60)
            }
        }
    }

    private fun androidx.compose.foundation.lazy.LazyListScope.items(count: Int) {
        for (index in 0 until count) {
            item(key = index) {
                CardRow(first = index == 0, last = index == count - 1) { Text("Row $index") }
            }
        }
    }

    private fun top(text: String) = compose.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.top

    private fun bottom(text: String) = compose.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.bottom

    @Test
    fun theDockedButtonNeverCoversARow() {
        list()
        compose.onNodeWithText("Dock").assertIsDisplayed()
        compose.onNodeWithTag(PACK_LIST_TAG).performScrollToNode(hasText("Row 59"))
        compose.onNodeWithText("Row 59").assertIsDisplayed()
        assertTrue(bottom("Row 59") <= top("Dock"))
    }

    @Test
    fun aHairlineMarksTheTopOnceTheListIsScrolled() {
        list()
        compose.onNodeWithTag(PACK_EDGE_TAG).assertDoesNotExist()
        compose.onNodeWithTag(PACK_LIST_TAG).performScrollToNode(hasText("Row 59"))
        compose.onNodeWithTag(PACK_EDGE_TAG).assertIsDisplayed()
    }

    @Test
    fun theDockedButtonHasItsOwnBackingToTheBottom() {
        list()
        val dock = compose.onNodeWithTag(PACK_DOCK_TAG).fetchSemanticsNode().boundsInRoot
        val root = compose.onRoot().fetchSemanticsNode().boundsInRoot
        val gap = 12 * compose.density.density
        assertEquals(root.left, dock.left)
        assertEquals(root.right, dock.right)
        assertEquals(root.bottom, dock.bottom)
        assertTrue(top("Dock") - dock.top >= gap)
        compose.onNodeWithTag(PACK_LIST_TAG).performScrollToNode(hasText("Row 59"))
        assertTrue(bottom("Row 59") <= dock.top)
    }

    @Test
    @Config(qualifiers = "w640dp-h360dp-land-xhdpi")
    fun onAShortScreenTheButtonScrollsWithTheList() {
        list()
        compose.onNodeWithText("Dock").assertDoesNotExist()
        compose.onNodeWithTag(PACK_LIST_TAG).performScrollToNode(hasText("Dock"))
        compose.onNodeWithText("Dock").assertIsDisplayed()
    }

    @Test
    fun theFilterSaysWhichPartIsChosenAtLargeText() {
        var chosen by mutableStateOf(PackFilter.ALL)
        compose.setContent {
            AppTheme(fontScale = 1.3f) {
                PackFilterBar(chosen, { chosen = it }, Modifier.padding(20.dp))
            }
        }
        compose.onNodeWithText("All").assertIsSelected().assertHeightIsAtLeast(48.dp)
        compose.onNodeWithText("Updates").assertIsNotSelected().assertHeightIsAtLeast(48.dp).performClick()
        compose.onNodeWithText("Updates").assertIsSelected()
        assertEquals(PackFilter.UPDATES, chosen)
        assertEquals(emptyList<String>(), textProblems(compose.onRoot(useUnmergedTree = true).fetchSemanticsNode()))
    }

    private fun pack(id: String, installed: Boolean = false, updates: ULong? = null) = OfficialPackInfo(
        packId = id,
        kind = PackKind.ARTICLES,
        project = "enwiki",
        snapshot = "20261101",
        lineage = "enwiki/$id",
        version = 3uL,
        title = "Mathematics, statistics and computer science, part 12 of 14",
        bytes = 900uL,
        downloadBytes = 1_000uL,
        downloadedBytes = 400uL,
        requiredFreeBytes = 2_000uL,
        installed = installed,
        updatesVersion = updates,
    )

    @Test
    fun aLongPackNameStaysWholeAtLargeText() {
        compose.setContent {
            AppTheme(fontScale = 1.3f) {
                CardRow(first = true, last = true, modifier = Modifier.padding(20.dp)) {
                    OfficialPackRow(pack("maths-12", installed = true), enabled = true, onDownload = {})
                }
            }
        }
        compose.onNodeWithText("Installed").assertIsDisplayed()
        assertEquals(emptyList<String>(), textProblems(compose.onRoot(useUnmergedTree = true).fetchSemanticsNode()))
    }

    @Test
    fun updatesAreThePacksWithANewerVersionNotYetInstalled() {
        val catalog = OfficialCatalogInfo(
            publisher = "Project",
            sequence = 1uL,
            generated = "2026-12-24",
            packs = listOf(
                pack("new"),
                pack("update", updates = 2uL),
                pack("done", installed = true, updates = 2uL),
            ),
        )
        val updates = packUpdates(catalog)
        assertEquals(listOf("update"), updates.map { it.packId })
        assertEquals(600L, updateBytes(updates))
        assertEquals(emptyList<OfficialPackInfo>(), packUpdates(null))
    }

    @Test
    fun whatIsUnderWayComesBeforeWhatWaits() {
        fun attention(importing: Boolean = false, owed: Boolean = false, downloading: Boolean = false) =
            packAttention(
                verifying = false, importing = importing, downloading = downloading,
                rebuilding = false, importOwed = owed, searchStale = true, updates = 2,
            )
        assertEquals(listOf(PackAttention.SEARCH, PackAttention.UPDATES), attention())
        // A running import's earlier failure is not offered again while it runs.
        assertEquals(PackAttention.IMPORTING, attention(importing = true, owed = true).first())
        assertTrue(PackAttention.UNFINISHED_IMPORT !in attention(importing = true, owed = true))
        assertEquals(PackAttention.UNFINISHED_IMPORT, attention(owed = true).first())
        assertTrue(PackAttention.UPDATES !in attention(downloading = true))
    }

    @Test
    fun theSummaryCountsWhatIsInstalled() {
        assertEquals("No packs installed", packSummary(0, 0))
        assertEquals("1 pack installed · 1.0 MB", packSummary(1, 1L shl 20))
        assertEquals("49 packs installed · 3.5 GB", packSummary(49, 3_758_096_384L))
    }
}
