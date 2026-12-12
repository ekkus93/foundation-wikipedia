package org.foundationlibrary.reader.rust

import android.os.Looper
import java.io.File
import java.io.InputStream
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import uniffi.wiki_ffi.ArticleOfflineStatus
import uniffi.wiki_ffi.ArticlePage
import uniffi.wiki_ffi.SaveOutcome
import uniffi.wiki_ffi.SavedArticleInfo
import uniffi.wiki_ffi.HostedChatRequest
import uniffi.wiki_ffi.ArticleChat
import uniffi.wiki_ffi.InstallReviewer
import uniffi.wiki_ffi.InstalledPack
import uniffi.wiki_ffi.MediaMigrationReport
import uniffi.wiki_ffi.InstalledSnapshot
import uniffi.wiki_ffi.PackNotices
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LocalChatRequest
import uniffi.wiki_ffi.OfflineLibrary
import uniffi.wiki_ffi.PackImageFile
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackUpdateOutcome
import uniffi.wiki_ffi.PackSource
import uniffi.wiki_ffi.CitedReaderPage
import uniffi.wiki_ffi.DownloadObserver
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.ReaderPage
import uniffi.wiki_ffi.SavedContent
import uniffi.wiki_ffi.SearchHit

/**
 * Coroutine-safe access to the shared Rust offline library (MOB-001).
 *
 * Every call runs on [dispatcher] (I/O by default) and refuses to execute on
 * the main thread. Rust failures surface as typed [LibraryException]
 * subclasses. Coroutine cancellation is honoured before and after each call;
 * a call already inside Rust runs to completion (offline operations are
 * bounded). One instance owns its data directory; create it once per process.
 */
