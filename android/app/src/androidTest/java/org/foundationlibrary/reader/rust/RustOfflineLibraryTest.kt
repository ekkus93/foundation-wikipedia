package org.foundationlibrary.reader.rust

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.foundationlibrary.reader.packErrorMessage
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.PackReview

/**
 * MOB-001 acceptance on device/emulator: Android installs a pack, then searches
 * and opens articles through the shared Rust core via UniFFI.
 */
@RunWith(AndroidJUnit4::class)
class RustOfflineLibraryTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private lateinit var dataDir: File
    private lateinit var pack: File

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "library-test-${System.nanoTime()}")
        pack = File(context.cacheDir, "android-sample-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-sample.wpack").use { input ->
                pack.outputStream().use { input.copyTo(it) }
            }
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
        pack.delete()
    }

    @Test
    fun installsSearchesAndOpensThroughSharedRust(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            assertTrue(library.listPacks().isEmpty())
            assertThrows(LibraryException.ConfirmationRequired::class.java) {
                runBlocking { library.installPack(pack, acceptCustomPack = false) }
            }
            val installed = library.installPack(pack, acceptCustomPack = true)
            assertEquals("android-sample", installed.packId)
            assertEquals("Custom — integrity verified", installed.trustLabel)
            assertEquals(uniffi.wiki_ffi.PackTrust.CUSTOM_INTEGRITY_VERIFIED, installed.trust)
            assertEquals(2UL, installed.articles)

            val hits = library.search("gravity")
            assertEquals(listOf("Tide"), hits.map { it.title })
            val page = library.openPage("enwiki", 1)!!
            assertEquals("Moon", page.title)
            assertTrue(page.html.contains("orbits the Earth"))
            assertNull(library.openPage("enwiki", 99))
            assertThrows(LibraryException.InvalidInput::class.java) {
                runBlocking { library.search("   ") }
            }
        }
        // Reopening (as after a process restart) finds the installed pack.
        RustOfflineLibrary.open(dataDir).use { reopened ->
            assertEquals(listOf("android-sample"), reopened.listPacks().map { it.packId })
            assertEquals(2, reopened.search("moon").size)
        }
    }

    @Test
    fun blockingRustCallsAreRefusedOnTheMainThread() {
        var error: Throwable? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            error = runCatching { requireOffMainThread() }.exceptionOrNull()
        }
        assertTrue(error is IllegalStateException)
        requireOffMainThread()
    }

    private fun packBytes(): ByteArray = pack.readBytes()

    @Test
    fun importsFromAStreamOnlyAfterReviewApproval(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            val reviews = mutableListOf<PackReview>()
            assertThrows(LibraryException.ConfirmationRequired::class.java) {
                runBlocking {
                    library.importPack(packBytes().inputStream()) { review ->
                        reviews += review
                        false
                    }
                }
            }
            assertEquals("Custom — integrity verified", reviews.single().trustLabel)
            assertEquals(uniffi.wiki_ffi.PackTrust.CUSTOM_INTEGRITY_VERIFIED, reviews.single().trust)
            assertEquals(2UL, reviews.single().articles)
            assertTrue(library.listPacks().isEmpty())

            val installed = library.importPack(packBytes().inputStream()) { true }
            assertEquals("android-sample", installed.packId)
            assertThrows(LibraryException.AlreadyInstalled::class.java) {
                runBlocking { library.importPack(packBytes().inputStream()) { true } }
            }
            assertEquals(1, library.listPacks().size)
        }
    }

    @Test
    fun tamperedStreamsAreRefusedAndLeaveNothing(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            // A flipped content byte: the header is intact, so the pack may
            // be reviewed (ADR 0012) before its content fails its digest.
            // Header damage is refused before any review (hostile_packs.rs).
            val tampered = packBytes()
            tampered[tampered.size / 2] = (tampered[tampered.size / 2].toInt() xor 1).toByte()
            val error = runCatching {
                library.importPack(tampered.inputStream()) { true }
            }.exceptionOrNull()
            assertTrue(error.toString(), error is LibraryException.VerificationFailed)
            assertTrue(library.listPacks().isEmpty())
            val text = packErrorMessage(error!!)
            assertTrue(text.contains("failed verification"))
            assertFalse(text.contains("Verified publisher"))
        }
    }

    /**
     * ADR 0012 on a device: an article pack's figures are read from the
     * image volume it names; the volume cannot be removed while the pack
     * uses it, and both go when removed in order.
     */
    @Test
    fun articlePacksReadImagesFromTheirVolumeWhichStaysWhileInUse(): Unit = runBlocking {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        RustOfflineLibrary.open(dataDir).use { library ->
            for (name in listOf("android-images-volume.wpack", "android-images.wpack")) {
                assets.open(name).use { input -> library.importPack(input) { true } }
            }
            val packs = library.listPacks()
            val article = packs.single { it.kind == uniffi.wiki_ffi.PackKind.ARTICLES }
            val volume = packs.single { it.kind == uniffi.wiki_ffi.PackKind.IMAGES }
            assertTrue(article.imagesComplete)
            assertTrue(article.volumes.all { it.status == uniffi.wiki_ffi.VolumeStatus.PRESENT })
            val images = library.openPage("enwiki", 3)!!.images
            assertEquals(2, images.size)
            for (digest in images.values) {
                assertTrue(library.readImageBlocking(digest)!!.bytes.isNotEmpty())
            }
            assertThrows(LibraryException.ImagesInUse::class.java) {
                runBlocking { library.removePack(volume.digest) }
            }
            library.removePack(article.digest)
            library.removePack(volume.digest)
            assertTrue(library.listPacks().isEmpty())
        }
    }
}
