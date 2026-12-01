package org.foundationlibrary.reader

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createAndroidComposeRule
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
        val pack = File(context.cacheDir, "notices-images-v2.wpack")
        instrumentation.context.assets.open("android-images-v2.wpack").use { input ->
            pack.outputStream().use { input.copyTo(it) }
        }
        val library = OfflineLibraryHolder.get(context)
        try {
            library.installPack(pack, acceptCustomPack = true) // installed, not activated
        } catch (_: LibraryException.AlreadyInstalled) {
            // An earlier test installed it.
        }
        pack.delete()
        val expected = library.packNotices("android-images", 0, 100)

        compose.setContent {
            Column(Modifier.verticalScroll(rememberScrollState())) { OfflinePacksSection() }
        }
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("android-images", substring = true).fetchSemanticsNodes().isNotEmpty()
        }
        // The toggle under the android-images pack (packs are listed in order).
        val ids = runBlocking { library.listPacks() }.filter { !it.damaged }.map { it.snapshotId }
        compose.onAllNodesWithText("Licence and credits")[ids.indexOf("android-images")]
            .performScrollTo().performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Article text:", substring = true).fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText("Article text: ${expected.licenseName}", substring = true).assertExists()
        val total = expected.totalCredits.toLong()
        check(total > 0) { "the image fixture pack has no image credits" }
        compose.onNodeWithText("$total image credit", substring = true).assertExists()
        for (credit in expected.credits) {
            compose.onAllNodesWithText(creditText(credit)).onFirst().performScrollTo().assertExists()
        }
    }
}
