package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * ADR 0012 on a device: packs from before the single library are found,
 * never read, and removed on request through the shared Rust core, leaving
 * the installed packs and everything else in the data directory.
 */
@RunWith(AndroidJUnit4::class)
class LegacyPacksTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var dataDir: File

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "legacy-packs-${System.nanoTime()}")
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
    }

    @Test
    fun oldFormatPacksAreListedAndRemovedOnRequest(): Unit = runBlocking {
        // As an earlier version left it: an installed snapshot, its images
        // and the active-pack pointer.
        File(dataDir, "snapshots/old-pack").mkdirs()
        File(dataDir, "snapshots/old-pack/articles.shard").writeBytes(ByteArray(64))
        File(dataDir, "shared-images/ab").mkdirs()
        File(dataDir, "current").writeText("old-pack")
        File(dataDir, "saved").mkdirs()
        RustOfflineLibrary.open(dataDir).use { library ->
            assertTrue(library.hasLegacyPacks())
            assertTrue(library.listPacks().isEmpty())
            assets().open("android-sample.wpack").use { input -> library.importPack(input) { true } }
            library.removeLegacyPacks()
            assertFalse(library.hasLegacyPacks())
            assertEquals(listOf("android-sample"), library.listPacks().map { it.packId })
            assertEquals(1, library.search("gravity").size)
        }
        for (gone in listOf("snapshots", "shared-images", "current")) {
            assertFalse(gone, File(dataDir, gone).exists())
        }
        assertTrue("saved articles are kept", File(dataDir, "saved").isDirectory)
    }

    private fun assets() = InstrumentationRegistry.getInstrumentation().context.assets
}
