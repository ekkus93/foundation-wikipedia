@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import android.content.Context
import androidx.compose.runtime.saveable.rememberSaveable
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.unit.dp
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.Alignment
import androidx.compose.ui.text.font.FontWeight
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.PackCondition
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.SearchIndexState

/** One Rust library per process: it owns its data directory exclusively. */
object OfflineLibraryHolder {
    private val embeddingModel = CompletableDeferred<Boolean>()
    private val background = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val mutableGeneration = MutableStateFlow(0)
    private val opening = SharedOpening<RustOfflineLibrary>(background) { mutableGeneration.value += 1 }

    /** REM-021.4: the upgrade the screens show, if any. */
    val upgrade: StateFlow<LibraryUpgrade?> = opening.upgrade

    /**
     * The library at the chosen location (MOBPACK-004). Throws
     * [LibraryUnavailableException] while the chosen card is out.
     */
    @Volatile private var testLibrary: RustOfflineLibrary? = null

    /** Tests only: make [get] return [library] (null to stop). */
    @androidx.annotation.VisibleForTesting
    fun useForTest(library: RustOfflineLibrary?) {
        testLibrary = library
    }

    suspend fun get(context: Context): RustOfflineLibrary = testLibrary ?: run {
        val app = context.applicationContext
        opening.get { report ->
            val started = android.os.SystemClock.elapsedRealtime()
            val opened = RustOfflineLibrary.open(LibraryLocation.libraryDir(app), onUpgrade = report)
            val took = android.os.SystemClock.elapsedRealtime() - started
            Log.i("FoundationLibrary", "Opened the offline library in $took ms")
            // ADR 0010: load the bundled embedding model without delaying
            // the reader; chat uses keyword search until it is ready.
            background.launch {
                val loaded = EmbeddingModel.install(app, opened)
                if (!embeddingModel.isCompleted) embeddingModel.complete(loaded)
            }
            opened
        }
    }

    /**
     * Close the library (and the on-device models beside it), run [work]
     * with nothing open, then let the next [get] reopen it wherever the
     * choice now points. Used to move the library (MOBPACK-004).
     */
    suspend fun <T> whileClosed(work: suspend () -> T): T =
        opening.whileClosed(close = { it.close() }) {
            OnDeviceModelsHolder.forget()
            try {
                work()
            } finally {
                // Whoever kept the closed object fetches the reopened one.
                mutableGeneration.value += 1
            }
        }

    /** Have the screens open the library again after it was refused. */
    fun retry() {
        mutableGeneration.value += 1
    }

    /**
     * Changes each time the library is closed by [whileClosed], asked for
     * again by [retry], or opens after failing; a screen that keeps the
     * library (the reader) gets it again when this changes, rather than
     * calling a destroyed object (REL-002, found on the A54).
     */
    val generation: StateFlow<Int> = mutableGeneration

    /** Wait for the embedding model; false if this build has none. */
    suspend fun awaitEmbeddingModel(): Boolean = embeddingModel.await()
}

/**
 * User-facing text for a failed pack operation; never claims publisher trust.
 * An error that is not a pack error gets a generic message and is passed to
 * [report], so its type can be found later (it was seen once on the A54 after
 * the system colours changed, and could not be traced).
 */
fun packErrorMessage(
    error: Throwable,
    report: (Throwable) -> Unit = ::logUnexpectedPackError,
): String = when (error) {
    // MOBPACK-004: before the IOException case below, which it extends.
    is LibraryUnavailableException ->
        "Your offline data is on ${error.volumeName}, which is not available. Insert it, or " +
            "choose phone storage in Settings › Storage."
    is HoldingAreaFull ->
        "Not enough free space to copy this pack before installing it. Free some space and " +
            "retry."
    is LibraryException.VerificationFailed ->
        "This pack failed verification: it is damaged or was modified. Nothing was installed."
    is LibraryException.UnsignedOfficialPack ->
        "This pack claims to be official but came without a verifiable publisher signature, " +
            "so it was not installed."
    is LibraryException.ConfirmationRequired -> "Import cancelled. Nothing was installed."
    is LibraryException.AlreadyInstalled -> "This pack is already installed."
    is LibraryException.MediaInvalid ->
        "This pack's images are missing or damaged, so it was not installed."
    is LibraryException.ArticleTooComplex ->
        "This pack has an article too large or too deeply nested to display safely, " +
            "so it was not installed."
    is LibraryException.NewerVersionInstalled ->
        "A newer version of this pack is already installed. Nothing was changed."
    is LibraryException.ImagesInUse ->
        "These images are used by installed article packs. Remove those packs first."
    is LibraryException.NotInstalled -> "That pack is no longer installed."
    // REM-009.3: each also an IOException, so before that case.
    is FolderUnavailableException ->
        "The folder could not be read. If it is on a card or USB drive, insert it; or choose " +
            "the folder again to give the app access."
    is IncompleteFileException ->
        "Only part of the file could be read, so nothing was installed. Check the card or " +
            "drive it is on and try again."
    is SecurityException ->
        "Access to the file was withdrawn, so nothing was installed. Choose it again to give " +
            "the app access."
    is LibraryException.SourceFailed, is java.io.IOException ->
        "The selected file could not be read."
    is LibraryException.Storage ->
        "Storage error. Check free space and try again." + errorDetail(error.detail)
    is LibraryException.NoRoomToUpgrade ->
        "There is not enough free space to upgrade your library: " +
            "${OfflineArticleText.bytes(error.neededBytes.toLong())} is needed and " +
            "${OfflineArticleText.bytes(error.freeBytes.toLong())} is free. " +
            "Your packs are untouched."
    is LibraryException.InvalidInput -> "That request was not valid."
    is LibraryException.Network ->
        "The download failed. Check your connection and try again; it will resume."
    is LibraryException.Cancelled -> "Download paused. Choose Resume to continue."
    is LibraryException.SearchNeedsRebuild -> SEARCH_NEEDS_REBUILD
    is LibraryException.CatalogRejected ->
        "The official pack list failed its signature check, so it was not used."
    // UPD-004: another format version is named, never called damage.
    is LibraryException.NeedsNewerApp ->
        "This pack was made for a newer version of Foundation Library. Update the app to use " +
            "it. Nothing was changed."
    is LibraryException.LibraryNeedsNewerApp ->
        "Your offline library was saved by a newer version of Foundation Library. Update the " +
            "app to open it. Nothing was changed."
    is LibraryException.FormatNoLongerSupported ->
        "This pack uses an older format this version of Foundation Library no longer reads. " +
            "Install a current copy of it. Nothing was changed."
    else -> {
        report(error)
        "Something went wrong with the offline pack."
    }
}

