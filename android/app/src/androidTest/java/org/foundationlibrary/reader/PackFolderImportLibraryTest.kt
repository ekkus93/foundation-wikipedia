package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayInputStream
import java.io.File
import kotlinx.coroutines.runBlocking
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/**
 * MOBPACK-002 folder import on a device: every verified pack of a folder is
 * installed through the shared Rust core, a damaged file is refused without
 * stopping the rest, and an installed pack is not installed again.
 */
@RunWith(AndroidJUnit4::class)
class PackFolderImportLibraryTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val assets = InstrumentationRegistry.getInstrumentation().context.assets
    private lateinit var dataDir: File

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "folder-import-${System.nanoTime()}")
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
    }

    private fun asset(name: String) = FolderPackFile(name) { assets.open(name) }

    @Test
    fun aFolderInstallsEachVerifiedPackAndReportsTheRest(): Unit = runBlocking {
        val damaged = assets.open("android-sample-v2.wpack").use { it.readBytes() }
        damaged[damaged.size / 2] = (damaged[damaged.size / 2].toInt() xor 0x55).toByte()
        val files = listOf(
            asset("android-images-v2.wpack"),
            FolderPackFile("damaged.wpack") { ByteArrayInputStream(damaged) },
            asset("android-sample-v2.wpack"),
            FolderPackFile("copy-of-sample.wpack") { assets.open("android-sample-v2.wpack") },
            FolderPackFile("gone.wpack") { null },
        )
        RustOfflineLibrary.open(dataDir).use { library ->
            val progress = mutableListOf<String>()
            val results = importPackFolder(
                library,
                files,
                onProgress = { done, total, name -> progress += "${done + 1}/$total $name" },
                report = { throw AssertionError("unexpected error", it) },
            )
            assertEquals(files.map { it.name }, results.map { it.first })
            assertEquals(
                listOf(
                    "1/5 android-images-v2.wpack",
                    "2/5 damaged.wpack",
                    "3/5 android-sample-v2.wpack",
                    "4/5 copy-of-sample.wpack",
                    "5/5 gone.wpack",
                ),
                progress,
            )
            val outcomes = results.map { it.second }
            assertTrue(outcomes[0].toString(), outcomes[0] is FolderImportOutcome.Installed)
            assertEquals(
                FolderImportOutcome.Failed(
                    "This pack failed verification: it is damaged or was modified. Nothing was installed.",
                ),
                outcomes[1],
            )
            assertEquals(FolderImportOutcome.Installed("android-sample"), outcomes[2])
            assertEquals(FolderImportOutcome.AlreadyInstalled, outcomes[3])
            assertEquals(
                FolderImportOutcome.Failed("The selected file could not be read."),
                outcomes[4],
            )
            val installed = library.listPacks()
            assertEquals(2, installed.size)
            assertTrue(installed.all { it.trust == uniffi.wiki_ffi.PackTrust.CUSTOM_INTEGRITY_VERIFIED })
            // Installed, not activated: the person chooses which to read.
            assertTrue(installed.none { it.active })
        }
    }

    @Test
    fun aStopIsHonouredBetweenPacks(): Unit = runBlocking {
        val files = listOf(asset("android-sample-v2.wpack"), asset("android-images-v2.wpack"))
        RustOfflineLibrary.open(dataDir).use { library ->
            var stop = false
            val results = importPackFolder(
                library,
                files,
                onProgress = { _, _, _ -> stop = true },
                shouldStop = { stop },
            )
            assertEquals(listOf("android-sample-v2.wpack"), results.map { it.first })
            assertEquals(1, library.listPacks().size)
            assertTrue(
                folderImportSummary(results, files.size).contains("Stopped; 1 pack was not tried."),
            )
        }
    }
}
