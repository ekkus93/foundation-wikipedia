package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.MessageDigest
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-002 on a device: a library from before the image fan-out moves
 * its legacy flat `media/` images into `shared-images/<prefix>/` through the
 * shared Rust core, and removes the emptied legacy directory.
 */
@RunWith(AndroidJUnit4::class)
class SharedMediaMigrationTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var dataDir: File

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "media-migration-${System.nanoTime()}")
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
    }

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    @Test
    fun legacyImagesMoveIntoTheFanOut(): Unit = runBlocking {
        val images = (0 until 100).map { "legacy image $it".toByteArray() }
        File(dataDir, "media").mkdirs()
        for (bytes in images) File(File(dataDir, "media"), sha256(bytes)).writeBytes(bytes)
        RustOfflineLibrary.open(dataDir).use { library ->
            val report = library.migrateSharedMedia()
            assertEquals(100uL, report.moved)
            assertTrue(report.finished)
            val root = library.dataDir.canonicalFile
            assertFalse(File(root, "media").exists())
            for (bytes in images) {
                val name = sha256(bytes)
                assertArrayEquals(
                    bytes,
                    File(File(File(root, "shared-images"), name.take(2)), name).readBytes(),
                )
            }
            // Nothing left: another pass moves nothing.
            assertEquals(0uL, library.migrateSharedMedia().moved)
        }
    }
}
