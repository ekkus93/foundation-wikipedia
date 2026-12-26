package org.foundationlibrary.reader.rust

import android.os.Looper
import java.io.File
import java.io.InputStream
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.EmptyCoroutineContext
import uniffi.wiki_ffi.ArticleOfflineStatus
import uniffi.wiki_ffi.ArticlePage
import uniffi.wiki_ffi.SaveOutcome
import uniffi.wiki_ffi.SavedArticleInfo
import uniffi.wiki_ffi.HostedChatRequest
import uniffi.wiki_ffi.ArticleChat
import uniffi.wiki_ffi.InstallReviewer
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.LibraryUpgradeObserver
import uniffi.wiki_ffi.PackNotices
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LocalChatRequest
import uniffi.wiki_ffi.OfflineLibrary
import uniffi.wiki_ffi.PackImageFile
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackSource
import uniffi.wiki_ffi.CitedReaderPage
import uniffi.wiki_ffi.DownloadObserver
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.ReaderPage
import uniffi.wiki_ffi.SavedContent
import uniffi.wiki_ffi.SearchHit
import uniffi.wiki_ffi.SearchIndexState
import uniffi.wiki_ffi.SearchRebuildResult

/**
 * Coroutine-safe access to the shared Rust offline library (MOB-001).
 *
 * Every call runs on [dispatcher] (I/O by default) and refuses to execute on
 * the main thread. Rust failures surface as typed [LibraryException]
 * subclasses. Coroutine cancellation is honoured before and after each call;
 * a call already inside Rust runs to completion (offline operations are
 * bounded). One instance owns its data directory; create it once per process.
 */