/** Logs the exception's type, message and stack to logcat. */
/** The length the document's provider lists, if it says. */
private fun documentSize(context: Context, uri: Uri): Long? =
    try {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)
            ?.use { if (it.moveToFirst() && !it.isNull(0)) it.getLong(0) else null }
    } catch (error: Exception) {
        error.rethrowIfCancelled()
        null
    }

internal fun logUnexpectedPackError(error: Throwable) {
    Log.w("FoundationLibrary", "Unexpected error shown as a generic pack error", error)
}

private fun formatBytes(bytes: ULong): String {
    val mib = bytes.toDouble() / (1024 * 1024)
    return if (mib >= 1) "%.1f MB".format(mib) else "${bytes} bytes"
}

/** What a pack holds, in a few words. */
internal fun packContents(kind: PackKind, articles: ULong, images: ULong): String = when (kind) {
    PackKind.ARTICLES -> if (articles == 1uL) "1 article" else "$articles articles"
    PackKind.IMAGES -> if (images == 1uL) "1 image for article packs" else "$images images for article packs"
}

/**
 * Pack manager for Settings › Wikipedia & Offline Data (MOBPACK-002):
 * import a `.wpack` with the system document picker, review its verified
 * status before installing, and remove packs. Every installed pack is
 * searched (ADR 0012); image volumes hold the images article packs share.
 * A folder of packs is confirmed once and installed pack by pack.
 */
