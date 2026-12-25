package org.foundationlibrary.reader.a11y

import android.app.Application
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import org.foundationlibrary.reader.ImageAvailabilityText
import org.foundationlibrary.reader.ImageVolumesStatus
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.RepairAction
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

/** A pack's image volumes: one line until opened, then a compact list. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ImageVolumesStatusTest {
    @get:Rule
    val compose = createComposeRule()

    private var picked = 0
    private val downloaded = mutableListOf<String>()

    private fun pack(volumes: List<String>) = LibraryPack(
        digest = "d", packId = "biology", kind = PackKind.ARTICLES, project = "enwiki",
        snapshot = "20261101", lineage = "enwiki/biology/01", version = 2u,
        trust = PackTrust.VERIFIED_PUBLISHER, trustLabel = "", articles = 1u, images = 0u,
        bytes = 1u, missingVolumes = volumes,
        volumes = volumes.map { VolumeDependency(it, VolumeStatus.NOT_INSTALLED) },
        textInstalled = true, imagesComplete = false,
        repairActions = volumes.flatMap {
            listOf(
                RepairAction(RepairKind.DOWNLOAD_OFFICIAL_VOLUME, it),
                RepairAction(RepairKind.IMPORT_VOLUME_FILE, it),
            )
        },
        available = true, condition = PackCondition.READY,
    )

    private fun show(volumes: List<String>, ids: Map<String, String?>) = compose.setContent {
        AppTheme {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                ImageVolumesStatus(pack(volumes), ids, true, { picked++ }, { downloaded += it })
            }
        }
    }

    private val two = listOf("enwiki/images/physics/01", "enwiki/images/physics/02")

    @Test
    fun severalVolumesAreOneLineUntilOpened() {
        show(two, mapOf(two[0] to "physics-images-01"))
        compose.onNodeWithText("Text installed. 2 image volumes are not installed.").assertExists()
        compose.onNodeWithText(two[0]).assertDoesNotExist()
        compose.onNodeWithText("Get").assertDoesNotExist()

        compose.onNodeWithText("Show volumes").performClick()

        compose.onNodeWithText(two[0]).assertExists()
        assertEquals(2, compose.onAllNodesWithText("Not installed").fetchSemanticsNodes().size)
        // The hint for the one the catalog does not offer, once.
        compose.onNodeWithText(ImageAvailabilityText.REFRESH_CATALOG_HINT).assertExists()
        compose.onNodeWithContentDescription("Download ${two[0]} (official)")
            .performScrollTo().assertHeightIsAtLeast(48.dp).performClick()
        compose.onNodeWithContentDescription("Download ${two[1]} (official)").assertDoesNotExist()
        compose.onNodeWithContentDescription("Import ${two[1]} from a file")
            .performScrollTo().assertHeightIsAtLeast(48.dp).performClick()
        assertEquals(listOf("physics-images-01"), downloaded)
        assertEquals(1, picked)
    }

    @Test
    fun oneVolumeIsListedWithoutADisclosure() {
        show(two.take(1), emptyMap())
        compose.onNodeWithText("Show volumes").assertDoesNotExist()
        compose.onNodeWithText("Text installed. Images incomplete.").assertExists()
        compose.onNodeWithText(two[0]).assertExists()
        compose.onNodeWithText("Import").assertExists()
    }
}
