package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Column
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException

/**
 * SEC-002 on Android: Settings › About states that the app is independent of
 * the Wikimedia Foundation, and each installed pack lists its licence and
 * image credits from the pack itself.
 */
@RunWith(AndroidJUnit4::class)
class SettingsNoticesUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    @Test
    fun aboutStatesTheAppIsIndependentOfTheWikimediaFoundation() {
        compose.setContent { Column { AboutSection() } }
        compose.onNodeWithText(NON_AFFILIATION).assertExists()
        compose.onNodeWithText("CC BY-SA 4.0", substring = true).assertExists()
        // ADR 0010: the bundled search model and runtime are credited.
        compose.onNodeWithText(ON_DEVICE_SEARCH_CREDITS).assertExists()
    }

    @Test
    fun anInstalledPackListsItsLicenceAndEveryImageCredit(): Unit = runBlocking {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val library = OfflineLibraryHolder.get(context)
        installFixturePacks(library, IMAGE_VOLUME_FIXTURE, IMAGE_PACK_FIXTURE)
        val imagesPack = library.listPacks().single { it.packId == "android-images" }
        val expected = library.packNotices(imagesPack.digest, 0, 100)

        compose.setContent { OfflinePacksSection() }
        // The toggle under the android-images pack.
        val toggle = hasContentDescription("Licence and credits of android-images")
        compose.scrollPacksTo(toggle)
        compose.onNode(toggle).performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Article text:", substring = true).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText("Article text: ${expected.licenseName}", substring = true).assertExists()
        val total = expected.totalCredits.toLong()
        check(total > 0) { "the image fixture pack has no image credits" }
        compose.onNodeWithText("$total image credit", substring = true).assertExists()
        for (credit in expected.credits) {
            // Everything the credit says is shown; with no Work offline
            // choice provided the address is shown whole.
            val parts = listOfNotNull(
                credit.file.takeIf { it.isNotEmpty() },
                creditByline(credit),
                credit.note.takeIf { it.isNotEmpty() },
                credit.sourceLink.takeIf { it.isNotEmpty() }?.let { "Source: $it" },
            )
            for (part in parts) {
                compose.onAllNodesWithText(part).onFirst().performScrollTo().assertExists()
            }
        }
    }
}
