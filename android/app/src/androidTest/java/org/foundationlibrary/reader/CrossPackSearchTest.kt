package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-002 on a device: search, opening and images cover every
 * installed pack through the shared Rust core, not only the active one.
 */
@RunWith(AndroidJUnit4::class)
class CrossPackSearchTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val assets = InstrumentationRegistry.getInstrumentation().context.assets
    private lateinit var dataDir: File

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "cross-pack-${System.nanoTime()}")
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
    }

    @Test
    fun anArticleOfAnInactivePackIsFoundOpenedAndDrawn(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            for (name in listOf("android-sample.wpack", IMAGE_VOLUME_FIXTURE, IMAGE_PACK_FIXTURE)) {
                assets.open(name).use { input -> library.importPack(input) { true } }
            }
            val names = library.listPacks().associate { it.digest to it.packId }

            val hit = library.search("triangle").single()
            assertEquals("Right triangle", hit.title)
            assertEquals("android-images", names[hit.pack])
            assertEquals("In android-images", offlineResultSource(names.getValue(hit.pack)))
            // The other pack's articles are found too.
            assertEquals("android-sample", names[library.search("gravity").single().pack])

            val page = library.openPage(hit.project, hit.pageId.toLong())
            assertNotNull(page)
            page!!
            assertEquals("Right triangle", page.title)
            val red = page.images.getValue("Red_square.png")
            val image = withContext(Dispatchers.IO) { library.readImageBlocking(red) }!!
            assertEquals("image/png", image.mime)
            assertArrayEquals(
                byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte()),
                image.bytes.copyOf(4),
            )
        }
    }
}
