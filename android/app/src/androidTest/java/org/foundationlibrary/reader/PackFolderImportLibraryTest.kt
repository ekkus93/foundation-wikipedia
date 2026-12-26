package org.foundationlibrary.reader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayInputStream
import java.io.File
import kotlinx.coroutines.flow.first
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
    private val holding get() = File(dataDir.parentFile, "${dataDir.name}-holding")

    @Before
    fun setUp() {
        dataDir = File(context.filesDir, "folder-import-${System.nanoTime()}")
    }

    @After
    fun tearDown() {
        dataDir.deleteRecursively()
        holding.deleteRecursively()
    }

    private fun asset(name: String) = FolderPackFile(name) { assets.open(name) }

    @Test
    fun aFolderInstallsEachVerifiedPackAndReportsTheRest(): Unit = runBlocking {
        val damaged = assets.open("android-sample.wpack").use { it.readBytes() }
        damaged[damaged.size / 2] = (damaged[damaged.size / 2].toInt() xor 0x55).toByte()
        val files = listOf(
            asset("android-images.wpack"),
            FolderPackFile("damaged.wpack") { ByteArrayInputStream(damaged) },
            asset("android-sample.wpack"),
            FolderPackFile("copy-of-sample.wpack") { assets.open("android-sample.wpack") },
            FolderPackFile("gone.wpack") { null },
        )
        RustOfflineLibrary.open(dataDir).use { library ->
            val progress = mutableListOf<String>()
            val results = importPackFolder(
                library,
                files,
                holding = holding,
                onProgress = { done, total, name -> progress += "${done + 1}/$total $name" },
                report = { throw AssertionError("unexpected error", it) },
            )
            assertEquals(files.map { it.name }, results.map { it.first })
            assertEquals(
                listOf(
                    "1/5 android-images.wpack",
                    "2/5 damaged.wpack",
                    "3/5 android-sample.wpack",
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
            // Both are found by search at once; the images pack lists its
            // image volume, which the folder did not hold, as missing.
            val images = installed.single { it.packId == "android-images" }
            assertEquals(
                listOf("enwiki/images/android-images"),
                images.volumes.filter { it.status != uniffi.wiki_ffi.VolumeStatus.PRESENT }
                    .map { it.lineage },
            )
            assertTrue(!images.imagesComplete)
            // Every copy in the holding area is gone once the run ends.
            assertTrue(!holding.exists())
        }
    }

    /**
     * REM-004.5 through the folder import itself: two custom builds of one
     * lineage (versions 1 and 2) install side by side, since a custom build
     * never replaces another; the newer revision is read; a damaged copy is
     * refused and changes nothing; running the folder again installs
     * nothing; and the state survives reopening the library. Removing the
     * newer build falls back to the earlier one.
     */
    @Test
    fun twoCustomBuildsOfOneLineageInstallSideBySideFromAFolder(): Unit = runBlocking {
        val damaged = assets.open("android-sample-v2.wpack").use { it.readBytes() }
        damaged[damaged.size / 2] = (damaged[damaged.size / 2].toInt() xor 0x55).toByte()
        val files = listOf(
            asset("android-sample.wpack"),
            FolderPackFile("damaged-v2.wpack") { ByteArrayInputStream(damaged) },
            asset("android-sample-v2.wpack"),
        )
        val fail = { error: Throwable -> throw AssertionError("unexpected error", error) }
        RustOfflineLibrary.open(dataDir).use { library ->
            val outcomes = importPackFolder(library, files, holding = holding, report = fail)
                .map { it.second }
            assertEquals(FolderImportOutcome.Installed("android-sample"), outcomes[0])
            assertTrue(outcomes[1].toString(), outcomes[1] is FolderImportOutcome.Failed)
            assertEquals(FolderImportOutcome.Installed("android-sample"), outcomes[2])
            val packs = library.listPacks()
            assertEquals(listOf(1uL, 2uL), packs.map { it.version }.sorted())
            assertEquals(setOf("enwiki/android-sample"), packs.map { it.lineage }.toSet())
            assertTrue(packs.all { it.trust == uniffi.wiki_ffi.PackTrust.CUSTOM_INTEGRITY_VERIFIED })
            assertEquals(8001uL, library.openPage("enwiki", 1)!!.revisionId)

            val again = importPackFolder(library, files, holding = holding, report = fail)
                .map { it.second }
            assertEquals(FolderImportOutcome.AlreadyInstalled, again[0])
            assertEquals(FolderImportOutcome.AlreadyInstalled, again[2])
            assertEquals(packs.map { it.digest }.toSet(), library.listPacks().map { it.digest }.toSet())
        }
        RustOfflineLibrary.open(dataDir).use { library ->
            val packs = library.listPacks()
            assertEquals(listOf(1uL, 2uL), packs.map { it.version }.sorted())
            assertEquals(8001uL, library.openPage("enwiki", 1)!!.revisionId)
            library.removePack(packs.single { it.version == 2uL }.digest)
            assertEquals(listOf(1uL), library.listPacks().map { it.version })
            assertEquals(7001uL, library.openPage("enwiki", 1)!!.revisionId)
        }
        assertTrue(!holding.exists())
    }

    /**
     * The run belongs to the process, not the screen, and is handed to
     * WorkManager: it goes on when the user switches apps, and once it has
     * finished nothing is owed any more.
     */
    @Test
    fun aProcessWideRunInstallsTheFolderAndLeavesNothingOwed(): Unit = runBlocking {
        val files = listOf(asset("android-sample.wpack"), asset("android-images.wpack"))
        RustOfflineLibrary.open(dataDir).use { library ->
            val before = FolderImportRun.state.value.finished
            // A tree the app holds no grant for: the run goes on without
            // keeping a permission.
            val tree = android.net.Uri.parse("content://org.foundationlibrary.test/tree/none")
            withLibrary(library) {
                assertTrue(FolderImportRun.start(context, library, tree, files))
                assertTrue(FolderImportRun.state.value.running)
                assertEquals(false, FolderImportRun.start(context, library, tree, files))
                val done = kotlinx.coroutines.withTimeout(120_000) {
                    FolderImportRun.state.first { !it.running }
                }
                assertEquals(before + 1, done.finished)
                assertTrue(done.message!!, done.message!!.startsWith("Installed 2 packs."))
            }
            assertEquals(2, library.listPacks().size)
            assertEquals(null, PendingImport.read(context))
        }
    }

    /**
     * MOBPACK-002, found on the A54 2026-12-11: the low-memory killer closed
     * the app mid-import and nothing resumed it. An import still owed when
     * a new process starts is run again from the recorded folder, skipping
     * what is installed, with no one reopening the screen.
     */
    @Test
    fun anImportOwedFromAKilledProcessResumesFromItsFolder(): Unit = runBlocking {
        val folder = File(context.cacheDir, "owed-${System.nanoTime()}").apply { mkdirs() }
        try {
            for (name in listOf("android-sample.wpack", "android-images.wpack")) {
                assets.open(name).use { input ->
                    File(folder, name).outputStream().use { input.copyTo(it) }
                }
            }
            RustOfflineLibrary.open(dataDir).use { library ->
                // As left by a killed process: one pack installed, the
                // import recorded as owed, nothing running here.
                library.installPack(File(folder, "android-sample.wpack"), acceptCustomPack = true)
                PendingImport.write(
                    context,
                    PendingImport(
                        android.net.Uri.fromFile(folder),
                        listOf("android-images.wpack", "android-sample.wpack"),
                    ),
                )
                val before = FolderImportRun.state.value.finished
                withLibrary(library) {
                    FolderImportRun.enqueue(context)
                    kotlinx.coroutines.withTimeout(120_000) {
                        FolderImportRun.state.first { it.finished > before }
                    }
                }
                assertEquals(
                    setOf("android-images", "android-sample"),
                    library.listPacks().map { it.packId }.toSet(),
                )
                assertTrue(
                    FolderImportRun.state.value.message!!,
                    FolderImportRun.state.value.message!!.contains("1 was already installed."),
                )
                assertEquals(null, PendingImport.read(context))
            }
        } finally {
            folder.deleteRecursively()
        }
    }

    /**
     * Stopped by the system (not by the person): the run says it is not
     * finished and the import stays owed, to be run again.
     */
    @Test
    fun aSystemStopLeavesTheImportOwed(): Unit = runBlocking {
        val folder = File(context.cacheDir, "stopped-${System.nanoTime()}").apply { mkdirs() }
        try {
            val names = listOf("android-sample.wpack", "android-images.wpack")
            for (name in names) {
                assets.open(name).use { input ->
                    File(folder, name).outputStream().use { input.copyTo(it) }
                }
            }
            val pending = PendingImport(android.net.Uri.fromFile(folder), names)
            PendingImport.write(context, pending)
            RustOfflineLibrary.open(dataDir).use { library ->
                var installing = 0
                val finished = FolderImportRun.run(
                    context,
                    library,
                    pending,
                    systemStopped = { installing >= 1 },
                    onProgress = { installing++ },
                )
                assertEquals(false, finished)
                assertEquals(pending, PendingImport.read(context))
                assertEquals(1, library.listPacks().size)
            }
        } finally {
            PendingImport.clear(context)
            folder.deleteRecursively()
        }
    }

    /** The library the worker opens is the one under test. */
    private suspend fun withLibrary(library: RustOfflineLibrary, block: suspend () -> Unit) {
        OfflineLibraryHolder.useForTest(library)
        try {
            block()
        } finally {
            OfflineLibraryHolder.useForTest(null)
        }
    }

    @Test
    fun aStopIsHonouredBetweenPacks(): Unit = runBlocking {
        val files = listOf(asset("android-sample.wpack"), asset("android-images.wpack"))
        RustOfflineLibrary.open(dataDir).use { library ->
            var stop = false
            val results = importPackFolder(
                library,
                files,
                holding = holding,
                onProgress = { _, _, _ -> stop = true },
                shouldStop = { stop },
            )
            assertEquals(listOf("android-sample.wpack"), results.map { it.first })
            assertEquals(1, library.listPacks().size)
            // A pack the copier fetched ahead is not left behind.
            assertTrue(!holding.exists())
            assertTrue(
                folderImportSummary(context.resources, results, files.size).contains("Stopped; 1 pack was not tried."),
            )
        }
    }
}