class RustOfflineLibrary private constructor(
    private val library: OfflineLibrary,
    private val dispatcher: CoroutineDispatcher,
    /** The directory this library owns. */
    val dataDir: File,
) : AutoCloseable {

    companion object {
        /** Spool limit for one imported pack (8 GiB, the Rust maximum). */
        const val DEFAULT_MAX_PACK_BYTES: Long = 8L shl 30

        /** Open (creating if needed) the library in an app-private directory. */
        suspend fun open(
            dataDir: File,
            dispatcher: CoroutineDispatcher = Dispatchers.IO,
        ): RustOfflineLibrary = withContext(dispatcher) {
            requireOffMainThread()
            RustOfflineLibrary(OfflineLibrary(dataDir.absolutePath), dispatcher, dataDir)
        }
    }

    /**
     * Verify and install a custom pack file as an inactive snapshot.
     * [acceptCustomPack] must be the user's explicit confirmation.
     */
    suspend fun installPack(pack: File, acceptCustomPack: Boolean): InstalledPack =
        call { it.installPack(pack.absolutePath, acceptCustomPack) }

    /**
     * Import a pack from a stream (e.g. an Android document-picker URI),
     * without a temporary copy. Rust fully verifies it, then calls [approve]
     * with the verified review; the pack is published only if it returns
     * true. [approve] may suspend (e.g. to show a dialog and wait).
     */
    suspend fun importPack(
        input: InputStream,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
        // A folder import: an installed pack is skipped after only its
        // manifest is read (a single import verifies it in full).
        skipInstalled: Boolean = false,
        approve: suspend (PackReview) -> Boolean,
    ): InstalledPack {
        require(maxBytes > 0) { "maxBytes must be positive" }
        val source = object : PackSource {
            override fun read(maxBytes: UInt): ByteArray {
                val buffer = ByteArray(maxBytes.toInt())
                val count = input.read(buffer)
                return if (count <= 0) ByteArray(0) else buffer.copyOf(count)
            }
        }
        // Rust calls back on this (I/O) thread; wait for the UI's decision.
        // (Bind the lambda first: inside the object `approve` is the override.)
        val decide = approve
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = runBlocking { decide(review) }
        }
        return call {
            if (skipInstalled) {
                it.installNewPackStream(source, reviewer, maxBytes.toULong())
            } else {
                it.installPackStream(source, reviewer, maxBytes.toULong())
            }
        }
    }

    /**
     * Whether the pack at the start of [input] names an installed pack,
     * reading only its manifest. Unverified: use it only to skip work.
     */
    suspend fun packIsInstalled(
        input: InputStream,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
    ): Boolean {
        require(maxBytes > 0) { "maxBytes must be positive" }
        return call { it.packIsInstalled(streamSource(input), maxBytes.toULong()) }
    }

    /**
     * Verify and install a pack already copied to a local [file] (a folder
     * import's holding area), reading it in place with no spool copy.
     * [approve] sees the verified review, as for [importPack].
     */
    suspend fun importPackFile(
        file: File,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
        approve: suspend (PackReview) -> Boolean,
    ): InstalledPack {
        require(maxBytes > 0) { "maxBytes must be positive" }
        val decide = approve
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = runBlocking { decide(review) }
        }
        return call { it.installPackFile(file.absolutePath, reviewer, maxBytes.toULong()) }
    }

    private fun streamSource(input: InputStream): PackSource = object : PackSource {
        override fun read(maxBytes: UInt): ByteArray {
            val buffer = ByteArray(maxBytes.toInt())
            val count = input.read(buffer)
            return if (count <= 0) ByteArray(0) else buffer.copyOf(count)
        }
    }

    suspend fun listPacks(): List<InstalledSnapshot> = call { it.listPacks() }

    /**
     * SEC-002: the text licence an installed pack declares and a page of its
     * image credits, read from the verified pack with no network.
     */
    suspend fun packNotices(snapshotId: String, offset: Long, limit: Int): PackNotices =
        call { it.packNotices(snapshotId, offset.toULong(), limit.toUInt()) }

    /** The last verified official catalog (no network); null before a refresh. */
    suspend fun officialCatalog(): OfficialCatalogInfo? = call { it.officialCatalog() }

    /**
     * Fetch and verify the official catalog (initialising Android certificate
     * verification for [app] first). Only call after the user accepted
     * the download disclosure and the network policy allows it. Cancelling the
     * coroutine stops the transfer.
     */
    suspend fun refreshOfficialCatalog(app: android.content.Context): OfficialCatalogInfo {
        val context = currentCoroutineContext()
        val observer = observer(context) { _, _ -> }
        return call {
            RustTls.init(app)
            it.refreshOfficialCatalog(observer)
        }
    }

    /**
     * Download (resuming an earlier attempt) and install an official pack from
     * the verified catalog. [approve] sees it only after its publisher
     * signature and every byte verified. Cancelling the coroutine stops the
     * download and keeps what arrived for a later resume.
     */
    suspend fun downloadOfficialPack(
        app: android.content.Context,
        packId: String,
        onProgress: (done: Long, total: Long) -> Unit,
        approve: suspend (PackReview) -> Boolean,
    ): InstalledPack {
        val context = currentCoroutineContext()
        val observer = observer(context, onProgress)
        val decide = approve
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = runBlocking { decide(review) }
        }
        return call {
            RustTls.init(app)
            it.downloadOfficialPack(packId, observer, reviewer)
        }
    }

    /**
     * UPD-002: download, verify and install [packId] as the update of the
     * installed [installedId], which is kept. If it was active, the new one
     * becomes active once it opens verified. [approve] sees it only after
     * its signature and every byte verified. Any failure leaves the earlier
     * version as it was.
     */
    suspend fun updateOfficialPack(
        app: android.content.Context,
        installedId: String,
        packId: String,
        onProgress: (done: Long, total: Long) -> Unit,
        approve: suspend (PackReview) -> Boolean,
    ): PackUpdateOutcome {
        val context = currentCoroutineContext()
        val observer = observer(context, onProgress)
        val decide = approve
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = runBlocking { decide(review) }
        }
        return call {
            RustTls.init(app)
            it.updateOfficialPack(installedId, packId, observer, reviewer)
        }
    }

    /** UX-004: whether an article is in the active pack, saved, or online only. */
    suspend fun offlineStatus(project: String, pageId: Long): ArticleOfflineStatus =
        call { it.articleOfflineStatus(project, pageId.toULong(), false) }

    /**
     * UX-004: save the current revision with all its images (needs a
     * connection). [onProgress] gets bytes downloaded so far; cancelling the
     * coroutine stops it and keeps any earlier saved copy. `null` if the page
     * no longer exists.
     */
    suspend fun saveArticleOffline(
        app: android.content.Context,
        project: String,
        pageId: Long,
        onProgress: (done: Long) -> Unit,
    ): SaveOutcome? {
        val observer = observer(currentCoroutineContext()) { done, _ -> onProgress(done) }
        return call {
            RustTls.init(app)
            it.saveArticleOffline(project, pageId.toULong(), observer)
        }
    }

    /** UX-004: remove a saved article; images a pack uses are kept. */
    suspend fun removeSavedArticle(project: String, pageId: Long): Boolean =
        call { it.removeSavedArticle(project, pageId.toULong()) }

    suspend fun savedArticles(): List<SavedArticleInfo> = call { it.listSavedArticles() }

    private fun observer(
        context: kotlin.coroutines.CoroutineContext,
        onProgress: (Long, Long) -> Unit,
    ) = object : DownloadObserver {
        override fun progress(doneBytes: ULong, totalBytes: ULong) =
            onProgress(doneBytes.toLong(), totalBytes.toLong())

        override fun isCancelled(): Boolean = !context.isActive
    }

    /** Remove an inactive pack; the active pack is refused. */
    suspend fun removePack(snapshotId: String) = call { it.removePack(snapshotId) }

    suspend fun activate(snapshotId: String) = call { it.activate(snapshotId) }

    /**
     * Verify and open every installed pack not yet open, several at once, so
     * search across all packs does not wait for them (MOBPACK-002). Returns
     * how many packs are open.
     */
    suspend fun preparePacks(): Int = call { it.preparePacks().toInt() }

    /**
     * MOBPACK-002: move shared images out of the legacy flat directory into
     * the fanned-out one until none is left or [stopMediaMigration] is
     * called (it stops after the current batch).
     */
    suspend fun migrateSharedMedia(): MediaMigrationReport = call { it.migrateSharedMedia() }

    /**
     * Ask a running [migrateSharedMedia] to stop after its batch. Only sets
     * a flag in Rust, so it may be called from any thread.
     */
    fun stopMediaMigration() = library.stopMediaMigration()

    suspend fun activeSnapshot(): String? = call { it.activeSnapshot() }

    /**
     * ADR 0010: load the bundled embedding model from [model] (an app-private
     * copy). Rust refuses any file but the bundled model.
     */
    suspend fun setEmbeddingModel(model: File) = call { it.setEmbeddingModel(model.absolutePath) }

    /**
     * ADR 0010: prepare an article's passage vectors (seconds for a long
     * article, kept in memory only) so questions about it use hybrid
     * retrieval. False when no model is loaded.
     */
    suspend fun prepareArticleVectors(project: String, pageId: Long): Boolean =
        call { it.prepareArticleVectors(project, pageId.toULong()) }

    suspend fun search(query: String, limit: Int = 20): List<SearchHit> {
        require(limit in 1..100) { "limit must be between 1 and 100" }
        return call { it.search(query, limit.toUInt()) }
    }

    suspend fun openPage(project: String, pageId: Long): ArticlePage? {
        require(pageId > 0) { "pageId must be positive" }
        return call { it.openPage(project, pageId.toULong()) }
    }

    /**
     * One image of an installed pack by SHA-256, re-hashed in Rust; `null`
     * if no pack holds it. Blocking: for WebView request threads only.
     */
    fun readImageBlocking(sha256: String): PackImageFile? {
        requireOffMainThread()
        return library.readImage(sha256)
    }

    /** An article of an installed pack as a sanitized reader document. */
    suspend fun openReaderPage(project: String, pageId: Long, dark: Boolean): ReaderPage? {
        require(pageId > 0) { "pageId must be positive" }
        return call { it.openReaderPage(project, pageId.toULong(), dark) }
    }

    /**
     * The exact article revision a chat citation points to, with the cited
     * passage highlighted; `null` if the active pack no longer holds it.
     */
    suspend fun openReaderCitation(
        project: String,
        pageId: Long,
        revisionId: Long,
        blockId: String,
        dark: Boolean,
    ): CitedReaderPage? {
        require(pageId > 0 && revisionId > 0) { "pageId and revisionId must be positive" }
        return call {
            it.openReaderCitation(project, pageId.toULong(), revisionId.toULong(), blockId, dark)
        }
    }

    /** Resolve an in-app article link by title within the active pack. */
    suspend fun openReaderTitle(project: String, title: String, dark: Boolean): ReaderPage? =
        call { it.openReaderTitle(project, title, dark) }

    /** See [RustHostedAi.prepareArticleChat]; the key comes from secure storage. */
    internal suspend fun prepareHostedChat(
        request: HostedChatRequest,
        apiKey: String,
        history: RustChatHistory?,
    ): ArticleChat = call { it.prepareHostedChat(request, apiKey, history?.history) }

    /** See [RustLocalAi.prepareArticleChat]. */
    internal suspend fun prepareLocalChat(
        request: LocalChatRequest,
        history: RustChatHistory?,
    ): ArticleChat = call { it.prepareLocalChat(request, history?.history) }

    /** See [RustOnDeviceModels.prepareArticleChat]. */
    internal suspend fun prepareOnDeviceChat(
        request: uniffi.wiki_ffi.OnDeviceChatRequest,
        models: uniffi.wiki_ffi.OnDeviceModels,
        measurements: uniffi.wiki_ffi.DeviceMeasurements,
        history: RustChatHistory?,
    ): ArticleChat = call { it.prepareOnDeviceChat(request, models, measurements, history?.history) }

    override fun close() = library.close()

    /** Saved bookmarks and history with titles from this library's active pack. */
    internal suspend fun savedContent(state: RustReaderState): SavedContent =
        call { state.state.savedContent(it) }

    private suspend fun <T> call(block: (OfflineLibrary) -> T): T = withContext(dispatcher) {
        requireOffMainThread()
        block(library)
    }
}

/** Blocking Rust work must never run on the UI thread. */
internal fun requireOffMainThread() {
    check(Looper.myLooper() != Looper.getMainLooper()) {
        "Rust library calls must not run on the main thread"
    }
}
