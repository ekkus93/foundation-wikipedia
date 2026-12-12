package org.foundationlibrary.reader

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Check
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import android.content.Context
import androidx.compose.runtime.saveable.rememberSaveable
import android.net.Uri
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
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.InstalledSnapshot
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.PackFormat
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/** One Rust library per process: it owns its data directory exclusively. */
object OfflineLibraryHolder {
    private val lock = Mutex()
    private var library: RustOfflineLibrary? = null
    private val embeddingModel = CompletableDeferred<Boolean>()
    private val background = CoroutineScope(SupervisorJob() + Dispatchers.IO)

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

    suspend fun get(context: Context): RustOfflineLibrary = testLibrary ?: lock.withLock {
        library ?: run {
            val opening = android.os.SystemClock.elapsedRealtime()
            RustOfflineLibrary.open(LibraryLocation.libraryDir(context)).also {
                val took = android.os.SystemClock.elapsedRealtime() - opening
                Log.i("FoundationLibrary", "Opened the offline library in $took ms")
            }
        }.also { opened ->
            library = opened
            // ADR 0010: load the bundled embedding model without delaying
            // the reader; chat uses keyword search until it is ready.
            val app = context.applicationContext
            background.launch {
                val loaded = EmbeddingModel.install(app, opened)
                if (!embeddingModel.isCompleted) embeddingModel.complete(loaded)
            }
            // MOBPACK-002: search covers every installed pack; open them
            // now, in the background, rather than at the first search. A
            // pack checked in full at an earlier start, with no file changed
            // since, opens without the full check again.
            background.launch {
                val started = android.os.SystemClock.elapsedRealtime()
                try {
                    val open = opened.preparePacks()
                    val took = android.os.SystemClock.elapsedRealtime() - started
                    Log.i("FoundationLibrary", "Prepared $open offline packs in $took ms")
                } catch (error: Exception) {
                    Log.w("FoundationLibrary", "Preparing offline packs failed", error)
                }
                SharedMediaMigration.start(opened)
            }
        }
    }

    /**
     * Close the library (and the on-device models beside it), run [work]
     * with nothing open, then let the next [get] reopen it wherever the
     * choice now points. Used to move the library (MOBPACK-004).
     */
    suspend fun <T> whileClosed(work: suspend () -> T): T = lock.withLock {
        library?.let { SharedMediaMigration.stop(it) }
        library?.close()
        library = null
        OnDeviceModelsHolder.forget()
        try {
            work()
        } finally {
            // Whoever kept the closed object fetches the reopened one.
            mutableGeneration.value += 1
        }
    }

    private val mutableGeneration = MutableStateFlow(0)

