package org.foundationlibrary.reader.rust

import android.app.ActivityManager
import android.content.Context
import android.content.pm.ApplicationInfo
import android.os.Build
import android.os.PowerManager
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import uniffi.wiki_ffi.ArticleChat
import uniffi.wiki_ffi.ChatProgressUpdate
import uniffi.wiki_ffi.ChatReply
import uniffi.wiki_ffi.DeviceMeasurements
import uniffi.wiki_ffi.ModelTaskObserver
import uniffi.wiki_ffi.ModelTaskPhase
import uniffi.wiki_ffi.OnDeviceChatRequest
import uniffi.wiki_ffi.OnDeviceModelInfo
import uniffi.wiki_ffi.OnDeviceModels

/**
 * LOCAL-002: the downloadable on-device chat models (ADR 0011). Downloads are
 * opt-in and go only to the model's pinned Hugging Face URL; a model is used
 * only after its size and SHA-256 matched. Chat with an on-device model needs
 * no network at all. One instance per process ([holder]).
 */
class RustOnDeviceModels private constructor(
    private val app: Context,
    private val models: OnDeviceModels,
    private val dispatcher: CoroutineDispatcher,
) {
    companion object {
        /** Models sit beside the offline library, in their own folder. */
        suspend fun open(
            context: Context,
            dispatcher: CoroutineDispatcher = Dispatchers.IO,
        ): RustOnDeviceModels = withContext(dispatcher) {
            requireOffMainThread()
            val app = context.applicationContext
            // Beside the offline library, wherever it is kept (MOBPACK-004).
            val dir = org.foundationlibrary.reader.LibraryLocation.libraryDir(app)
            RustOnDeviceModels(app, OnDeviceModels(dir.absolutePath), dispatcher)
        }
    }

    /** Memory, storage and temperature measured now. */
    fun measurements(): DeviceMeasurements {
        val memory = ActivityManager.MemoryInfo()
        app.getSystemService(ActivityManager::class.java)?.getMemoryInfo(memory)
        val free = org.foundationlibrary.reader.allocatableBytes(app)
        // LOCAL-003: a phone throttling hard to cool down waits (API 29+).
        val thermal = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            app.getSystemService(PowerManager::class.java)?.currentThermalStatus ?: 0
        } else {
            0
        }
        return DeviceMeasurements(
            memory.totalMem.coerceAtLeast(0).toULong(),
            memory.availMem.coerceAtLeast(0).toULong(),
            free.coerceAtLeast(0).toULong(),
            thermal.coerceAtLeast(0).toUInt(),
            // Debuggable builds only: the x86_64 emulator may run models.
            (app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0,
        )
    }

    suspend fun list(): List<OnDeviceModelInfo> = call { it.models(measurements()) }

    /**
     * Download (resuming), verify and install [id]. Only call after the user
     * accepted the download and the network policy allows it. Cancelling the
     * coroutine stops it and keeps what arrived for a later resume.
     */
    suspend fun download(id: String, onProgress: (ModelTaskPhase, Long, Long) -> Unit) {
        val observer = observer(onProgress)
        call {
            RustTls.init(app)
            it.download(id, measurements(), observer)
        }
    }

    /** Hash [id] again; false if it no longer matched and was removed. */
    suspend fun verify(id: String, onProgress: (ModelTaskPhase, Long, Long) -> Unit): Boolean {
        val observer = observer(onProgress)
        return call { it.verify(id, observer) }
    }

    suspend fun remove(id: String) = call { it.remove(id) }

    /** Choose the model chat uses on this device; `null` turns it off. */
    suspend fun select(id: String?) = call { it.select(id) }

    suspend fun selected(): String? = call { it.selected() }

    suspend fun usedBytes(): Long = call { it.usedBytes().toLong() }

    /**
     * Prepare a question for the chosen model (loads it, a second or two).
     * Nothing leaves the phone. Disclose the preview before [send].
     */
    suspend fun prepareArticleChat(
        library: RustOfflineLibrary,
        project: String,
        pageId: Long,
        question: String,
        history: RustChatHistory? = null,
        threadId: Long? = null,
        selection: String? = null,
        /** Summarise all earlier exchanges but the newest first (see `summariseTurns()`). */
        compactHistory: Boolean = false,
    ): ArticleChat {
        require(pageId > 0) { "pageId must be positive" }
        val request = OnDeviceChatRequest(project, pageId.toULong(), question, threadId, selection, compactHistory)
        return library.prepareOnDeviceChat(request, models, measurements(), history)
    }

    suspend fun send(chat: ArticleChat, onProgress: ((ChatProgressUpdate) -> Unit)? = null): ChatReply =
        sendArticleChat(chat, dispatcher, onProgress)

    private suspend fun observer(onProgress: (ModelTaskPhase, Long, Long) -> Unit): ModelTaskObserver {
        val context = currentCoroutineContext()
        return object : ModelTaskObserver {
            override fun progress(phase: ModelTaskPhase, doneBytes: ULong, totalBytes: ULong) {
                try {
                    onProgress(phase, doneBytes.toLong(), totalBytes.toLong())
                } catch (_: RuntimeException) {
                }
            }

            override fun isCancelled(): Boolean = !context.isActive
        }
    }

    private suspend fun <T> call(block: (OnDeviceModels) -> T): T = withContext(dispatcher) {
        requireOffMainThread()
        block(models)
    }
}
