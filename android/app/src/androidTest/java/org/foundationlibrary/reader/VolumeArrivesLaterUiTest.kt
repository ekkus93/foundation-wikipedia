package org.foundationlibrary.reader

import android.graphics.Color
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.PackKind

/**
 * REM-014.4 on device/emulator: an article opened while its image volume is
 * not installed shows a note for each figure; when the volume is installed
 * (as Settings does), the open article shows the figures without the reader
 * having to leave it or the app restarting. Seen on the A54 on 2026-12-20:
 * the notes stayed until the app was restarted.
 */
@RunWith(AndroidJUnit4::class)
class VolumeArrivesLaterUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    @Before
    fun installTheArticlePackAlone(): Unit = runBlocking {
        val library = OfflineLibraryHolder.get(InstrumentationRegistry.getInstrumentation().targetContext)
        // A volume in use is not removed: take out the packs using it first.
        val packs = library.listPacks()
        for (pack in packs.filter { it.kind == PackKind.ARTICLES && it.volumes.isNotEmpty() }) {
            library.removePack(pack.digest)
        }
        for (pack in packs.filter { it.kind == PackKind.IMAGES }) library.removePack(pack.digest)
        installFixturePacks(library, IMAGE_PACK_FIXTURE)
        for (pack in library.listPacks()) {
            if (pack.kind == PackKind.ARTICLES && pack.volumes.isNotEmpty()) {
                check(!pack.imagesComplete) { "${pack.packId}: its volume is still installed" }
            }
        }
    }

    /** Other tests in this process expect the fixture volume installed. */
    @After
    fun reinstallTheVolume(): Unit = runBlocking {
        val library = OfflineLibraryHolder.get(InstrumentationRegistry.getInstrumentation().targetContext)
        installFixturePacks(library, IMAGE_VOLUME_FIXTURE, IMAGE_PACK_FIXTURE)
    }

    private fun webView(): WebView {
        var found: WebView? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) found = view
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return found ?: error("no article WebView")
    }

    /** Pixels of the fixture's red (212, 0, 0) figure on screen right now. */
    private fun redPixels(): Int {
        val shot = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return 0
        var red = 0
        for (y in 0 until shot.height step 2) {
            for (x in 0 until shot.width step 2) {
                val pixel = shot.getPixel(x, y)
                if (Color.red(pixel) in 190..230 && Color.green(pixel) < 30 && Color.blue(pixel) < 30) red++
            }
        }
        shot.recycle()
        return red
    }

    /** The notice is part of the page, which the reader keeps as the WebView's tag. */
    private fun pageSaysImagesAreMissing(): Boolean {
        var page = ""
        compose.runOnUiThread { page = (webView().tag as? LoadedPage)?.html.orEmpty() }
        return "2 images in this article are not available offline" in page
    }

    @Test
    fun anOpenArticleShowsItsFiguresOnceTheirVolumeIsInstalled() {
        compose.onNode(hasSetTextAction()).performTextInput("triangle")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Right triangle").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onNodeWithText("Right triangle").performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            var title: String? = null
            compose.runOnUiThread { title = webView().title }
            title == "Right triangle"
        }
        // The banner names the missing volume; no figure is drawn.
        compose.waitUntil(timeoutMillis = 15_000) { pageSaysImagesAreMissing() }
        compose.waitForIdle()
        assertEquals(0, redPixels())

        // The volume arrives, as an import from Settings installs it.
        runBlocking {
            val library = OfflineLibraryHolder.get(InstrumentationRegistry.getInstrumentation().targetContext)
            installFixturePacks(library, IMAGE_VOLUME_FIXTURE)
        }

        // The open article now draws its figure and drops the banner.
        compose.waitUntil(timeoutMillis = 30_000) { redPixels() > 2_000 }
        compose.waitUntil(timeoutMillis = 15_000) { !pageSaysImagesAreMissing() }
    }
}