class RustOfflineLibrary @androidx.annotation.VisibleForTesting internal constructor(
    private val library: OfflineLibrary,
    private val dispatcher: CoroutineDispatcher,
    /** The directory this library owns. */
    val dataDir: File,
) : AutoCloseable {

    private val changes = MutableStateFlow(0L)

    private val maintenance = CoroutineScope(SupervisorJob() + dispatcher)

    /**
     * REM-017.3: merge the search index's segments a little after the last
     * install or removal, and once after opening. Fewer segments make the
     * first search after a launch read less. The merge runs in short
     * committed steps, changes no search result, never blocks reading or
     * installing, and a failure or a kill leaves the index whole.
     * [SearchMergeSchedule] says when it runs.
     */
    private val merges = SearchMergeSchedule(maintenance, SEARCH_MERGE_DELAY_MS) { control ->
        withContext(dispatcher) {
            val result = library.mergeSearchIndex(
                observer(coroutineContext, control::stopRequested) { _, _ -> },
            )
            // A library whose search needs a rebuild is not merged; its own
            // card says so, and no later merge would change that.
            control.unfinished = !result.settled && library.searchState() == SearchIndexState.READY
        }
    }

    /**
     * REM-021: run [block], which installs or removes several packs, without
     * merging the search index until it has ended.
     */
    suspend fun <T> batch(block: suspend () -> T): T = merges.batch(block)

    /**
     * REM-021.6: the merge a batch leaves, run as part of its job
     * ([SearchMergeSchedule.finish]).
     */
    suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean =
        merges.finish(stop, onStep)

    /** REM-021.6: whether searches may be slow because of installs or a merge. */
    val searchPreparation: StateFlow<SearchPreparation> get() = merges.preparation

    /**
     * REM-017.3: read the search index's article lengths and term index once,
     * right after opening, so the first search finds them in memory instead
     * of reading a page of the file (on the SD card) for each article it
     * ranks. It changes nothing, holds the library for one short step at a
     * time and stops when the library closes, so nothing here reports an
     * error.
     */
    private fun warmSearch() {
        maintenance.launch {
            try {
                library.warmSearchIndex(observer(coroutineContext) { _, _ -> })
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // The first search reads those pages itself.
            }
        }
    }

    /**
     * REM-014.4: counts calls that may have changed what articles show
     * (pack, image volume or saved-article installs and removals), finished
     * or failed. A page on screen reloads when it changes, so figures whose
     * image volume arrives later appear without leaving the article.
     */
    val contentChanges: StateFlow<Long> = changes.asStateFlow()

    companion object {
        /** Spool limit for one imported pack (8 GiB, the Rust maximum). */
        const val DEFAULT_MAX_PACK_BYTES: Long = 8L shl 30

        /** Quiet time after the last change before the search index is merged. */
        private const val SEARCH_MERGE_DELAY_MS = 5_000L

        /**
         * Open (creating if needed) the library in an app-private directory.
         * A library an earlier app version wrote is upgraded first, which can
         * take many minutes; [onUpgrade] then gets (done, total), total 0
         * until counted. Cancelling does not stop it, and loses the opened
         * library: the app opens through [SharedOpening], which is not
         * cancelled with its callers.
         */
        suspend fun open(
            dataDir: File,
            dispatcher: CoroutineDispatcher = Dispatchers.IO,
            onUpgrade: (done: Long, total: Long) -> Unit = { _, _ -> },
        ): RustOfflineLibrary = withContext(dispatcher) {
            requireOffMainThread()
            val observer = object : LibraryUpgradeObserver {
                override fun progress(done: ULong, total: ULong) =
                    onUpgrade(done.toLong(), total.toLong())
            }
            val library = OfflineLibrary.newReportingUpgrade(dataDir.absolutePath, observer)
            RustOfflineLibrary(library, dispatcher, dataDir)
                .also {
                    it.warmSearch()
                    it.merges.changed()
                }
        }
    }

    /**
     * Verify and install the pack file [pack], read in place (never moved).
     * [acceptCustomPack] must be the user's explicit confirmation.
     */
    suspend fun installPack(pack: File, acceptCustomPack: Boolean): LibraryPack =
        pack.inputStream().use { input ->
            importPack(input, pack.length().coerceAtLeast(1)) { acceptCustomPack }
        }

    /**
     * Import a pack from a stream (e.g. an Android document-picker URI).
     * Rust verifies its header and signature, then calls [approve] with the
     * review before reading any content; the pack is installed only if it
     * returns true and every byte then verifies. [approve] may suspend
     * (e.g. to show a dialog and wait). A newer version replaces the
     * installed one of its lineage.
     */
    suspend fun importPack(
        input: InputStream,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
        approve: suspend (PackReview) -> Boolean,
    ): LibraryPack {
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
        val caller = currentCoroutineContext()
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = awaitDecision(caller) { decide(review) }
        }
        return changing { it.installPackStream(source, reviewer, maxBytes.toULong()) }
    }

    /**
     * Whether installing the pack at the start of [input] would change
     * nothing (its exact copy or a newer version is installed), reading only
     * its header. A folder import uses it to skip copying such a pack.
     */
    suspend fun packIsInstalled(
        input: InputStream,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
    ): Boolean {
        require(maxBytes > 0) { "maxBytes must be positive" }
        return call { it.packIsInstalled(streamSource(input), maxBytes.toULong()) }
    }

    /**
     * Verify and install a pack already copied into [holdingDir] (a folder
     * import's copy): it is moved into the library, not copied again. If it
     * is refused it is left where it was, for the caller to delete. [approve]
     * sees the review, as for [importPack].
     */
    suspend fun importPackFile(
        file: File,
        maxBytes: Long = DEFAULT_MAX_PACK_BYTES,
        approve: suspend (PackReview) -> Boolean,
    ): LibraryPack {
        require(maxBytes > 0) { "maxBytes must be positive" }
        val decide = approve
        val caller = currentCoroutineContext()
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = awaitDecision(caller) { decide(review) }
        }
        return changing { it.installPackFile(file.absolutePath, reviewer, maxBytes.toULong()) }
    }

    private fun streamSource(input: InputStream): PackSource = object : PackSource {
        override fun read(maxBytes: UInt): ByteArray {
            val buffer = ByteArray(maxBytes.toInt())
            val count = input.read(buffer)
            return if (count <= 0) ByteArray(0) else buffer.copyOf(count)
        }
    }

    /**
     * Where a folder import puts its copy of a pack before [importPackFile]:
     * on the library's own storage, so installing moves it.
     */
    val holdingDir: File get() = File(library.holdingDir())

    /** Installed article packs and image volumes, by lineage then version. */
    suspend fun listPacks(): List<LibraryPack> = call { it.listPacks() }

    /** Whether packs from before the single library are still on disk. */
    suspend fun hasLegacyPacks(): Boolean = call { it.hasLegacyPacks() }

    /** Delete the packs from before the single library (not read). */
    suspend fun removeLegacyPacks() = changing { it.removeLegacyPacks() }

    /**
     * SEC-002: the text licence an installed pack declares and a page of its
     * image credits, read from the verified pack with no network.
     */
    suspend fun packNotices(digest: String, offset: Long, limit: Int): PackNotices =
        call { it.packNotices(digest, offset.toULong(), limit.toUInt()) }

    /** REM-014: catalog pack ID of the official image volume for [lineage] (no network). */
    suspend fun officialVolumePackId(lineage: String): String? =
        call { it.officialVolumePackId(lineage) }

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
     * the verified catalog, with the image volumes it needs that are not
     * installed (installed first). [approve] sees each after its publisher
     * signature verified. UPD-002: if an older version is installed, this is
     * its update; the older version is removed once the new one is in place.
     * Cancelling the coroutine stops the download and keeps what arrived for
     * a later resume. Returns what was installed, the pack last.
     */
    suspend fun downloadOfficialPack(
        app: android.content.Context,
        packId: String,
        onProgress: (done: Long, total: Long) -> Unit,
        approve: suspend (PackReview) -> Boolean,
    ): List<LibraryPack> {
        val context = currentCoroutineContext()
        val observer = observer(context, onProgress = onProgress)
        val decide = approve
        val reviewer = object : InstallReviewer {
            override fun approve(review: PackReview): Boolean = awaitDecision(context) { decide(review) }
        }
        // The pack and the image volumes it needs are one batch (REM-021).
        return batch {
            changing {
                RustTls.init(app)
                it.downloadOfficialPack(packId, observer, reviewer)
            }
        }
    }

    /** UX-004: whether an article is in an installed pack, saved, or online only. */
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
        return changing {
            RustTls.init(app)
            it.saveArticleOffline(project, pageId.toULong(), observer)
        }
    }

    /**
     * Owner decision 18b: save the installed pack's copy of an article, with
     * no network request. `null` if no installed pack holds the page.
     */
    suspend fun savePackArticle(project: String, pageId: Long): SaveOutcome? =
        changing { it.savePackArticleOffline(project, pageId.toULong()) }

    /** UX-004: remove a saved article; images a pack uses are kept. */
    suspend fun removeSavedArticle(project: String, pageId: Long): Boolean =
        changing { it.removeSavedArticle(project, pageId.toULong()) }

    suspend fun savedArticles(): List<SavedArticleInfo> = call { it.listSavedArticles() }

    private fun observer(
        context: kotlin.coroutines.CoroutineContext,
        cancellationRequested: () -> Boolean = { false },
        onProgress: (Long, Long) -> Unit,
    ) = object : DownloadObserver {
        override fun progress(doneBytes: ULong, totalBytes: ULong) =
            onProgress(doneBytes.toLong(), totalBytes.toLong())

        override fun isCancelled(): Boolean = !context.isActive || cancellationRequested()
    }

    /**
     * Remove an installed pack by digest. An image volume still used by
     * installed article packs is refused.
     */
    suspend fun removePack(digest: String) =
        merges.preparing { changing { it.removePack(digest) } }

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

    /** REM-006: whether search covers the library (checked when it opened). */
    suspend fun searchState(deep: Boolean = false): SearchIndexState =
        call { if (deep) it.checkSearch(true) else it.searchState() }

    /**
     * REM-006: rebuild search from the installed packs, with no network.
     * Cancelling the coroutine or requesting cancellation stops the rebuild
     * before publication and leaves the old index as it was.
     */
    suspend fun rebuildSearch(
        cancellationRequested: () -> Boolean = { false },
        onProgress: (Long, Long) -> Unit,
    ): SearchRebuildResult = withContext(dispatcher) {
        library.rebuildSearch(observer(coroutineContext, cancellationRequested, onProgress))
    }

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
     * passage highlighted; `null` if no installed pack holds it.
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

    /** Resolve an in-app article link by title within the installed packs. */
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

    override fun close() {
        merges.cancel()
        maintenance.cancel()
        library.close()
    }

    /** Saved bookmarks and history with titles from this library's installed packs. */
    internal suspend fun savedContent(state: RustReaderState): SavedContent =
        call { state.state.savedContent(it) }

    private suspend fun <T> call(block: (OfflineLibrary) -> T): T = withContext(dispatcher) {
        requireOffMainThread()
        block(library)
    }

    /** [call] for work that may change what articles show; see [contentChanges]. */
    private suspend fun <T> changing(block: (OfflineLibrary) -> T): T =
        try {
            call(block)
        } finally {
            changes.update { it + 1 }
            merges.changed()
        }
}

/** Blocking Rust work must never run on the UI thread. */
internal fun requireOffMainThread() {
    check(Looper.myLooper() != Looper.getMainLooper()) {
        "Rust library calls must not run on the main thread"
    }
}

/**
 * Rust asks about a pack on its own thread and waits there for [decide], which
 * may wait for the user. [caller] is the coroutine that asked for the install:
 * cancelling it ends the wait as a refusal, so that a screen that is gone (the
 * activity recreated with the review open) does not leave the library held.
 */
internal fun awaitDecision(caller: CoroutineContext, decide: suspend () -> Boolean): Boolean = try {
    runBlocking(caller[Job] ?: EmptyCoroutineContext) { decide() }
} catch (_: CancellationException) {
    false
}
