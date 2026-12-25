package org.foundationlibrary.reader

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import org.foundationlibrary.reader.rust.SearchMergeSchedule
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.PackReview

/** A stand-in pack file: whole only with its end mark. */
fun packBytes(id: String): ByteArray = "pack:$id|${"x".repeat(4096)}|end".toByteArray()

/** Stands in for the Rust library: installs what [packBytes] made, once. */
class FakeInstaller(root: File) : PackInstaller {
    override val dataDir = File(root, "files/offline-library")
    override val holdingDir = File(root, "files/library-holding")
    val installed = mutableListOf<String>()
    var onInstall: (String) -> Unit = {}

    /** Stands in for the library's merge schedule, when a test watches it. */
    var merges: SearchMergeSchedule? = null

    override suspend fun <T> batch(block: suspend () -> T): T =
        merges.let { if (it == null) block() else it.batch(block) }

    override suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean =
        merges?.finish(stop, onStep) ?: true

    private fun id(text: String): String {
        if (!text.startsWith("pack:") || '|' !in text) throw LibraryException.VerificationFailed()
        return text.removePrefix("pack:").substringBefore('|')
    }

    override suspend fun packIsInstalled(input: InputStream): Boolean {
        val header = ByteArray(64)
        var count = 0
        while (count < header.size) {
            val read = input.read(header, count, header.size - count)
            if (read < 0) break
            count += read
        }
        return id(String(header, 0, count)) in installed
    }

    override suspend fun installCopy(
        file: File,
        approve: suspend (PackReview) -> Boolean,
    ): String {
        val text = file.readText()
        val id = id(text)
        if (!text.endsWith("|end")) throw LibraryException.VerificationFailed()
        if (id in installed) throw LibraryException.AlreadyInstalled()
        onInstall(id)
        installed += id
        // As RustOfflineLibrary does after every install.
        merges?.changed()
        return id
    }
}

/** A stream that gives [good] bytes, then throws what [error] makes. */
class BreakingStream(
    bytes: ByteArray,
    private val good: Int,
    private val error: () -> Exception,
) : InputStream() {
    private val source = ByteArrayInputStream(bytes, 0, good)

    override fun read(): Int = source.read().takeIf { it >= 0 } ?: throw error()

    override fun read(buffer: ByteArray, offset: Int, length: Int): Int =
        source.read(buffer, offset, length).takeIf { it >= 0 } ?: throw error()
}

fun lostCard(): Exception = IOException("transport endpoint is not connected")

/** A document provider over a directory, whose tree can be taken away. */
class FakeDocuments : ContentProvider() {
    override fun onCreate() = true

    override fun query(
        uri: Uri,
        projection: Array<out String>?,
        selection: String?,
        selectionArgs: Array<out String>?,
        sortOrder: String?,
    ): Cursor? {
        refusal?.let { throw it() }
        val files = folder?.listFiles() ?: return null
        val cursor = MatrixCursor(projection)
        for (file in files) {
            cursor.addRow(
                projection!!.map { column ->
                    when (column) {
                        DocumentsContract.Document.COLUMN_DOCUMENT_ID -> "root/${file.name}"
                        DocumentsContract.Document.COLUMN_DISPLAY_NAME -> file.name
                        DocumentsContract.Document.COLUMN_SIZE -> file.length()
                        else -> "application/octet-stream"
                    }
                },
            )
        }
        return cursor
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        refusal?.let { throw it() }
        val name = DocumentsContract.getDocumentId(uri).substringAfterLast('/')
        return ParcelFileDescriptor.open(
            File(folder, name),
            ParcelFileDescriptor.MODE_READ_ONLY,
        )
    }

    override fun getType(uri: Uri): String? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun update(
        uri: Uri,
        values: ContentValues?,
        selection: String?,
        selectionArgs: Array<out String>?,
    ) = 0

    companion object {
        const val AUTHORITY = "org.foundationlibrary.test.documents"
        val tree: Uri = DocumentsContract.buildTreeDocumentUri(AUTHORITY, "root")

        /** What the tree shows; null as when its provider has gone. */
        @Volatile var folder: File? = null

        /** Thrown by every call, as after the permission is revoked. */
        @Volatile var refusal: (() -> Exception)? = null
    }
}