    /**
     * Changes each time the library is closed by [whileClosed]; a screen
     * that keeps the library (the reader) gets it again when this changes,
     * rather than calling a destroyed object (REL-002, found on the A54).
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
    is LibraryException.SnapshotActive ->
        "This pack is in use. Activate another pack before removing it."
    is LibraryException.NotInstalled -> "That pack is no longer installed."
    is LibraryException.SourceFailed, is java.io.IOException ->
        "The selected file could not be read."
    is LibraryException.Storage -> "Storage error. Check free space and try again."
    is LibraryException.InvalidInput -> "That request was not valid."
    is LibraryException.Network ->
        "The download failed. Check your connection and try again; it will resume."
    is LibraryException.Cancelled -> "Download paused. Choose Resume to continue."
    is LibraryException.CatalogRejected ->
        "The official pack list failed its signature check, so it was not used."
    // UPD-004: another format version is named, never called damage.
    is LibraryException.NeedsNewerApp ->
        "This pack was made for a newer version of Foundation Library. Update the app to use " +
            "it. Nothing was changed."
    is LibraryException.FormatNoLongerSupported ->
        "This pack uses an older format this version of Foundation Library no longer reads. " +
            "Install a current copy of it. Nothing was changed."
    else -> {
        report(error)
        "Something went wrong with the offline pack."
    }
}

/** UPD-004: why this app cannot open an installed pack, if its format is another version's. */
fun packFormatNote(format: PackFormat): String? = when (format) {
    PackFormat.CURRENT -> null
    PackFormat.NEEDS_NEWER_APP ->
        "Made for a newer version of Foundation Library: update the app to read it, or remove it."
    PackFormat.NO_LONGER_SUPPORTED ->
        "Uses an older pack format this version no longer reads: remove it and install a " +
            "current copy."
}

/** Logs the exception's type, message and stack to logcat. */
internal fun logUnexpectedPackError(error: Throwable) {
    Log.w("FoundationLibrary", "Unexpected error shown as a generic pack error", error)
}

private fun formatBytes(bytes: ULong): String {
    val mib = bytes.toDouble() / (1024 * 1024)
    return if (mib >= 1) "%.1f MB".format(mib) else "${bytes} bytes"
}

/**
 * Pack manager for Settings › Wikipedia & Offline Data (MOBPACK-002):
 * import a custom `.wpack` with the system document picker, review its
 * verified status before installing, and activate or remove packs. A
 * folder of packs is confirmed once and installed pack by pack.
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
    var packs by remember { mutableStateOf<List<InstalledSnapshot>>(emptyList()) }
    // False until the first listing, so "No offline packs" does not flash up while it loads.
    var packsListed by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    var confirmRemove by remember { mutableStateOf<InstalledSnapshot?>(null) }
    var pendingReview by remember { mutableStateOf<PackReview?>(null) }
    // Trust of the pack being imported: Not yet checked while Rust verifies
    // it, Verification failed if it was rejected, cleared otherwise.
    var importTrust by remember { mutableStateOf<PackTrust?>(null) }
    var decision by remember { mutableStateOf<CompletableDeferred<Boolean>?>(null) }

    suspend fun refresh(lib: RustOfflineLibrary) {
        packs = lib.listPacks()
        packsListed = true
    }

    LaunchedEffect(Unit) {
        try {
            val lib = OfflineLibraryHolder.get(context)
            library = lib
            refresh(lib)
        } catch (error: LinkageError) {
            // Debug builds without libwiki_ffi.so packaged in jniLibs.
            unavailable = true
        } catch (error: Exception) {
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
                val installed = context.contentResolver.openInputStream(uri)?.use { input ->
                    lib.importPack(input) { review ->
                        val answer = CompletableDeferred<Boolean>()
                        decision = answer
                        pendingReview = review
                        answer.await()
                    }
                } ?: throw java.io.IOException("unreadable document")
                importTrust = null
                refresh(lib)
                "Installed ${installed.snapshotId}. Its articles are now in offline search."
            } catch (error: Exception) {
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
    val retryTree = folderRun.failedTree
    if (!folderRunning && retryTree != null && folderRun.failed.isNotEmpty()) {
        val count = folderRun.failed.size
        PaperButton(
            onClick = { library?.let { importFolder(it, retryTree, folderRun.failed) } },
            enabled = library != null && !busy,
            modifier = Modifier.fillMaxWidth(),
        ) { Text(if (count == 1) "Retry the failed pack" else "Retry $count failed packs") }
    }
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
            Text(
                pack.snapshotId + if (pack.active) " (active)" else "",
                style = MaterialTheme.typography.titleSmall,
            )
            PackTrustBadge(pack.trust)
            if (!pack.damaged) {
                Text("${pack.project} · ${pack.articles} articles")
            }
            packFormatNote(pack.format)?.let { note ->
                Text(note, style = MaterialTheme.typography.bodyMedium)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (!pack.active && !pack.damaged && pack.format == PackFormat.CURRENT) {
                    PaperButton(enabled = !busy && !folderRunning, icon = Icons.Filled.Check, onClick = {
                        val lib = library ?: return@PaperButton
                        scope.launch {
                            busy = true
                            message = try {
                                lib.activate(pack.snapshotId)
                                refresh(lib)
                                "${pack.snapshotId} is now active."
                            } catch (error: Exception) {
                                packErrorMessage(error)
                            } finally {
                                busy = false
                            }
                        }
                    }, modifier = Modifier.semantics {
                        // QA-001: which pack, when several are listed.
                        contentDescription = "Activate ${pack.snapshotId}"
                    }) { Text("Activate") }
                }
                if (!pack.active) {
                    DangerButton(
                        enabled = !busy && !folderRunning,
                        icon = Icons.Filled.Delete,
                        onClick = { confirmRemove = pack },
                        modifier = Modifier.semantics { contentDescription = "Remove ${pack.snapshotId}…" },
                    ) { Text("Remove…") }
                }
            }
            if (!pack.damaged) {
                PackNoticesToggle(library, pack.snapshotId)
            }
        }
    }

    confirmRemove?.let { pack ->
        AlertDialog(
            onDismissRequest = { confirmRemove = null },
            title = { Text("Remove ${pack.snapshotId}?") },
            text = {
                Text(
                    "Its articles will no longer be available offline. Bookmarks and history are " +
                        "kept. You can install the pack again later.",
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    confirmRemove = null
                    val lib = library ?: return@TextButton
                    scope.launch {
                        busy = true
                        message = try {
                            lib.removePack(pack.snapshotId)
                            refresh(lib)
                            "Removed ${pack.snapshotId}."
                        } catch (error: Exception) {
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
        OfficialPacksSection(lib, enabled = !busy && !folderRunning, onInstalled = { refresh(lib) })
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
                Text("Pack: ${review.snapshotId}")
                Text("Wikipedia edition: ${review.project}")
                Text("Articles: ${review.articles}")
                Text("Size: ${formatBytes(review.declaredBytes)}")
                Text(review.licenseNotice)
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
