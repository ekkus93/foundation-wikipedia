package org.foundationlibrary.reader

import android.content.Context
import android.content.res.Resources
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/** A `.wpack` file found in a chosen folder; [size] as the folder lists it. */
class FolderPackFile(val name: String, val size: Long? = null, val open: () -> InputStream?)

/**
 * What a folder import needs of the offline library, so its handling of
 * interruptions is testable on the JVM.
 */
interface PackInstaller {
    val dataDir: File
    val holdingDir: File

    /** [RustOfflineLibrary.batch]: no search merge while [block] installs. */
    suspend fun <T> batch(block: suspend () -> T): T

    /** [RustOfflineLibrary.finishSearch]: the merge a batch leaves. */
    suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean
    suspend fun packIsInstalled(input: InputStream): Boolean

    /** The packs installed now, to tell an update from a new pack. */
    suspend fun installedPacks(): List<LibraryPack> = emptyList()

    /** [RustOfflineLibrary.importPackFile]; returns the installed pack's ID. */
    suspend fun installCopy(file: File, approve: suspend (PackReview) -> Boolean): String
}

fun RustOfflineLibrary.asInstaller(): PackInstaller {
    val library = this
    return object : PackInstaller {
        override val dataDir get() = library.dataDir
        override val holdingDir get() = library.holdingDir
        override suspend fun <T> batch(block: suspend () -> T) = library.batch(block)
        override suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit) =
            library.finishSearch(stop, onStep)
        override suspend fun packIsInstalled(input: InputStream) = library.packIsInstalled(input)
        override suspend fun installedPacks() = library.listPacks()
        override suspend fun installCopy(file: File, approve: suspend (PackReview) -> Boolean) =
            library.importPackFile(file, approve = approve).packId
    }
}

/** [importPackFolder] into [library]. */
suspend fun importPackFolder(
    library: RustOfflineLibrary,
    files: List<FolderPackFile>,
    holding: File,
    onProgress: (done: Int, total: Int, name: String) -> Unit = { _, _, _ -> },
    shouldStop: () -> Boolean = { false },
    report: (Throwable) -> Unit = ::logUnexpectedPackError,
): List<Pair<String, FolderImportOutcome>> =
    importPackFolder(library.asInstaller(), files, holding, onProgress, shouldStop, report)

/** What became of one file of a folder import. */
sealed class FolderImportOutcome {
    /** [updated]: it replaced an installed version of the same pack. */
    data class Installed(val snapshotId: String, val updated: Boolean = false) :
        FolderImportOutcome()
    object AlreadyInstalled : FolderImportOutcome()
    data class Failed(val message: String) : FolderImportOutcome()
}

/**
 * The `.wpack` names among [names], in the order a person reads them:
 * runs of digits compare as numbers, so `pack-2` comes before `pack-10`.
 */
fun packFileNames(names: List<String>): List<String> =
    names.filter { it.endsWith(".wpack", ignoreCase = true) && !it.startsWith(".") }
        .distinct()
        .sortedWith(::compareNaturally)

private fun compareNaturally(a: String, b: String): Int {
    val parts = Regex("\\d+|\\D+")
    val left = parts.findAll(a.lowercase()).map { it.value }.toList()
    val right = parts.findAll(b.lowercase()).map { it.value }.toList()
    for (i in 0 until minOf(left.size, right.size)) {
        val x = left[i]
        val y = right[i]
        val order = if (x[0].isDigit() && y[0].isDigit()) {
            val trimmedX = x.trimStart('0')
            val trimmedY = y.trimStart('0')
            if (trimmedX.length != trimmedY.length) {
                trimmedX.length - trimmedY.length
            } else {
                trimmedX.compareTo(trimmedY).takeIf { it != 0 } ?: (x.length - y.length)
            }
        } else {
            x.compareTo(y)
        }
        if (order != 0) return order
    }
    return (left.size - right.size).takeIf { it != 0 } ?: a.compareTo(b)
}

/** The chosen folder cannot be listed: its card, provider or permission is gone. */
class FolderUnavailableException(cause: Throwable? = null) :
    java.io.IOException("the folder cannot be read", cause)

