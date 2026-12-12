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
            .open("android-sample-v2.wpack").use { input ->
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
            assertNull(library.activeSnapshot())
            assertThrows(LibraryException.ConfirmationRequired::class.java) {
                runBlocking { library.installPack(pack, acceptCustomPack = false) }
            }
            val installed = library.installPack(pack, acceptCustomPack = true)
            assertEquals("android-sample", installed.snapshotId)
            assertEquals("Custom — integrity verified", installed.trustLabel)
            assertEquals(uniffi.wiki_ffi.PackTrust.CUSTOM_INTEGRITY_VERIFIED, installed.trust)
            assertEquals(2UL, installed.articles)

            library.activate(installed.snapshotId)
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
        // Reopening (as after a process restart) finds the active snapshot.
        RustOfflineLibrary.open(dataDir).use { reopened ->
            assertEquals("android-sample", reopened.activeSnapshot())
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
            assertEquals("android-sample", installed.snapshotId)
            assertThrows(LibraryException.AlreadyInstalled::class.java) {
                runBlocking { library.importPack(packBytes().inputStream()) { true } }
            }
            assertEquals(1, library.listPacks().size)
        }
    }

    @Test
    fun tamperedStreamsAreRejectedBeforeReview(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            val tampered = packBytes()
            tampered[tampered.size / 2] = (tampered[tampered.size / 2].toInt() xor 1).toByte()
            var reviewed = false
            val error = runCatching {
                library.importPack(tampered.inputStream()) { reviewed = true; true }
            }.exceptionOrNull()
            assertTrue(error is LibraryException.VerificationFailed)
            assertFalse(reviewed)
            assertTrue(library.listPacks().isEmpty())
            val text = packErrorMessage(error!!)
            assertTrue(text.contains("failed verification"))
            assertFalse(text.contains("Verified publisher"))
        }
    }

    @Test
    fun onlyInactivePacksCanBeRemoved(): Unit = runBlocking {
        RustOfflineLibrary.open(dataDir).use { library ->
            library.importPack(packBytes().inputStream()) { true }
            library.activate("android-sample")
            assertTrue(library.listPacks().single().active)
            assertThrows(LibraryException.SnapshotActive::class.java) {
                runBlocking { library.removePack("android-sample") }
            }
            assertEquals(
                "This pack is in use. Activate another pack before removing it.",
                packErrorMessage(LibraryException.SnapshotActive()),
            )
            assertEquals("android-sample", library.activeSnapshot())
        }
    }

    /**
     * MOBPACK-002 on a device: a pack's images go into the library's one
     * shared directory (taking the cross-process media lease in app storage),
     * the snapshot keeps only its index, the images read back verified, and
     * removing the pack deletes the images no other pack lists.
     */
    @Test
    fun packImagesLiveInOneSharedDirectoryAndGoWithTheirLastPack(): Unit = runBlocking {
        val images = File(context.cacheDir, "android-images-v2.wpack")
        InstrumentationRegistry.getInstrumentation().context.assets
            .open("android-images-v2.wpack").use { input ->
                images.outputStream().use { input.copyTo(it) }
            }
        try {
            RustOfflineLibrary.open(dataDir).use { library ->
                library.installPack(pack, acceptCustomPack = true)
                library.installPack(images, acceptCustomPack = true)
                // Fanned out by the digest's first two hex digits (MOBPACK-002).
                val shared = File(dataDir, "shared-images")
                fun sharedDigests() = shared.listFiles()!!
                    .filter { it.isDirectory }
                    .flatMap { it.list()!!.toList() }
                    .sorted()
                val digests = sharedDigests()
                assertEquals(2, digests.size)
                assertEquals(
                    listOf("index.json"),
                    File(dataDir, "snapshots/android-images/media").list()!!.toList(),
                )
                library.activate("android-images")
                for (digest in digests) {
                    assertTrue(library.readImageBlocking(digest)!!.bytes.isNotEmpty())
                }
                library.activate("android-sample")
                library.removePack("android-images")
                assertEquals(emptyList<String>(), sharedDigests())
                assertEquals("android-sample", library.activeSnapshot())
            }
        } finally {
            images.delete()
        }
    }
}