@Composable
fun OfflinePacksSection(
    listFolder: (suspend (Uri) -> List<FolderPackFile>)? = null,
    modifier: Modifier = Modifier,
    /** The page's own controls, scrolled with the list above it. */
    header: @Composable ColumnScope.() -> Unit = {},
    /** The page's closing words, the last row of the list. */
    footer: @Composable ColumnScope.() -> Unit = {},
    /** A pack to scroll to and show the volumes of, then [onPackFocused]. */
    focusPack: String? = null,
    onPackFocused: () -> Unit = {},
) {
    val context = LocalContext.current
    val readFolder: suspend (Uri) -> List<FolderPackFile> =
        listFolder ?: { tree -> listFolderPacks(context, tree) }
    val scope = rememberCoroutineScope()
    var library by remember { mutableStateOf<RustOfflineLibrary?>(null) }
    var unavailable by remember { mutableStateOf(false) }
    var packs by remember { mutableStateOf<List<LibraryPack>>(emptyList()) }
    var legacy by remember { mutableStateOf(false) }
    var searchState by remember { mutableStateOf(SearchIndexState.READY) }
    var rebuildProgress by remember { mutableStateOf<Pair<Long, Long>?>(null) }
    val cancelRebuild = remember { AtomicBoolean(false) }
    var stoppingRebuild by remember { mutableStateOf(false) }
    var confirmLegacy by remember { mutableStateOf(false) }
    // False until the first listing, so "No offline packs" does not flash up while it loads.
    var packsListed by remember { mutableStateOf(false) }
    // What this screen is doing; see [busy] for what holds its buttons.
    var working by remember { mutableStateOf(false) }
    // REM-014: official volume downloads, by lineage -> catalog pack ID (null: not listed yet).
    var volumeIds by remember { mutableStateOf<Map<String, String?>>(emptyMap()) }
    var catalogTick by remember { mutableStateOf(0) }
    var volumeRequest by remember { mutableStateOf<String?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    // The message, when it says something went wrong.
    var failure by remember { mutableStateOf<String?>(null) }
    var confirmRemove by remember { mutableStateOf<LibraryPack?>(null) }
    // A removal and its result belong to the process (PackRemovalRun): they
    // are shown again when this screen is.
    val removal by PackRemovalRun.state.collectAsState()
    val busy = working || removal.removing != null
    var pendingReview by remember { mutableStateOf<PackReview?>(null) }
    // The person said yes to it and it is being installed.
    var installing by remember { mutableStateOf(false) }
    // Trust of the pack being imported: Not yet checked while Rust verifies
    // it, Verification failed if it was rejected, cleared otherwise.
    var importTrust by remember { mutableStateOf<PackTrust?>(null) }
    var decision by remember { mutableStateOf<CompletableDeferred<Boolean>?>(null) }

    fun failed(error: Throwable): String = packErrorMessage(error).also { failure = it }

    suspend fun refresh(lib: RustOfflineLibrary) {
        val listing = android.os.SystemClock.elapsedRealtime()
        packs = lib.listPacks()
        Log.i(
            "FoundationLibrary",
            "Listed ${packs.size} packs in ${android.os.SystemClock.elapsedRealtime() - listing} ms",
        )
        legacy = lib.hasLegacyPacks()
        searchState = lib.searchState()
        packsListed = true
    }

    LaunchedEffect(library, packs, catalogTick) {
        val lib = library ?: return@LaunchedEffect
        val lineages = packs.flatMap { it.repairActions }
            .filter { it.kind == RepairKind.DOWNLOAD_OFFICIAL_VOLUME }.map { it.lineage }.distinct()
        volumeIds = lineages.associateWith { runCatching { lib.officialVolumePackId(it) }.getOrNull() }
    }

    val upgrade by OfflineLibraryHolder.upgrade.collectAsState()
    val generation by OfflineLibraryHolder.generation.collectAsState()
    LaunchedEffect(generation) {
        try {
            val lib = OfflineLibraryHolder.get(context)
            library = lib
            refresh(lib)
        } catch (error: LinkageError) {
            // Debug builds without libwiki_ffi.so packaged in jniLibs.
            unavailable = true
        } catch (_: LibraryException.NoRoomToUpgrade) {
            // The card below says so, with the sizes.
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = failed(error)
        }
    }

    // The chosen document survives the app being killed while the picker is
    // open (found on the A54, 2026-11-30: Android's low-memory killer stopped
    // the app; the restored app got the result before its library was
    // loaded and dropped it). It is imported once the library is ready.
    var pendingImport by rememberSaveable { mutableStateOf<String?>(null) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) pendingImport = uri.toString()
    }

    fun import(lib: RustOfflineLibrary, uri: Uri) {
        scope.launch {
            working = true
            importTrust = PackTrust.NOT_YET_CHECKED
            message = "Verifying pack…"
            message = try {
                val size = withContext(Dispatchers.IO) { documentSize(context, uri) }
                val installed = context.contentResolver.openInputStream(uri)?.use { input ->
                    readingWholeFile(input, size) { whole ->
                        // A batch of one: searches are told it is installing.
                        lib.batch {
                            lib.importPack(whole) { review ->
                                val answer = CompletableDeferred<Boolean>()
                                decision = answer
                                pendingReview = review
                                answer.await()
                            }
                        }
                    }
                } ?: throw java.io.IOException("unreadable document")
                importTrust = null
                refresh(lib)
                when (installed.kind) {
                    PackKind.ARTICLES ->
                        "Installed ${installed.packId}. Its articles are now in offline search."
                    PackKind.IMAGES -> "Installed the image volume ${installed.packId}."
                }
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                importTrust = if (error is LibraryException.VerificationFailed) {
                    PackTrust.VERIFICATION_FAILED
                } else {
                    null
                }
                failed(error)
            } finally {
                pendingReview = null
                installing = false
                decision = null
                working = false
            }
        }
    }

    // Folder import. The chosen folder is kept in saved state until it is
    // installed or cancelled, and read again whenever this section is
    // recreated: it survives the app being killed while the picker is open,
    // and the activity being recreated (a split-screen resize, a font or
    // language change), whether the folder is being read, its "Install N
    // packs?" question is shown, or the notification question is open. Its
    // listing is not saveable and is redone.
    var chosenFolder by rememberSaveable { mutableStateOf<String?>(null) }
    // The user accepted the install and the notification question is open.
    var folderAccepted by rememberSaveable { mutableStateOf(false) }
    var noticeAnswered by rememberSaveable { mutableStateOf(false) }
    var folderFiles by remember { mutableStateOf<List<FolderPackFile>?>(null) }
    // The run itself belongs to the process (FolderImportRun), so it goes on
    // when the user switches apps; this screen only shows it.
    val folderRun by FolderImportRun.state.collectAsState()
    val folderRunning = folderRun.running
    val folderPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) {
            folderAccepted = false
            noticeAnswered = false
            chosenFolder = uri.toString()
        }
    }

    fun forgetFolder() {
        chosenFolder = null
        folderFiles = null
        folderAccepted = false
        noticeAnswered = false
    }

    // Keyed on the folder, which only changes as this effect's last step, so
    // the effect never cancels its own listing (found on the A54, 2026-12-07:
    // an effect that cleared its own key ended every folder import in
    // "Something went wrong").
    LaunchedEffect(library, chosenFolder) {
        library ?: return@LaunchedEffect
        val tree = chosenFolder?.let(Uri::parse) ?: return@LaunchedEffect
        folderFiles = null
        message = "Reading the folder…"
        val files = try {
            readFolder(tree)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            if (error is kotlinx.coroutines.CancellationException) throw error
            message = failed(error)
            forgetFolder()
            return@LaunchedEffect
        }
        if (files.isEmpty()) {
            message = "That folder has no .wpack files."
            forgetFolder()
        } else {
            message = null
            folderFiles = files
        }
    }

    fun startFolder(lib: RustOfflineLibrary, tree: Uri, files: List<FolderPackFile>) {
        importTrust = null
        message = null
        forgetFolder()
        if (!FolderImportRun.start(context, lib, tree, files)) {
            message = "A folder import is already running."
        }
    }

    // Update all: the review is open, or what it approved waits for the
    // notification question. Both survive the activity being recreated.
    var reviewingUpdates by rememberSaveable { mutableStateOf(false) }
    var approvedUpdates by rememberSaveable { mutableStateOf<ArrayList<String>?>(null) }
    var updateBlocked by remember { mutableStateOf<String?>(null) }

    fun startUpdates(approved: List<String>) {
        approvedUpdates = null
        message = null
        importTrust = null
        if (!FolderImportRun.startUpdates(context, approved.mapNotNull(PackUpdateItem::decode))) {
            message = "A folder import is already running."
        }
    }

    // Android 13+: ask to show the import's progress notification. The import
    // starts whatever the answer; without it the notification is hidden.
    val noticePermission = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { _ ->
        if (folderAccepted) noticeAnswered = true
        approvedUpdates?.let(::startUpdates)
    }

    fun updateAll(items: List<PackUpdateItem>) {
        reviewingUpdates = false
        val approved = ArrayList(items.map { it.encode() })
        if (FolderImportNotices.mayNotify(context) ||
            android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU
        ) {
            startUpdates(approved)
        } else {
            approvedUpdates = approved
            noticePermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    // Starts the accepted folder once the question is answered and, after a
    // recreation, once the folder has been read again.
    LaunchedEffect(library, folderFiles, noticeAnswered) {
        val lib = library ?: return@LaunchedEffect
        val tree = chosenFolder?.let(Uri::parse) ?: return@LaunchedEffect
        val files = folderFiles ?: return@LaunchedEffect
        if (folderAccepted && noticeAnswered) startFolder(lib, tree, files)
    }

    fun importFolder(lib: RustOfflineLibrary, tree: Uri, files: List<FolderPackFile>) {
        if (FolderImportNotices.mayNotify(context) ||
            android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU
        ) {
            startFolder(lib, tree, files)
        } else {
            folderAccepted = true
            noticePermission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    LaunchedEffect(Unit) {
        FolderImportRun.restore(context)
        PackRemovalRun.restore(context)
    }

    // A removal ended, perhaps while this screen was away.
    LaunchedEffect(library, removal.finished) {
        val lib = library ?: return@LaunchedEffect
        if (removal.finished == 0) return@LaunchedEffect
        try {
            refresh(lib)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = failed(error)
        }
    }

    // Refresh the list when a run finishes, even one started before this
    // screen was opened, and as an Update all moves from pack to pack.
    val updatedSoFar = folderRun.progress?.first.takeIf { folderRun.update != null }
    // The last pack of a batch shows while its search merge still runs.
    val finishing = folderRun.finishing != null
    LaunchedEffect(library, folderRun.finished, updatedSoFar, finishing) {
        val lib = library ?: return@LaunchedEffect
        if (folderRun.finished > 0 || updatedSoFar != null || finishing) refresh(lib)
    }

    LaunchedEffect(library, pendingImport) {
        val lib = library ?: return@LaunchedEffect
        val uri = pendingImport?.let(Uri::parse) ?: return@LaunchedEffect
        pendingImport = null
        import(lib, uri)
    }

    val official = library?.let { lib ->
        rememberOfficialPacks(
            lib,
            enabled = !busy && !folderRunning,
            onInstalled = { refresh(lib) },
            volumeRequest = volumeRequest,
            onVolumeRequestConsumed = { volumeRequest = null },
            onCatalogChanged = { catalogTick += 1 },
            reload = Triple(folderRun.finished, updatedSoFar, finishing),
        )
    }

    fun rebuild() {
        val lib = library ?: return
        scope.launch {
            working = true
            message = null
            cancelRebuild.set(false)
            rebuildProgress = 0L to 0L
            message = try {
                val result = lib.rebuildSearch(cancelRebuild::get) { done, total ->
                    rebuildProgress = done to total
                }
                refresh(lib)
                "Search rebuilt: ${result.articles} articles are searchable." +
                    if (result.damagedPacks.isEmpty()) {
                        ""
                    } else {
                        " ${result.damagedPacks.size} pack(s) could not be read and " +
                            "are now marked damaged; import them again to restore them."
                    }
            } catch (error: CancellationException) {
                throw error
            } catch (_: LibraryException.Cancelled) {
                "Search rebuild canceled."
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                failed(error)
            } finally {
                rebuildProgress = null
                stoppingRebuild = false
                working = false
            }
        }
    }

    var chosenFilter by rememberSaveable { mutableStateOf(PackFilter.ALL) }
    val catalog = official?.catalog
    val updates = packUpdates(catalog)
    val filterShown = packs.isNotEmpty() || articlePacks(catalog).isNotEmpty()
    val filter = if (filterShown) chosenFilter else PackFilter.ALL
    val importOwed = folderRun.unfinished ||
        (folderRun.failedTree != null && folderRun.failed.isNotEmpty())
    val attention = if (unavailable) {
        emptyList()
    } else {
        packAttention(
            verifying = busy && importTrust == PackTrust.NOT_YET_CHECKED,
            importing = folderRunning,
            // No updates card while an Update all downloads them.
            downloading = official?.progress != null || (folderRunning && folderRun.update != null),
            rebuilding = rebuildProgress != null,
            importOwed = importOwed,
            searchStale = searchProblem(searchState) != null,
            updates = updates.size,
        )
    }
    val verifying = PackAttention.VERIFYING in attention
    val listState = rememberLazyListState()
    val canImport = library != null && !busy && !folderRunning

    // The pack whose volumes were asked for: kept after the focus request is
    // consumed, for its row, which may only be composed after the scroll.
    var volumesOpenFor by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(focusPack, packsListed) {
        val digest = focusPack ?: return@LaunchedEffect
        if (!packsListed) return@LaunchedEffect
        val row = packs.indexOfFirst { it.digest == digest }
        if (row >= 0) {
            volumesOpenFor = digest
            // The Updates tab does not list installed packs.
            if (chosenFilter == PackFilter.UPDATES) chosenFilter = PackFilter.ALL
            // Above the row: header, title, the cards, the filter when
            // shown, the import actions and the "Installed packs" heading.
            listState.scrollToItem(2 + attention.size + (if (filterShown) 1 else 0) + 2 + row)
        }
        onPackFocused()
    }

    DockedList(
        modifier = modifier,
        state = listState,
        notice = {
            RemovalNotice(removal.removing?.name, removal.outcome) {
                PackRemovalRun.dismiss(context)
            }
        },
        dock = {
            if (!unavailable) {
                InkButton(
                    onClick = { folderPicker.launch(null) },
                    enabled = canImport,
                    modifier = Modifier.fillMaxWidth(),
                    icon = AppIcons.Folder,
                ) { Text("Import a folder of packs") }
            }
        },
        footer = { Column { footer() } },
    ) {
        item(key = "header") { Column { header() } }
        item(key = "title") {
            Column(Modifier.padding(top = 20.dp)) {
                GroupHeading("Offline packs", Modifier.semantics { heading() })
                if (packsListed) {
                    Note(
                        packSummary(packs.size, packs.sumOf { it.bytes.toLong() }),
                    )
                }
                if (unavailable) {
                    Text("Offline packs are not available in this build (the shared Rust library is missing).")
                }
                upgrade?.let {
                    // It keeps the screen on while it is composed.
                    KeepComposed()
                    LibraryUpgradeCard(
                        it,
                        onRetry = OfflineLibraryHolder::retry,
                        modifier = Modifier.padding(top = 16.dp),
                    )
                }
            }
        }
        itemsIndexed(attention, key = { _, item -> "attention-${item.name}" }) { index, item ->
            // One hero card; the upgrade card takes its place while it shows.
            val hero = index == 0 && upgrade == null
            AttentionCard(hero, Modifier.padding(top = 16.dp)) {
                when (item) {
                    PackAttention.VERIFYING -> {
                        AttentionTitle(message ?: "Verifying pack…")
                        val description = "Verifying pack"
                        ThinProgress(null, Modifier.semantics { contentDescription = description })
                        PackTrustBadge(PackTrust.NOT_YET_CHECKED)
                    }
                    PackAttention.IMPORTING -> if (folderRun.finishing != null) {
                        FinishingProgress(folderRun, hero) { FolderImportRun.requestStop(context) }
                    } else if (folderRun.update != null) {
                        UpdateProgress(folderRun, hero) { FolderImportRun.requestStop(context) }
                    } else {
                        folderRun.message?.let { AttentionTitle(it) }
                        ThinProgress(
                            folderRun.progress?.let { (done, total) ->
                                if (total > 0) done.toFloat() / total else 0f
                            },
                            Modifier.semantics { contentDescription = "Folder import progress" },
                        )
                        Text(
                            "The import goes on if you switch to another app.",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        SecondaryAction(
                            hero,
                            onClick = { FolderImportRun.requestStop(context) },
                            enabled = !folderRun.stopping,
                            modifier = Modifier.fillMaxWidth(),
                            icon = AppIcons.Stop,
                        ) {
                            Text(if (folderRun.stopping) "Stopping after this pack…" else "Stop after this pack")
                        }
                    }
                    PackAttention.DOWNLOADING -> official?.let { packsState ->
                        packsState.progress?.let { DownloadStatus(it, hero, packsState.cancel) }
                    }
                    PackAttention.REBUILDING -> rebuildProgress?.let { (done, total) ->
                        AttentionTitle(
                            when {
                                stoppingRebuild -> "Stopping search rebuild…"
                                total == 0L -> "Preparing to rebuild search…"
                                else -> "Rebuilding search: $done of $total articles"
                            },
                        )
                        ThinProgress(
                            if (total == 0L) null else done.toFloat() / total,
                            Modifier.semantics { contentDescription = "Search rebuild progress" },
                        )
                        SecondaryAction(
                            hero,
                            enabled = !stoppingRebuild,
                            icon = AppIcons.Stop,
                            onClick = {
                                cancelRebuild.set(true)
                                stoppingRebuild = true
                            },
                        ) { Text("Cancel rebuild") }
                    }
                    PackAttention.UNFINISHED_IMPORT -> {
                        folderRun.message?.let { ResultLines(it, error = true) }
                        val owedUpdate = folderRun.update
                        if (owedUpdate != null) {
                            UpdateOwedControls(
                                owedUpdate,
                                enabled = library != null && !busy && official?.busy != true,
                                onResume = { FolderImportRun.retry(context) },
                                onForget = { FolderImportRun.forget(context) },
                                primary = hero,
                            )
                        } else FolderImportControls(
                            run = folderRun,
                            libraryReady = library != null,
                            busy = busy,
                            onRetryFailed = {
                                val tree = folderRun.failedTree
                                if (tree != null) library?.let { importFolder(it, tree, folderRun.failed) }
                            },
                            onRetry = { FolderImportRun.retry(context) },
                            onForget = { FolderImportRun.forget(context) },
                            onChooseAgain = { folderPicker.launch(null) },
                            primary = hero,
                        )
                    }
                    PackAttention.SEARCH -> searchProblem(searchState)?.let { problem ->
                        AttentionTitle("Search needs rebuilding")
                        Text(
                            "$problem Articles can still be opened. Rebuilding reads every installed " +
                                "pack again, with no network; it can take a few minutes.",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        AttentionAction(hero, onClick = { rebuild() }, enabled = !busy && !folderRunning) {
                            Text("Rebuild search")
                        }
                    }
                    PackAttention.UPDATES -> {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            NoticeDot()
                            Text("Update ready", style = MaterialTheme.typography.labelMedium)
                        }
                        AttentionTitle(
                            if (updates.size == 1) {
                                "1 pack has a new version"
                            } else {
                                "${updates.size} packs have new versions"
                            },
                        )
                        Text(
                            "${formatStorage(updateBytes(updates))} to download",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        updateBlocked?.let { ErrorLine(it) }
                        val folderOwed = importOwed && folderRun.update == null
                        if (updates.size > 1 && folderOwed) {
                            Text(
                                stringResource(R.string.update_all_import_owed),
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                        UpdatesActions(
                            hero,
                            count = updates.size,
                            canUpdateAll = library != null && !busy && !folderRunning &&
                                official?.busy != true && !folderOwed,
                            onUpdateAll = {
                                updateBlocked = null
                                official?.whenAllowed?.invoke({ updateBlocked = it }) {
                                    reviewingUpdates = true
                                }
                            },
                            onShow = {
                                chosenFilter = PackFilter.UPDATES
                                // To the filter: the header, the title and these cards are above it.
                                scope.launch { listState.animateScrollToItem(2 + attention.size) }
                            },
                        )
                    }
                }
            }
        }
        if (unavailable) return@DockedList
        if (filterShown) {
            item(key = "filter") {
                PackFilterBar(filter, { chosenFilter = it }, Modifier.padding(top = 16.dp))
            }
        }
        item(key = "actions") {
            Column(Modifier.padding(top = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                PaperButton(
                    onClick = { picker.launch(arrayOf("*/*")) },
                    enabled = canImport,
                    modifier = Modifier.fillMaxWidth(),
                    icon = AppIcons.FileAdd,
                ) { Text("Import a .wpack file") }
                Text(
                    "Custom packs are checked for integrity before installing. They are never " +
                        "shown as coming from a verified publisher.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (!verifying) {
                    importTrust?.let { PackTrustBadge(it) }
                    message?.let { ResultCard(it, error = it == failure) }
                }
                // A stopped import's offer is not hidden by a later message.
                if ((message == null || folderRun.resumable) && !folderRunning && !importOwed) {
                    folderRun.message?.let {
                        ResultCard(
                            it,
                            error = folderRun.troubled,
                            onDismiss = { FolderImportRun.dismissResult(context) }
                                .takeIf { folderRun.result },
                            onContinue = {
                                message = null
                                FolderImportRun.retry(context)
                            }.takeIf { folderRun.resumable },
                            continueEnabled = library != null && !busy,
                        )
                    }
                }
                if (folderRun.searchDeferred) {
                    PaperButton(
                        onClick = { FolderImportRun.finishNow(context) },
                        enabled = library != null && !busy,
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text(stringResource(R.string.finishing_now)) }
                }
                // A merge no job shows: after a single install or removal,
                // or one left over from before the app started.
                if (!folderRunning) {
                    library?.let { lib ->
                        val preparation by lib.searchPreparation.collectAsState()
                        SearchPreparationNote(preparation)
                    }
                }
                // Its own section, which says this, is filtered out.
                if (filter == PackFilter.INSTALLED) official?.message?.let { ErrorText(it) }
            }
        }
        if (filter != PackFilter.UPDATES) {
            if (packs.isEmpty() && library != null && packsListed) {
                item(key = "none") {
                    Text("No offline packs are installed.", Modifier.padding(top = 16.dp))
                }
            }
            if (packs.isNotEmpty()) {
                item(key = "installed-head") {
                    GroupHeading(
                        "Installed packs",
                        Modifier.semantics { heading() }.padding(top = 8.dp, bottom = 10.dp),
                    )
                }
            }
            itemsIndexed(packs, key = { _, pack -> "installed-${pack.digest}" }) { index, pack ->
                CardRow(first = index == 0, last = index == packs.lastIndex) {
                    InstalledPackStatus(pack)
                    // The two disclosures follow each other with no space
                    // between: their 48 dp targets are space enough.
                    Column {
                        if (pack.kind == PackKind.ARTICLES) {
                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                ImageVolumesStatus(
                                    pack,
                                    volumeIds,
                                    canImport,
                                    onPickFile = { picker.launch(arrayOf("*/*")) },
                                    onDownload = { volumeRequest = it },
                                    progress = official?.progress,
                                    showVolumes = pack.digest == volumesOpenFor,
                                )
                            }
                        }
                        if (pack.kind == PackKind.ARTICLES && pack.available) {
                            PackNoticesToggle(library, pack.digest, pack.packId)
                        }
                    }
                    // What changes the pack comes after what only shows it.
                    DangerButton(
                        enabled = !busy && !folderRunning,
                        icon = Icons.Filled.Delete,
                        onClick = { confirmRemove = pack },
                        modifier = Modifier.semantics { contentDescription = "Remove ${pack.packId}…" },
                    ) {
                        Text(
                            if (removal.removing?.digest == pack.digest) {
                                stringResource(R.string.pack_removing_button)
                            } else {
                                "Remove…"
                            },
                        )
                    }
                }
            }
        }
        if (legacy) {
            item(key = "legacy") {
                AttentionCard(hero = false, Modifier.padding(top = 16.dp)) {
                    AttentionTitle("Packs in the old format")
                    Text(
                        "Packs installed by an earlier version of the app are still on this " +
                            "storage. This version does not read them: install current copies, " +
                            "then remove these to free the space.",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    DangerButton(
                        enabled = !busy && !folderRunning,
                        icon = Icons.Filled.Delete,
                        onClick = { confirmLegacy = true },
                    ) { Text("Remove old packs…") }
                }
            }
        }
        if (official != null && filter != PackFilter.INSTALLED) {
            officialPackItems(official, updatesOnly = filter == PackFilter.UPDATES)
        }
    }

    if (confirmLegacy) {
        AppDialog(
            onDismissRequest = { confirmLegacy = false },
            title = "Remove the old packs?",
            text = "Every pack in the old format is deleted. Installed packs, saved articles " +
                "with their images, bookmarks and history are kept.",
            confirmButton = {
                DangerButton(onClick = {
                    confirmLegacy = false
                    val lib = library ?: return@DangerButton
                    scope.launch {
                        working = true
                        message = try {
                            lib.removeLegacyPacks()
                            refresh(lib)
                            "Removed the packs in the old format."
                        } catch (error: Exception) {
                            error.rethrowIfCancelled()
                            failed(error)
                        } finally {
                            working = false
                        }
                    }
                }) { Text("Remove") }
            },
            dismissButton = { PaperButton(onClick = { confirmLegacy = false }) { Text("Cancel") } },
        )
    }

    confirmRemove?.let { pack ->
        AppDialog(
            onDismissRequest = { confirmRemove = null },
            title = "Remove this pack?",
            name = pack.packId,
            text = when (pack.kind) {
                PackKind.ARTICLES ->
                    "Its articles will no longer be available offline. Bookmarks and " +
                        "history are kept. You can install the pack again later."
                PackKind.IMAGES ->
                    "Its images will no longer be shown. It can be removed only when no " +
                        "installed article pack uses it."
            },
            confirmButton = {
                DangerButton(onClick = {
                    confirmRemove = null
                    val lib = library ?: return@DangerButton
                    message = null
                    PackRemovalRun.start(context, pack.digest, pack.packId) {
                        lib.removePack(pack.digest)
                    }
                }) { Text("Remove") }
            },
            dismissButton = { PaperButton(onClick = { confirmRemove = null }) { Text("Cancel") } },
        )
    }

    val folderToConfirm = chosenFolder?.takeUnless { folderAccepted }?.let(Uri::parse)
    val filesToConfirm = folderFiles
    if (folderToConfirm != null && filesToConfirm != null) {
        AppDialog(
            onDismissRequest = { forgetFolder() },
            title = if (filesToConfirm.size == 1) "Install 1 pack?" else "Install ${filesToConfirm.size} packs?",
            text = "Each pack is checked for integrity before it is installed, and only packs " +
                "that pass are installed. Custom packs are never shown as coming from a " +
                "verified publisher. Packs already installed are skipped.",
            confirmButton = {
                InkButton(onClick = {
                    val lib = library ?: return@InkButton
                    importFolder(lib, folderToConfirm, filesToConfirm)
                }) { Text("Install") }
            },
            dismissButton = { PaperButton(onClick = { forgetFolder() }) { Text("Cancel") } },
        )
    }

    if (reviewingUpdates && catalog != null && library != null && packsListed) {
        val plan = planUpdateAll(
            catalog,
            packs,
            freeBytes = allocatableBytes(context),
            mobileData = currentDownloadNetwork(context) == DownloadNetwork.METERED,
        )
        UpdateAllDialog(
            plan,
            onDismiss = { reviewingUpdates = false },
            // The network or the settings may have changed while it was open.
            onConfirm = {
                official?.whenAllowed?.invoke({
                    reviewingUpdates = false
                    updateBlocked = it
                }) { updateAll(plan.items) }
            },
        )
    }

    pendingReview?.let { review ->
        PackReviewDialog(review, installing) { approved ->
            installing = approved
            decision?.complete(approved)
        }
    }
}

/**
 * The install confirmation for a verified pack. Its trust status and
 * description come from Rust; only a verified status offers "Install".
 */
@Composable
fun PackReviewDialog(
    review: PackReview,
    /** It was said yes to: nothing is left to ask, and nothing can stop it. */
    installing: Boolean = false,
    onDecision: (Boolean) -> Unit,
) {
    if (installing) {
        AppDialog(
            onDismissRequest = {},
            title = stringResource(R.string.pack_installing_title, review.packId),
            confirmButton = {},
            dismissButton = {},
        ) {
            val bar = stringResource(R.string.pack_installing_title, review.packId)
            ThinProgress(null, Modifier.semantics { contentDescription = bar })
            Text(stringResource(R.string.pack_installing_explain))
        }
        return
    }
    // Defence in depth: only a verified status may be confirmed here.
    val installable = review.trust == PackTrust.CUSTOM_INTEGRITY_VERIFIED ||
        review.trust == PackTrust.VERIFIED_PUBLISHER
    AppDialog(
        onDismissRequest = { onDecision(false) },
        title = when (review.trust) {
            PackTrust.CUSTOM_INTEGRITY_VERIFIED -> "Install custom pack?"
            PackTrust.VERIFIED_PUBLISHER -> "Install official pack?"
            else -> "This pack cannot be installed"
        },
        confirmButton = {
            if (installable) {
                InkButton(onClick = { onDecision(true) }) { Text("Install") }
            }
        },
        dismissButton = {
            PaperButton(onClick = { onDecision(false) }) { Text("Cancel") }
        },
    ) {
        PackTrustBadge(review.trust)
        Text("Pack: ${review.packId} (version ${review.version})")
        Text("Wikipedia edition: ${review.project}")
        Text("Contents: ${packContents(review.kind, review.articles, review.images)}")
        Text("Size: ${formatBytes(review.declaredBytes)}")
        Text(review.licenseNotice)
        if (review.restores) {
            Text("This restores the installed copy of this pack, which is missing or damaged.")
        }
    }
}

/** How the last removal went. */
internal data class RemovalOutcome(val message: String, val failed: Boolean)

/**
 * REM-021.6: a removal and its result, over the bottom of the list: the row
 * it was asked from is gone, and the top of the list may be far away.
 */
@Composable
internal fun RemovalNotice(removing: String?, outcome: RemovalOutcome?, onDismiss: () -> Unit) {
    if (removing != null) {
        AppCard(Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.pack_removing, removing))
                val bar = stringResource(R.string.pack_removing, removing)
                ThinProgress(null, Modifier.semantics { contentDescription = bar })
                Text(
                    stringResource(R.string.pack_removing_explain),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    } else if (outcome != null) {
        AppCard(Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                ResultLines(outcome.message, error = outcome.failed)
                PaperButton(onClick = onDismiss) {
                    Text(stringResource(R.string.pack_notice_dismiss))
                }
            }
        }
    }
}

/**
 * An installed pack's name, trust, contents and, when it is not read, why
 * and what to do (REM-003: a pack that failed verification shows its failed
 * trust and is never labelled as from a verified publisher).
 */
@Composable
internal fun InstalledPackStatus(pack: LibraryPack) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    FlowRow(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.SpaceBetween,
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.padding(end = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                "${pack.packId} · version ${pack.version}",
                style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
            )
            Text(
                "${pack.project} · ${packContents(pack.kind, pack.articles, pack.images)} · " +
                    formatBytes(pack.bytes),
                style = MaterialTheme.typography.bodySmall,
                color = quiet,
            )
        }
        if (pack.condition == PackCondition.READY) CheckStatus("Ready")
    }
    if (pack.condition != PackCondition.MISSING) {
        // A good status needs its name only (TalkBack still reads why); a bad one says it all.
        PackTrustBadge(
            pack.trust,
            showDescription = pack.trust == PackTrust.VERIFICATION_FAILED ||
                pack.trust == PackTrust.NOT_YET_CHECKED,
        )
    }
    conditionNote(pack.condition)?.let { ErrorLine(it) }
}

/** What to do about an installed pack that is not read (REM-003, REM-005). */
internal fun conditionNote(condition: PackCondition): String? = when (condition) {
    PackCondition.READY -> null
    PackCondition.MISSING ->
        "This pack's file is missing, so its articles are not shown. Restore the storage it was " +
            "on, import the same pack file again to restore it, or remove the pack."
    PackCondition.FAILED_VERIFICATION ->
        "This pack failed verification with this app's publisher keys, so its articles are not " +
            "shown. It is kept so it can be checked; remove it, or install a verified copy."
    PackCondition.DAMAGED ->
        "This pack's file is damaged, so its articles are not shown. Import the same pack file " +
            "again to restore it, or remove the pack."
}

/** REM-006: shown when search is refused until its index is rebuilt. */
internal const val SEARCH_NEEDS_REBUILD =
    "Search needs rebuilding. You can still open articles. Choose Rebuild search in " +
        "Settings › Wikipedia & Offline Data."

/** Why search needs rebuilding, or null when it covers the library. */
internal fun searchProblem(state: SearchIndexState): String? = when (state) {
    SearchIndexState.READY -> null
    SearchIndexState.MISSING -> "The search index is missing."
    SearchIndexState.INCOMPATIBLE -> "The search index is not one this version of the app makes."
    SearchIndexState.STALE -> "The search index was made by an earlier version of the app."
    SearchIndexState.INCOMPLETE -> "The search index is missing some articles."
    SearchIndexState.CORRUPT -> "The search index is damaged."
}

/**
 * The buttons for a folder import that did not finish: retry the packs that
 * failed, try an unfinished import again (REM-009.3) or continue a stopped
 * one (REM-021), choose its folder again, or forget it.
 */
@Composable
internal fun FolderImportControls(
    run: FolderImportRun.State,
    libraryReady: Boolean,
    busy: Boolean,
    onRetryFailed: () -> Unit,
    onRetry: () -> Unit,
    onForget: () -> Unit,
    onChooseAgain: () -> Unit = {},
    /** On the hero card, trying again is the screen's key action. */
    primary: Boolean = false,
) {
    if (run.running) return
    if (run.failedTree != null && run.failed.isNotEmpty()) {
        val count = run.failed.size
        AttentionAction(primary, onClick = onRetryFailed, enabled = libraryReady && !busy) {
            Text(if (count == 1) "Retry the failed pack" else "Retry $count failed packs")
        }
    } else if (run.unfinished) {
        // An import left unfinished, also by an earlier process.
        AttentionAction(primary, onClick = onRetry, enabled = libraryReady && !busy) {
            Text(
                if (run.resumable) {
                    stringResource(R.string.import_continue)
                } else {
                    "Try the import again"
                },
            )
        }
    }
    if (run.chooseAgain) {
        SecondaryAction(
            primary,
            onClick = onChooseAgain,
            enabled = libraryReady && !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.import_choose_again)) }
    }
    if (run.unfinished) {
        SecondaryAction(
            primary,
            onClick = onForget,
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Forget this import") }
    }
}