/** A document provider ended a file before the length it lists. */
class IncompleteFileException : java.io.IOException("the file ended early")

/** Counts what was read, to tell a damaged file from one read in part. */
internal class CountingInputStream(input: InputStream) : java.io.FilterInputStream(input) {
    private var count = 0L
    private var ended = false

    override fun read(): Int = super.read().also { if (it < 0) ended = true else count++ }

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int =
        super.read(buffer, offset, length).also { if (it < 0) ended = true else count += it }

    fun endedBefore(size: Long?): Boolean = ended && size != null && count < size
}

/**
 * Runs [use] on [input]. A pack refused as damaged after the stream ended
 * short of its listed [size] is reported as read in part instead.
 */
internal inline fun <T> readingWholeFile(
    input: InputStream,
    size: Long?,
    use: (InputStream) -> T,
): T {
    val counting = CountingInputStream(input)
    return try {
        use(counting)
    } catch (error: LibraryException.VerificationFailed) {
        if (counting.endedBefore(size)) throw IncompleteFileException()
        throw error
    }
}

/**
 * The `.wpack` files directly inside a folder chosen with the system's
 * folder picker (`OpenDocumentTree`), or a `file:` directory, in
 * [packFileNames] order.
 */
suspend fun listFolderPacks(context: Context, tree: Uri): List<FolderPackFile> =
    withContext(Dispatchers.IO) {
        try {
            if (tree.scheme == "file") {
                listDirectory(File(tree.path ?: throw FolderUnavailableException()))
            } else {
                listTree(context, tree)
            }
        } catch (error: FolderUnavailableException) {
            throw error
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            // A revoked permission, a removed card or a provider that has
            // gone, each with its own exception.
            throw FolderUnavailableException(error)
        }
    }

/** A plain directory (app-private, or a test's). */
private fun listDirectory(dir: File): List<FolderPackFile> {
    val names = dir.list() ?: throw FolderUnavailableException()
    return packFileNames(names.toList()).map { name ->
        val file = File(dir, name)
        FolderPackFile(name, file.length()) { file.inputStream() }
    }
}

private fun listTree(context: Context, tree: Uri): List<FolderPackFile> {
    val resolver = context.contentResolver
    val children = DocumentsContract.buildChildDocumentsUriUsingTree(
        tree,
        DocumentsContract.getTreeDocumentId(tree),
    )
    val found = mutableMapOf<String, Pair<String, Long?>>()
    val cursor = resolver.query(
        children,
        arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
        ),
        null,
        null,
        null,
    ) ?: throw FolderUnavailableException()
    cursor.use {
        while (cursor.moveToNext()) {
            val id = cursor.getString(0) ?: continue
            val name = cursor.getString(1) ?: continue
            if (cursor.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) continue
            val size = if (cursor.isNull(3)) null else cursor.getLong(3)
            found.putIfAbsent(name, id to size)
        }
    }
    return packFileNames(found.keys.toList()).map { name ->
        val (id, size) = found.getValue(name)
        val document = DocumentsContract.buildDocumentUriUsingTree(tree, id)
        FolderPackFile(name, size) { resolver.openInputStream(document) }
    }
}

/** Packs the copier may hold ahead of the one being installed. */
private const val PACKS_COPIED_AHEAD = 3

/** Space the copier leaves free on the holding area's disk. */
internal const val HOLDING_FREE_MARGIN_BYTES = 1L shl 30

/** One file handed from the copier to the installer, in folder order. */
private class Copied(
    val name: String,
    val file: File?,
    val outcome: FolderImportOutcome?,
    /** The copy is shorter than the folder lists the file. */
    val short: Boolean = false,
)

