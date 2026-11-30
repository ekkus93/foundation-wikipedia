package org.foundationlibrary.reader.rust

import android.content.Context
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.wiki_ffi.ReaderState
import uniffi.wiki_ffi.SavedContent

/**
 * Bookmarks and opt-in reading history on Android (MOB-004), in the same
 * Rust user-state SQLite as saved chats, under `noBackupFilesDir`. Every
 * call runs off the main thread; failures are [uniffi.wiki_ffi.ReaderStateException].
 */
class RustReaderState private constructor(
    internal val state: ReaderState,
    private val dispatcher: CoroutineDispatcher,
) : AutoCloseable {

    companion object {
        suspend fun open(
            context: Context,
            dispatcher: CoroutineDispatcher = Dispatchers.IO,
        ): RustReaderState = withContext(dispatcher) {
            requireOffMainThread()
            val dir = File(context.applicationContext.noBackupFilesDir, "chat-history")
            RustReaderState(ReaderState(dir.absolutePath), dispatcher)
        }
    }

    suspend fun isBookmarked(project: String, pageId: Long): Boolean =
        call { it.isBookmarked(project, pageId.toULong()) }

    /** Returns whether the page is bookmarked now. */
    /** [liveTitle] only for a page read live from Wikipedia (MOB-004). */
    suspend fun toggleBookmark(project: String, pageId: Long, revisionId: Long, liveTitle: String? = null): Boolean =
        call { it.toggleBookmark(project, pageId.toULong(), revisionId.toULong(), liveTitle) }

    suspend fun removeBookmark(project: String, pageId: Long): Boolean =
        call { it.removeBookmark(project, pageId.toULong()) }

    /** Saved only while history is on; returns whether it was saved. */
    /** [liveTitle] only for a page read live from Wikipedia (MOB-004). */
    suspend fun recordVisit(project: String, pageId: Long, revisionId: Long, liveTitle: String? = null): Boolean =
        call { it.recordVisit(project, pageId.toULong(), revisionId.toULong(), liveTitle) }

    suspend fun setHistoryEnabled(enabled: Boolean) = call { it.setHistoryEnabled(enabled) }

    /** Where the exact revision was left, in millionths of its length. */
    suspend fun position(project: String, pageId: Long, revisionId: Long): Int? =
        call { it.position(project, pageId.toULong(), revisionId.toULong())?.toInt() }

    /** Kept only while history is on or the page is bookmarked. */
    suspend fun savePosition(project: String, pageId: Long, revisionId: Long, millionths: Int): Boolean =
        call { it.savePosition(project, pageId.toULong(), revisionId.toULong(), millionths.toUInt()) }

    suspend fun clearHistory(): Long = call { it.clearHistory().toLong() }

    /** Without titles (no library); see [RustOfflineLibrary.savedContent]. */
    suspend fun savedContent(): SavedContent = call { it.savedContent(null) }

    override fun close() = state.close()

    private suspend fun <T> call(block: (ReaderState) -> T): T = withContext(dispatcher) {
        requireOffMainThread()
        block(state)
    }
}
