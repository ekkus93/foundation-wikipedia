package org.foundationlibrary.reader.rust

import android.os.Environment
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-004: the shared Rust library on a removable card (the app's private
 * folder there, FAT behind Android's FUSE layer). Skipped where the device
 * has no mounted removable volume, as on CI.
 */
@RunWith(AndroidJUnit4::class)
class RemovableStorageLibraryTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private var dataDir: File? = null
    private lateinit var pack: File

    @Before
    fun setUp() {
        val card = context.getExternalFilesDirs(null).filterNotNull().firstOrNull {
            Environment.isExternalStorageRemovable(it) &&
                Environment.getExternalStorageState(it) == Environment.MEDIA_MOUNTED
        }
        assumeTrue("no removable volume", card != null)
        dataDir = File(card, "library-test-${System.nanoTime()}")
        pack = File(context.cacheDir, "android-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample-v2.wpack").use { input ->
                pack.outputStream().use { input.copyTo(it) }
            }
    }

    @After
    fun tearDown() {
        dataDir?.deleteRecursively()
        if (::pack.isInitialized) pack.delete()
    }

    @Test
    fun aLibraryOnTheCardInstallsSearchesOpensAndReopens(): Unit = runBlocking {
        val dir = dataDir!!
        RustOfflineLibrary.open(dir).use { library ->
            val installed = library.installPack(pack, acceptCustomPack = true)
            assertEquals("android-sample", installed.snapshotId)
            library.activate(installed.snapshotId)
            assertEquals(listOf("Tide"), library.search("gravity").map { it.title })
            val page = library.openPage("enwiki", 1)!!
            assertTrue(page.html.contains("orbits the Earth"))
        }
        RustOfflineLibrary.open(dir).use { reopened ->
            assertEquals("android-sample", reopened.activeSnapshot())
            assertEquals(2, reopened.search("moon").size)
            assertTrue(reopened.listPacks().none { it.damaged })
        }
    }
}
