package org.foundationlibrary.reader

import android.os.Build
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OnDeviceModelState

/**
 * LOCAL-002 on Android: Settings › AI Assistant lists the on-device models
 * with size, licence and whether this phone qualifies. Nothing is downloaded
 * here. On the x86_64 emulator no model qualifies; on an arm64 phone with
 * dot-product (the A54) the recommended model can be downloaded and the 2B
 * needs an 8 GB phone.
 */
@RunWith(AndroidJUnit4::class)
class OnDeviceModelUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Before
    fun samplePack(): Unit = runBlocking {
        val pack = File(context.cacheDir, "on-device-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample-v2.wpack").use { input ->
                pack.outputStream().use { input.copyTo(it) }
            }
        val library = OfflineLibraryHolder.get(context)
        try {
            library.installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
        }
        library.activate("android-sample")
        pack.delete()
    }

    private fun shown(text: String, substring: Boolean = true) =
        compose.onAllNodesWithText(text, substring = substring).fetchSemanticsNodes().isNotEmpty()

    private fun inCard(name: String, text: String, substring: Boolean = true) = compose.onNode(
        hasText(text, substring = substring) and
            hasAnyAncestor(hasContentDescription("On-device model $name")),
    )

    @Test
    fun theModelsAreListedWithLicenceAndWhetherThisPhoneQualifies() {
        val models = runBlocking { OnDeviceModelsHolder.get(context) }
        val listed = runBlocking { models.list() }
        assertEquals(listOf("qwen3.5-0.8b-q4_0", "qwen3.5-2b-q4_0"), listed.map { it.id })
        assertNull("no model is chosen in a fresh install", runBlocking { models.selected() })
        val fresh = listed.all { it.state is OnDeviceModelState.NotDownloaded }

        compose.onNode(hasSetTextAction()).performTextInput("tide")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) { shown("Tide") }
        compose.onAllNodesWithText("Tide").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            compose.onAllNodesWithContentDescription("Open reader actions").fetchSemanticsNodes().isNotEmpty()
        }
        compose.openReaderActions()
        compose.waitUntil(timeoutMillis = 10_000) { shown("Settings", substring = false) }
        compose.onNodeWithText("Settings").performClick()
        compose.onNodeWithText("AI Assistant").performScrollTo().performClick()
        compose.waitUntil(timeoutMillis = 10_000) { shown("Qwen3.5 0.8B (recommended)") }
        inCard("Qwen3.5 0.8B", "Licence Apache-2.0").performScrollTo()
        inCard("Qwen3.5 2B", "Qwen3.5 2B (better answers, slower)").performScrollTo()
        if (!fresh) return // a phone where a model is already installed

        val arm64 = Build.SUPPORTED_ABIS.firstOrNull() == "arm64-v8a"
        if (!arm64) {
            inCard("Qwen3.5 0.8B", "This phone's processor type is not supported.").performScrollTo()
            inCard("Qwen3.5 0.8B", "Download", substring = false).performScrollTo().assertIsNotEnabled()
        } else if (listed[0].downloadProblems.isEmpty()) {
            inCard("Qwen3.5 0.8B", "Download", substring = false).performScrollTo().assertIsEnabled()
        }
        if (listed[1].downloadProblems.isNotEmpty()) {
            inCard("Qwen3.5 2B", "Download", substring = false).performScrollTo().assertIsNotEnabled()
        }
    }
}
