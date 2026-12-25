package org.foundationlibrary.reader

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.test.ext.junit.runners.AndroidJUnit4
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-004, found on the A54 (2026-12-07): Settings › Storage said "No
 * memory card is available" for 11 minutes while the library sat on a
 * mounted card. The screen listed nothing until it had added up the size of
 * all 48,310 library files, and an empty list read as "no card". The
 * locations are listed at once; the size follows.
 */
@RunWith(AndroidJUnit4::class)
class StorageSectionUiTest {
    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    private fun shown(text: String) =
        compose.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun locationsAreListedWhileTheLibrarySizeIsStillBeingCounted() {
        val counting = CountDownLatch(1)
        val release = CountDownLatch(1)
        // The size is counted only for a library folder that exists.
        LibraryLocation.chosen(compose.activity).libraryDir?.mkdirs()
        compose.setContent {
            StorageSection(measure = {
                counting.countDown()
                release.await(60, TimeUnit.SECONDS)
                1_234_567L
            })
        }
        try {
            compose.waitUntil(timeoutMillis = 15_000) { shown("Phone storage") }
            assertTrue("the size count started", counting.await(15, TimeUnit.SECONDS))
            compose.waitUntil(timeoutMillis = 15_000) { shown("Offline data here: counting…") }
        } finally {
            release.countDown()
        }
        val size = "Offline data here: ${OfflineArticleText.bytes(1_234_567L)}"
        compose.waitUntil(timeoutMillis = 15_000) { shown(size) }
    }
}