/**
 * Install each of [files] (MOBPACK-002, folder import). The person
 * confirmed the folder once, so a pack is installed without its own dialog,
 * but only when Rust verified it: a custom pack's integrity, or an official
 * pack's publisher signature. Anything else is refused, as the single-file
 * dialog would refuse it.
 *
 * Two stages run at once: a copier copies each file into the private
 * [holding] directory (at most [PACKS_COPIED_AHEAD] ahead, leaving
 * [HOLDING_FREE_MARGIN_BYTES] free), while the installer verifies and
 * installs the copies one at a time, in folder order, moving each verified
 * copy into the library (a refused copy is deleted). A pack the copier sees is installed is not
 * copied. One file's failure, in either stage, does not stop the rest.
 * [shouldStop] is checked between files; [holding] is emptied at the start
 * and the end. The whole run is one [PackInstaller.batch].
 */
suspend fun importPackFolder(
    library: PackInstaller,
    files: List<FolderPackFile>,
    holding: File,
    onProgress: (done: Int, total: Int, name: String) -> Unit = { _, _, _ -> },
    shouldStop: () -> Boolean = { false },
    report: (Throwable) -> Unit = ::logUnexpectedPackError,
): List<Pair<String, FolderImportOutcome>> = library.batch {
    installFolder(library, files, holding, onProgress, shouldStop, report)
}

private suspend fun installFolder(
    library: PackInstaller,
    files: List<FolderPackFile>,
    holding: File,
    onProgress: (done: Int, total: Int, name: String) -> Unit,
    shouldStop: () -> Boolean,
    report: (Throwable) -> Unit,
): List<Pair<String, FolderImportOutcome>> = coroutineScope {
    withContext(Dispatchers.IO) {
        holding.deleteRecursively()
        if (!holding.mkdirs() && !holding.isDirectory) {
            throw java.io.IOException("cannot create the holding directory")
        }
    }
    val queue = Channel<Copied>(PACKS_COPIED_AHEAD)
    val copier = launch(Dispatchers.IO) {
        try {
            for ((index, file) in files.withIndex()) {
                if (shouldStop()) break
                queue.send(copyIntoHolding(library, file, index, holding, report))
            }
        } finally {
            queue.close()
        }
    }
    val results = mutableListOf<Pair<String, FolderImportOutcome>>()
    try {
        val before = library.installedPacks()
        for (copied in queue) {
            if (shouldStop()) {
                copied.file?.delete()
                break
            }
            onProgress(results.size, files.size, copied.name)
            val outcome = copied.outcome ?: try {
                var updated = false
                val installed = library.installCopy(copied.file!!) { review ->
                    updated = replacesInstalled(review, before)
                    review.trust == PackTrust.CUSTOM_INTEGRITY_VERIFIED ||
                        review.trust == PackTrust.VERIFIED_PUBLISHER
                }
                FolderImportOutcome.Installed(installed, updated)
            } catch (error: kotlinx.coroutines.CancellationException) {
                // Stopped, not failed: the pack is tried again on resume.
                throw error
            } catch (error: LibraryException.AlreadyInstalled) {
                FolderImportOutcome.AlreadyInstalled
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                val cause = if (copied.short && error is LibraryException.VerificationFailed) {
                    IncompleteFileException()
                } else {
                    error
                }
                FolderImportOutcome.Failed(packErrorMessage(cause, report))
            } finally {
                withContext(Dispatchers.IO) { copied.file?.delete() }
            }
            results += copied.name to outcome
        }
    } finally {
        copier.cancel()
        withContext(NonCancellable + Dispatchers.IO) {
            copier.join()
            holding.deleteRecursively()
        }
    }
    results
}

