package org.foundationlibrary.reader

import android.content.Context
import android.util.Log
import java.io.File
import kotlinx.coroutines.CancellationException
import org.foundationlibrary.reader.rust.RustOfflineLibrary

/**
 * ADR 0010: the bundled embedding model (all-MiniLM-L6-v2, GGUF, Apache-2.0)
 * ships as an uncompressed APK asset. llama.cpp needs a file path, so it is
 * copied once into app-private storage, then loaded by the Rust library,
 * which checks it is exactly the bundled model.
 */
object EmbeddingModel {
    const val ASSET = "all-minilm.gguf"

    /** Copy (if needed) and load the model; false if the app has none. */
    suspend fun install(context: Context, library: RustOfflineLibrary): Boolean {
        val target = File(File(context.filesDir, "models"), ASSET)
        return try {
            val length = try {
                context.assets.openFd(ASSET).use { it.length }
            } catch (_: java.io.IOException) {
                return false // a build without the model: lexical retrieval only
            }
            if (!target.isFile || target.length() != length) {
                target.parentFile?.mkdirs()
                val partial = File(target.parentFile, "$ASSET.partial")
                context.assets.open(ASSET).use { input ->
                    partial.outputStream().use { input.copyTo(it) }
                }
                if (!partial.renameTo(target)) {
                    partial.delete()
                    return false
                }
            }
            library.setEmbeddingModel(target)
            true
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            Log.w("FoundationLibrary", "Embedding model not loaded; chat uses keyword search", error)
            false
        }
    }
}
