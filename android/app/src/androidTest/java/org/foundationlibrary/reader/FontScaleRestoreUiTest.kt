package org.foundationlibrary.reader

import android.os.ParcelFileDescriptor
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.wiki_ffi.LibraryException

/**
 * A change of the system font size, made the way the phone makes it, keeps
 * the open article and the place in it, with the article in front or with the
 * pack manager over it. ([ReaderRestoreUiTest] recreates the activity
 * without changing any setting.)
 */
@RunWith(AndroidJUnit4::class)
class FontScaleRestoreUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private val instrumentation get() = InstrumentationRegistry.getInstrumentation()

    @Before
    fun installFixturePack(): Unit = runBlocking {
        val context = instrumentation.targetContext
        val pack = File(context.cacheDir, "font-scale-sample.wpack")
        instrumentation.context.assets.open("android-sample.wpack").use { input ->
            pack.outputStream().use { input.copyTo(it) }
        }
        try {
            OfflineLibraryHolder.get(context).installPack(pack, acceptCustomPack = true)
        } catch (_: LibraryException.AlreadyInstalled) {
            // A previous test in this process installed it.
        }
        pack.delete()
    }

    private fun shell(command: String): String =
        ParcelFileDescriptor.AutoCloseInputStream(
            instrumentation.uiAutomation.executeShellCommand(command),
        ).use { it.readBytes().decodeToString().trim() }

    private fun <T> onWebView(block: (WebView) -> T): T? {
        var result: T? = null
        compose.runOnUiThread {
            fun search(view: View) {
                if (view is WebView) result = block(view)
                if (view is ViewGroup) for (i in 0 until view.childCount) search(view.getChildAt(i))
            }
            search(compose.activity.window.decorView)
        }
        return result
    }

    private fun contentPx(web: WebView) =
        (web.contentHeight * web.resources.displayMetrics.density).toInt()

    private fun place(): Float = onWebView { it.scrollY.toFloat() / contentPx(it) }!!

    private fun openMoonHalfWayDown() {
        compose.onNode(hasSetTextAction()).performTextInput("moon")
        compose.onNodeWithContentDescription("Search").performClick()
        compose.waitUntil(timeoutMillis = 15_000) {
            compose.onAllNodesWithText("Moon").fetchSemanticsNodes().isNotEmpty()
        }
        compose.onAllNodesWithText("Moon").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 30_000) {
            onWebView { it.title == "Moon" && contentPx(it) > 3 * it.height } == true
        }
        onWebView { it.scrollTo(0, contentPx(it) / 3) }
        compose.waitForIdle()
    }

    /** Set another system font size, run [check] on the recreated activity, and put it back. */
    private fun atAnotherFontSize(check: () -> Unit) {
        val before = shell("settings get system font_scale")
        val old = compose.activity
        val scale = if (old.resources.configuration.fontScale > 1.2f) 1.0f else 1.3f
        try {
            shell("settings put system font_scale $scale")
            compose.waitUntil(timeoutMillis = 20_000) {
                compose.activity !== old && compose.activity.resources.configuration.fontScale == scale
            }
            check()
        } finally {
            if (before == "null" || before.isEmpty()) {
                shell("settings delete system font_scale")
            } else {
                shell("settings put system font_scale $before")
            }
        }
    }

    private fun waitForMoonAt(expected: Float) {
        compose.waitOrDescribe("Moon at $expected after the font size change") {
            onWebView {
                it.title == "Moon" && contentPx(it) > it.height &&
                    kotlin.math.abs(it.scrollY.toFloat() / contentPx(it) - expected) < 0.08f
            } == true
        }
    }

    @Test
    fun aFontSizeChangeKeepsTheArticleAndItsPlace() {
        openMoonHalfWayDown()
        val before = place()
        assertTrue("$before", before > 0.2f)
        atAnotherFontSize { waitForMoonAt(before) }
    }

    @Test
    fun aFontSizeChangeUnderThePackManagerKeepsTheArticle() {
        openMoonHalfWayDown()
        val before = place()
        compose.openReaderActions()
        compose.onAllNodesWithText("Settings").onFirst().performClick()
        compose.waitUntil(timeoutMillis = 10_000) {
            compose.onAllNodesWithText("Wikipedia & Offline Data").fetchSemanticsNodes().isNotEmpty()
        }
        val reader = onWebView { it }
        compose.onNodeWithText("Wikipedia & Offline Data").performScrollTo().performClick()
        val inPackManager = {
            compose.onAllNodesWithText("← Settings").fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitUntil(timeoutMillis = 15_000) { inPackManager() }
        assertTrue("the reader was rebuilt", onWebView { it === reader } == true)
        atAnotherFontSize {
            compose.waitUntil(timeoutMillis = 15_000) { inPackManager() }
            // Back to the Settings menu, then to the reader.
            repeat(2) {
                compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
                compose.waitForIdle()
            }
            waitForMoonAt(before)
        }
    }
}