/** The copier's stage for one file: skip it, copy it, or say why not. */
private suspend fun copyIntoHolding(
    library: PackInstaller,
    file: FolderPackFile,
    index: Int,
    holding: File,
    report: (Throwable) -> Unit,
): Copied {
    val failed = { error: Exception ->
        Copied(file.name, null, FolderImportOutcome.Failed(packErrorMessage(error, report)))
    }
    return try {
        val installed = file.open()?.use { input ->
            readingWholeFile(input, file.size) { library.packIsInstalled(it) }
        } ?: throw java.io.IOException("unreadable document")
        if (installed) return Copied(file.name, null, FolderImportOutcome.AlreadyInstalled)
        val target = File(holding, "pack-$index.wpack")
        val partial = File(holding, "pack-$index.part")
        var short = false
        try {
            val copied = file.open()?.use { input ->
                partial.outputStream().use { output -> copyLeavingSpace(input, output, holding) }
            } ?: throw java.io.IOException("unreadable document")
            short = file.size != null && copied < file.size
            if (copied <= 0 && short) throw IncompleteFileException()
            if (copied <= 0 || !partial.renameTo(target)) {
                throw java.io.IOException("the copy into the holding area failed")
            }
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            partial.delete()
            target.delete()
            throw error
        }
        Copied(file.name, target, null, short)
    } catch (error: kotlinx.coroutines.CancellationException) {
        throw error
    } catch (error: LibraryException.AlreadyInstalled) {
        Copied(file.name, null, FolderImportOutcome.AlreadyInstalled)
    } catch (error: Exception) {
        error.rethrowIfCancelled()
        failed(error)
    }
}

/** Copy [input] to [output], refusing to fill the holding area's disk. */
private fun copyLeavingSpace(input: InputStream, output: java.io.OutputStream, holding: File): Long {
    val buffer = ByteArray(1 shl 20)
    var total = 0L
    var sinceCheck = 0L
    while (true) {
        val count = input.read(buffer)
        if (count < 0) break
        output.write(buffer, 0, count)
        total += count
        sinceCheck += count
        if (sinceCheck >= 64L shl 20) {
            sinceCheck = 0
            if (holding.usableSpace < HOLDING_FREE_MARGIN_BYTES) throw HoldingAreaFull()
        }
    }
    if (holding.usableSpace < HOLDING_FREE_MARGIN_BYTES) throw HoldingAreaFull()
    return total
}

/** The holding area's disk is nearly full; the pack was not copied. */
class HoldingAreaFull : java.io.IOException("not enough free space to copy this pack")

/** Said only once the merge after the batch has finished (REM-021.6). */
internal const val NOW_SEARCHABLE_LINE = "Their articles are now in offline search."

/**
 * Whether installing [review] retires one of [installed], as the store does:
 * an official pack replaces older versions of its family, a custom pack
 * replaces nothing.
 */
internal fun replacesInstalled(review: PackReview, installed: List<LibraryPack>): Boolean =
    review.trust == PackTrust.VERIFIED_PUBLISHER && installed.any {
        it.trust == PackTrust.VERIFIED_PUBLISHER && it.kind == review.kind &&
            it.project == review.project && it.lineage == review.lineage &&
            it.version < review.version
    }

/** One message for a finished (or stopped) folder import. */
fun folderImportSummary(
    resources: Resources,
    results: List<Pair<String, FolderImportOutcome>>,
    total: Int,
): String {
    val outcomes = results.mapNotNull { it.second as? FolderImportOutcome.Installed }
    val updated = outcomes.count { it.updated }
    val installed = outcomes.size - updated
    val already = results.count { it.second == FolderImportOutcome.AlreadyInstalled }
    val failed = results.filter { it.second is FolderImportOutcome.Failed }
    val lines = mutableListOf<String>()
    if (installed > 0) {
        lines += resources.getQuantityString(R.plurals.import_installed, installed, installed)
    }
    if (updated > 0) {
        lines += resources.getQuantityString(R.plurals.import_updated, updated, updated)
    }
    if (outcomes.isEmpty()) lines += "No packs were installed."
    if (already > 0) {
        lines += if (already == 1) "1 was already installed." else "$already were already installed."
    }
    if (failed.isNotEmpty()) {
        lines += if (failed.size == 1) "1 could not be installed:" else "${failed.size} could not be installed:"
        for ((name, outcome) in failed) {
            lines += "$name: ${(outcome as FolderImportOutcome.Failed).message}"
        }
    }
    if (results.size < total) {
        val left = total - results.size
        lines += if (left == 1) "Stopped; 1 pack was not tried." else "Stopped; $left packs were not tried."
    }
    if (outcomes.isNotEmpty()) lines += NOW_SEARCHABLE_LINE
    return lines.joinToString("\n")
}
