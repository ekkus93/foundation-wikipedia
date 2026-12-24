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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.unit.dp
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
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
    is LibraryException.Storage -> "Storage error. Check free space and try again."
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
    var busy by remember { mutableStateOf(false) }
    // REM-014: official volume downloads, by lineage -> catalog pack ID (null: not listed yet).
    var volumeIds by remember { mutableStateOf<Map<String, String?>>(emptyMap()) }
    var catalogTick by remember { mutableStateOf(0) }
    var volumeRequest by remember { mutableStateOf<String?>(null) }
    var message by remember { mutableStateOf<String?>(null) }
    var confirmRemove by remember { mutableStateOf<LibraryPack?>(null) }
    var pendingReview by remember { mutableStateOf<PackReview?>(null) }
    // Trust of the pack being imported: Not yet checked while Rust verifies
    // it, Verification failed if it was rejected, cleared otherwise.
    var importTrust by remember { mutableStateOf<PackTrust?>(null) }
    var decision by remember { mutableStateOf<CompletableDeferred<Boolean>?>(null) }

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
            message = packErrorMessage(error)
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
            busy = true
            importTrust = PackTrust.NOT_YET_CHECKED
            message = "Verifying pack…"
            message = try {
                val size = withContext(Dispatchers.IO) { documentSize(context, uri) }
                val installed = context.contentResolver.openInputStream(uri)?.use { input ->
                    readingWholeFile(input, size) { whole ->
                        lib.importPack(whole) { review ->
                            val answer = CompletableDeferred<Boolean>()
                            decision = answer
                            pendingReview = review
                            answer.await()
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
                packErrorMessage(error)
            } finally {
                pendingReview = null
                decision = null
                busy = false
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
            message = packErrorMessage(error)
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

    // Android 13+: ask to show the import's progress notification. The import
    // starts whatever the answer; without it the notification is hidden.
    val noticePermission = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { _ ->
        if (folderAccepted) noticeAnswered = true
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

    LaunchedEffect(Unit) { FolderImportRun.restore(context) }

    // Refresh the list when a run finishes, even one started before this
    // screen was opened.
    LaunchedEffect(library, folderRun.finished) {
        val lib = library ?: return@LaunchedEffect
        if (folderRun.finished > 0) refresh(lib)
    }

    LaunchedEffect(library, pendingImport) {
        val lib = library ?: return@LaunchedEffect
        val uri = pendingImport?.let(Uri::parse) ?: return@LaunchedEffect
        pendingImport = null
        import(lib, uri)
    }

    Text("Offline packs", style = MaterialTheme.typography.titleMedium)
    if (unavailable) {
        Text("Offline packs are not available in this build (the shared Rust library is missing).")
        return
    }
    Spacer(Modifier.height(4.dp))
    upgrade?.let {
        LibraryUpgradeCard(it, onRetry = OfflineLibraryHolder::retry)
        Spacer(Modifier.height(10.dp))
    }
    InkButton(
        onClick = { picker.launch(arrayOf("*/*")) },
        enabled = library != null && !busy && !folderRunning,
        modifier = Modifier.fillMaxWidth(),
        icon = AppIcons.FileAdd,
    ) { Text("Import a .wpack file") }
    Spacer(Modifier.height(10.dp))
    PaperButton(
        onClick = { folderPicker.launch(null) },
        enabled = library != null && !busy && !folderRunning,
        modifier = Modifier.fillMaxWidth(),
        icon = AppIcons.Folder,
    ) { Text("Import a folder of packs") }
    if (folderRunning) {
        PaperButton(
            onClick = { FolderImportRun.requestStop(context) },
            enabled = !folderRun.stopping,
            modifier = Modifier.fillMaxWidth(),
        ) { Text(if (folderRun.stopping) "Stopping after this pack…" else "Stop after this pack") }
        Text(
            "The import goes on if you switch to another app.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
    FolderImportControls(
        run = folderRun,
        libraryReady = library != null,
        busy = busy,
        onRetryFailed = {
            val tree = folderRun.failedTree
            if (tree != null) library?.let { importFolder(it, tree, folderRun.failed) }
        },
        onRetry = { FolderImportRun.retry(context) },
        onForget = { FolderImportRun.forget(context) },
    )
    Text(
        "Custom packs are checked for integrity before installing. They are never shown as " +
            "coming from a verified publisher.",
        style = MaterialTheme.typography.bodySmall,
    )
    importTrust?.let { PackTrustBadge(it) }
    message?.let { Text(it) }
    if (message == null) folderRun.message?.let { Text(it) }
    if (packs.isEmpty() && library != null && packsListed) {
        Text("No offline packs are installed.")
    }
    for (pack in packs) {
        Column(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            InstalledPackStatus(pack)
            if (pack.kind == PackKind.ARTICLES) {
                ImageAvailabilityText.summary(pack.textInstalled, pack.imagesComplete)?.let {
                    Text(it, style = MaterialTheme.typography.bodyMedium)
                }
                for (line in ImageAvailabilityText.volumeLines(pack.volumes)) {
                    Text(line, style = MaterialTheme.typography.bodyMedium)
                }
                for (action in pack.repairActions) {
                    if (ImageAvailabilityText.usesFilePicker(action.kind)) {
                        PaperButton(
                            onClick = { picker.launch(arrayOf("*/*")) },
                            enabled = library != null && !busy && !folderRunning,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(ImageAvailabilityText.actionLabel(action)) }
                    } else {
                        val packId = volumeIds[action.lineage]
                        PaperButton(
                            onClick = { volumeRequest = packId },
                            enabled = packId != null && library != null && !busy && !folderRunning,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(ImageAvailabilityText.actionLabel(action)) }
                        if (packId == null) {
                            Text(
                                ImageAvailabilityText.REFRESH_CATALOG_HINT,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                DangerButton(
                    enabled = !busy && !folderRunning,
                    icon = Icons.Filled.Delete,
                    onClick = { confirmRemove = pack },
                    modifier = Modifier.semantics { contentDescription = "Remove ${pack.packId}…" },
                ) { Text("Remove…") }
            }
            if (pack.kind == PackKind.ARTICLES && pack.available) {
                PackNoticesToggle(library, pack.digest, pack.packId)
            }
        }
    }
    searchProblem(searchState)?.let { problem ->
        Column(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            Text("Search needs rebuilding", style = MaterialTheme.typography.titleSmall)
            Text(
                "$problem Articles can still be opened. Rebuilding reads every installed pack " +
                    "again, with no network; it can take a few minutes.",
                style = MaterialTheme.typography.bodyMedium,
            )
            val progress = rebuildProgress
            if (progress != null) {
                val (done, total) = progress
                Text(
                    when {
                        stoppingRebuild -> "Stopping search rebuild…"
                        total == 0L -> "Preparing to rebuild search…"
                        else -> "Rebuilding search: $done of $total articles"
                    },
                )
                PaperButton(enabled = !stoppingRebuild, onClick = {
                    cancelRebuild.set(true)
                    stoppingRebuild = true
                }) { Text("Cancel rebuild") }
            } else PaperButton(
                enabled = !busy && !folderRunning,
                onClick = {
                    val lib = library ?: return@PaperButton
                    scope.launch {
                        busy = true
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
                            packErrorMessage(error)
                        } finally {
                            rebuildProgress = null
                            stoppingRebuild = false
                            busy = false
                        }
                    }
                },
            ) { Text("Rebuild search") }
        }
    }
    if (legacy) {
        Column(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
            Text("Packs in the old format", style = MaterialTheme.typography.titleSmall)
            Text(
                "Packs installed by an earlier version of the app are still on this storage. " +
                    "This version does not read them: install current copies, then remove " +
                    "these to free the space.",
                style = MaterialTheme.typography.bodyMedium,
            )
            DangerButton(
                enabled = !busy && !folderRunning,
                icon = Icons.Filled.Delete,
                onClick = { confirmLegacy = true },
            ) { Text("Remove old packs…") }
        }
    }
    if (confirmLegacy) {
        AlertDialog(
            modifier = Modifier.focusRing(),
            onDismissRequest = { confirmLegacy = false },
            title = { Text("Remove the old packs?") },
            text = {
                Text(
                    "Every pack in the old format is deleted. Installed packs, saved articles " +
                        "with their images, bookmarks and history are kept.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmLegacy = false
                    val lib = library ?: return@TextButton
                    scope.launch {
                        busy = true
                        message = try {
                            lib.removeLegacyPacks()
                            refresh(lib)
                            "Removed the packs in the old format."
                        } catch (error: Exception) {
                            error.rethrowIfCancelled()
                            packErrorMessage(error)
                        } finally {
                            busy = false
                        }
                    }
                }) { Text("Remove") }
            },
            dismissButton = { TextButton(onClick = { confirmLegacy = false }) { Text("Cancel") } },
        )
    }

    confirmRemove?.let { pack ->
        AlertDialog(
            modifier = Modifier.focusRing(),
            onDismissRequest = { confirmRemove = null },
            title = { Text("Remove ${pack.packId}?") },
            text = {
                Text(
                    when (pack.kind) {
                        PackKind.ARTICLES ->
                            "Its articles will no longer be available offline. Bookmarks and " +
                                "history are kept. You can install the pack again later."
                        PackKind.IMAGES ->
                            "Its images will no longer be shown. It can be removed only when no " +
                                "installed article pack uses it."
                    },
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmRemove = null
                    val lib = library ?: return@TextButton
                    scope.launch {
                        busy = true
                        message = try {
                            lib.removePack(pack.digest)
                            refresh(lib)
                            "Removed ${pack.packId}."
                        } catch (error: Exception) {
                            error.rethrowIfCancelled()
                            packErrorMessage(error)
                        } finally {
                            busy = false
                        }
                    }
                }) { Text("Remove") }
            },
            dismissButton = { TextButton(onClick = { confirmRemove = null }) { Text("Cancel") } },
        )
    }

    val folderToConfirm = chosenFolder?.takeUnless { folderAccepted }?.let(Uri::parse)
    val filesToConfirm = folderFiles
    if (folderToConfirm != null && filesToConfirm != null) {
        AlertDialog(
            modifier = Modifier.focusRing(),
            onDismissRequest = { forgetFolder() },
            title = {
                Text(
                    if (filesToConfirm.size == 1) "Install 1 pack?" else "Install ${filesToConfirm.size} packs?",
                )
            },
            text = {
                Text(
                    "Each pack is checked for integrity before it is installed, and only packs " +
                        "that pass are installed. Custom packs are never shown as coming from a " +
                        "verified publisher. Packs already installed are skipped.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    val lib = library ?: return@TextButton
                    importFolder(lib, folderToConfirm, filesToConfirm)
                }) { Text("Install") }
            },
            dismissButton = { TextButton(onClick = { forgetFolder() }) { Text("Cancel") } },
        )
    }

    pendingReview?.let { review ->
        PackReviewDialog(review) { approved -> decision?.complete(approved) }
    }
    library?.let { lib ->
        OfficialPacksSection(
            lib,
            enabled = !busy && !folderRunning,
            onInstalled = { refresh(lib) },
            volumeRequest = volumeRequest,
            onVolumeRequestConsumed = { volumeRequest = null },
            onCatalogChanged = { catalogTick += 1 },
        )
    }
}

/**
 * The install confirmation for a verified pack. Its trust status and
 * description come from Rust; only a verified status offers "Install".
 */
@Composable
fun PackReviewDialog(review: PackReview, onDecision: (Boolean) -> Unit) {
    // Defence in depth: only a verified status may be confirmed here.
    val installable = review.trust == PackTrust.CUSTOM_INTEGRITY_VERIFIED ||
        review.trust == PackTrust.VERIFIED_PUBLISHER
    AlertDialog(
        modifier = Modifier.focusRing(),
        onDismissRequest = { onDecision(false) },
        title = {
            Text(
                when (review.trust) {
                    PackTrust.CUSTOM_INTEGRITY_VERIFIED -> "Install custom pack?"
                    PackTrust.VERIFIED_PUBLISHER -> "Install official pack?"
                    else -> "This pack cannot be installed"
                },
            )
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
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
        },
        confirmButton = {
            if (installable) {
                TextButton(onClick = { onDecision(true) }) { Text("Install") }
            }
        },
        dismissButton = {
            TextButton(onClick = { onDecision(false) }) { Text("Cancel") }
        },
    )
}

/**
 * An installed pack's name, trust, contents and, when it is not read, why
 * and what to do (REM-003: a pack that failed verification shows its failed
 * trust and is never labelled as from a verified publisher).
 */
@Composable
internal fun InstalledPackStatus(pack: LibraryPack) {
    Text(
        "${pack.packId} · version ${pack.version}",
        style = MaterialTheme.typography.titleSmall,
    )
    if (pack.condition != PackCondition.MISSING) PackTrustBadge(pack.trust)
    Text(
        "${pack.project} · ${packContents(pack.kind, pack.articles, pack.images)} · " +
            formatBytes(pack.bytes),
    )
    conditionNote(pack.condition)?.let { note ->
        Text(
            note,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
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
 * failed, try an unfinished import again (REM-009.3), or forget it.
 */
@Composable
internal fun FolderImportControls(
    run: FolderImportRun.State,
    libraryReady: Boolean,
    busy: Boolean,
    onRetryFailed: () -> Unit,
    onRetry: () -> Unit,
    onForget: () -> Unit,
) {
    if (run.running) return
    if (run.failedTree != null && run.failed.isNotEmpty()) {
        val count = run.failed.size
        PaperButton(
            onClick = onRetryFailed,
            enabled = libraryReady && !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text(if (count == 1) "Retry the failed pack" else "Retry $count failed packs") }
    } else if (run.unfinished) {
        // An import left unfinished, also by an earlier process.
        PaperButton(
            onClick = onRetry,
            enabled = libraryReady && !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Try the import again") }
    }
    if (run.unfinished) {
        PaperButton(
            onClick = onForget,
            enabled = !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Forget this import") }
    }
}
