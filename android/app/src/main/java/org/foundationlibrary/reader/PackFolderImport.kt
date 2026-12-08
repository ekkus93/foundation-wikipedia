package org.foundationlibrary.reader

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.InputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.PackTrust

/** A `.wpack` file found in a chosen folder. */
class FolderPackFile(val name: String, val open: () -> InputStream?)

/** What became of one file of a folder import. */
sealed class FolderImportOutcome {
    data class Installed(val snapshotId: String) : FolderImportOutcome()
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

/**
 * The `.wpack` files directly inside a folder chosen with the system's
 * folder picker (`OpenDocumentTree`), in [packFileNames] order.
 */
suspend fun listFolderPacks(context: Context, tree: Uri): List<FolderPackFile> =
    withContext(Dispatchers.IO) {
        val resolver = context.contentResolver
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(
            tree,
            DocumentsContract.getTreeDocumentId(tree),
        )
        val found = mutableMapOf<String, String>()
        resolver.query(
            children,
            arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
            ),
            null,
            null,
            null,
        )?.use { cursor ->
            while (cursor.moveToNext()) {
                val id = cursor.getString(0) ?: continue
                val name = cursor.getString(1) ?: continue
                if (cursor.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR) continue
                found.putIfAbsent(name, id)
            }
        }
        packFileNames(found.keys.toList()).map { name ->
            val document = DocumentsContract.buildDocumentUriUsingTree(tree, found.getValue(name))
            FolderPackFile(name) { resolver.openInputStream(document) }
        }
    }

/**
 * Install each of [files] in turn (MOBPACK-002, folder import). The person
 * confirmed the folder once, so a pack is installed without its own dialog,
 * but only when Rust verified it: a custom pack's integrity, or an official
 * pack's publisher signature. Anything else is refused, as the single-file
 * dialog would refuse it. One file's failure does not stop the rest; an
 * installed pack is reported, not reinstalled. [shouldStop] is checked
 * between files.
 */
suspend fun importPackFolder(
    library: RustOfflineLibrary,
    files: List<FolderPackFile>,
    onProgress: (done: Int, total: Int, name: String) -> Unit = { _, _, _ -> },
    shouldStop: () -> Boolean = { false },
    report: (Throwable) -> Unit = ::logUnexpectedPackError,
): List<Pair<String, FolderImportOutcome>> {
    val results = mutableListOf<Pair<String, FolderImportOutcome>>()
    for ((index, file) in files.withIndex()) {
        if (shouldStop()) break
        onProgress(index, files.size, file.name)
        val outcome = try {
            val installed = withContext(Dispatchers.IO) { file.open() }?.use { input ->
                library.importPack(input, skipInstalled = true) { review ->
                    review.trust == PackTrust.CUSTOM_INTEGRITY_VERIFIED ||
                        review.trust == PackTrust.VERIFIED_PUBLISHER
                }
            } ?: throw java.io.IOException("unreadable document")
            FolderImportOutcome.Installed(installed.snapshotId)
        } catch (error: LibraryException.AlreadyInstalled) {
            FolderImportOutcome.AlreadyInstalled
        } catch (error: Exception) {
            FolderImportOutcome.Failed(packErrorMessage(error, report))
        }
        results += file.name to outcome
    }
    return results
}

/** One message for a finished (or stopped) folder import. */
fun folderImportSummary(
    results: List<Pair<String, FolderImportOutcome>>,
    total: Int,
): String {
    val installed = results.count { it.second is FolderImportOutcome.Installed }
    val already = results.count { it.second == FolderImportOutcome.AlreadyInstalled }
    val failed = results.filter { it.second is FolderImportOutcome.Failed }
    val lines = mutableListOf<String>()
    lines += when (installed) {
        0 -> "No packs were installed."
        1 -> "Installed 1 pack."
        else -> "Installed $installed packs."
    }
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
    if (installed > 0) lines += "Their articles are now in offline search."
    return lines.joinToString("\n")
}
