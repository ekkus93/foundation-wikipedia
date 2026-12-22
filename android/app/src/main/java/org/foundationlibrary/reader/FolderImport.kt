package org.foundationlibrary.reader

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.foundationlibrary.reader.rust.RustOfflineLibrary

/**
 * The folder import that is still owed: which folder, and which of its
 * files. Kept in app-private storage so an import the system cut off (the
 * low-memory killer closed the app on the A54, 2026-12-11, after 7 of 148
 * packs) resumes without anyone reopening the app. Installed packs are
 * skipped on resume after reading only their manifest.
 */
data class PendingImport(val tree: Uri, val names: List<String>) {
    /** One line for the folder, then one per file name. */
    fun encode(): String = (listOf(tree.toString()) + names).joinToString("\n")

    companion object {
        private const val FILE = "pending-folder-import.txt"

        /** Null for anything that is not a folder line and file names. */
        fun decode(text: String): PendingImport? {
            val lines = text.split("\n").filter { it.isNotEmpty() }
            val tree = lines.firstOrNull() ?: return null
            if (!tree.contains("://")) return null
            return PendingImport(Uri.parse(tree), lines.drop(1))
        }

        private fun file(context: Context) = File(context.filesDir, FILE)

        fun read(context: Context): PendingImport? =
            file(context).takeIf { it.isFile }?.let { decode(it.readText()) }

        fun write(context: Context, pending: PendingImport) {
            val target = file(context)
            val partial = File(target.path + ".part")
            partial.writeText(pending.encode())
            if (!partial.renameTo(target)) {
                target.delete()
                partial.renameTo(target)
            }
        }

        fun clear(context: Context) {
            file(context).delete()
        }
    }
}

/**
 * A folder import that outlives the screen that started it, and the
 * process (MOBPACK-002). [start] records it as a [PendingImport] and hands
 * it to [FolderImportWorker]: WorkManager runs the worker in the foreground
 * with a progress notification and, if the system kills the app or the
 * phone restarts, runs it again until every file is handled. A pack already
 * installed is skipped, so a resumed run picks up where the last one
 * stopped. [state] is what this process knows, for the screen.
 */
object FolderImportRun {
    data class State(
        val running: Boolean = false,
        val stopping: Boolean = false,
        /** Progress while running; the summary once finished. */
        val message: String? = null,
        /** Bumped when a run finishes, so the pack list is refreshed. */
        val finished: Int = 0,
        /** Files the last run could not install, for "Retry failed packs". */
        val failed: List<FolderPackFile> = emptyList(),
        /** The folder those files are in. */
        val failedTree: Uri? = null,
    )

    private const val WORK = "folder-import"
    private val mutableState = MutableStateFlow(State())
    val state: StateFlow<State> = mutableState.asStateFlow()
    @Volatile private var stopRequested = false

    /**
     * The files of the run started in this process, when they cannot be
     * listed again from the folder (tests use in-memory files). A resumed
     * run in a new process lists the folder.
     */
    @Volatile private var started: Pair<Uri, List<FolderPackFile>>? = null

    /**
     * Starts installing [files] from [tree]; false if a run is already going.
     * The folder's read permission is kept until the run has handled every
     * file, so a resumed run can still read it.
     */
    @Synchronized
    fun start(
        context: Context,
        library: RustOfflineLibrary,
        tree: Uri,
        files: List<FolderPackFile>,
    ): Boolean {
        if (state.value.running) return false
        val app = context.applicationContext
        try {
            app.contentResolver.takePersistableUriPermission(
                tree,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        } catch (error: SecurityException) {
            // Not persistable: the picker's grant covers this process, so
            // a run cut off with the process cannot read the folder again.
            Log.w("FoundationLibrary", "The folder's permission could not be kept", error)
        }
        PendingImport.write(app, PendingImport(tree, files.map { it.name }))
        started = tree to files
        stopRequested = false
        mutableState.update { State(running = true, finished = it.finished, message = "Starting…") }
        enqueue(app)
        return true
    }

    /** Hand the pending import to WorkManager (again). */
    fun enqueue(context: Context) {
        WorkManager.getInstance(context).enqueueUniqueWork(
            WORK,
            ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<FolderImportWorker>().build(),
        )
    }

    /** Tests only: what a new process knows (nothing). */
    @androidx.annotation.VisibleForTesting
    fun resetForTest() {
        stopRequested = false
        started = null
        mutableState.value = State()
    }

    /** Stops after the pack being installed; a stopped import is not resumed. */
    fun requestStop(context: Context) {
        stopRequested = true
        mutableState.update { if (it.running) it.copy(stopping = true) else it }
        if (!state.value.running) {
            // Nothing runs in this process: drop what is owed.
            PendingImport.clear(context.applicationContext)
            WorkManager.getInstance(context).cancelUniqueWork(WORK)
        }
    }

    /**
     * The worker's run of [pending]. Returns true once the import is
     * finished (every file handled, stopped by the person, or unable to go
     * on), false if the system stopped it and it should run again.
     */
    internal suspend fun run(
        context: Context,
        library: PackInstaller,
        pending: PendingImport,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
    ): Boolean {
        val app = context.applicationContext
        mutableState.update {
            it.copy(running = true, message = it.message ?: "Resuming the pack import…")
        }
        var failed: List<FolderPackFile> = emptyList()
        var files: List<FolderPackFile> = emptyList()
        var done = true
        val summary = try {
            files = started?.takeIf { it.first == pending.tree }?.second
                ?: listFolderPacks(app, pending.tree).filter { it.name in pending.names }
            val results = importPackFolder(
                library,
                files,
                holding = holdingDir(library),
                onProgress = { index, total, name ->
                    val line = "Installing ${index + 1} of $total: $name…"
                    mutableState.update { it.copy(message = line) }
                    onProgress(line)
                },
                shouldStop = { stopRequested || systemStopped() },
            )
            if (results.size < files.size && !stopRequested) done = false
            val failedNames = results
                .filter { it.second is FolderImportOutcome.Failed }
                .map { it.first }
                .toSet()
            failed = files.filter { it.name in failedNames }
            folderImportSummary(results, files.size)
        } catch (error: kotlinx.coroutines.CancellationException) {
            // Stopped by the system: still owed, and run again.
            throw error
        } catch (error: LibraryUnavailableException) {
            // The card is out: try again later rather than give up.
            done = false
            packErrorMessage(error)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            failed = files
            packErrorMessage(error)
        }
        if (!done) {
            mutableState.update {
                it.copy(running = false, message = "The pack import will continue shortly.")
            }
            return false
        }
        PendingImport.clear(app)
        started = null
        if (failed.isEmpty()) {
            try {
                app.contentResolver.releasePersistableUriPermission(
                    pending.tree,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            } catch (error: SecurityException) {
                // Never kept (not persistable) or already released.
            }
        }
        mutableState.update {
            State(
                running = false,
                message = summary,
                finished = it.finished + 1,
                failed = failed,
                failedTree = pending.tree.takeIf { failed.isNotEmpty() },
            )
        }
        return true
    }
}

/**
 * Runs the [PendingImport] in the foreground, with a progress notification.
 * WorkManager runs it again after the app is killed or the phone restarts;
 * if Android does not allow a foreground start then (an app in the
 * background on Android 12 and later), it runs as ordinary background work
 * until the system stops it, and is run again.
 */
class FolderImportWorker(
    context: Context,
    params: WorkerParameters,
) : CoroutineWorker(context, params) {
    override suspend fun getForegroundInfo(): ForegroundInfo =
        FolderImportNotices.foregroundInfo(applicationContext, "Starting…")

    override suspend fun doWork(): Result {
        val pending = PendingImport.read(applicationContext) ?: return Result.success()
        try {
            setForeground(getForegroundInfo())
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            Log.w("FoundationLibrary", "Pack import runs without a foreground notice", error)
        }
        val library = try {
            OfflineLibraryHolder.get(applicationContext)
        } catch (error: LibraryUnavailableException) {
            return Result.retry()
        }
        val finished = FolderImportRun.run(
            applicationContext,
            library.asInstaller(),
            pending,
            systemStopped = { isStopped },
            onProgress = { line -> FolderImportNotices.update(applicationContext, line) },
        )
        return if (finished) Result.success() else Result.retry()
    }
}

/** The import's notification channel and progress notice. */
object FolderImportNotices {
    private const val CHANNEL_ID = "pack-import"
    private const val NOTIFICATION_ID = 2001

    /** Without the permission the import still runs; its notice is hidden. */
    fun mayNotify(context: Context): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(
                context,
                android.Manifest.permission.POST_NOTIFICATIONS,
            ) == android.content.pm.PackageManager.PERMISSION_GRANTED

    fun foregroundInfo(context: Context, message: String): ForegroundInfo {
        val notice = notification(context, message)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(NOTIFICATION_ID, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(NOTIFICATION_ID, notice)
        }
    }

    fun update(context: Context, message: String) {
        if (!mayNotify(context)) return
        context.getSystemService(NotificationManager::class.java)
            ?.notify(NOTIFICATION_ID, notification(context, message))
    }

    private fun notification(context: Context, message: String): Notification {
        ensureChannel(context)
        val open = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle("Installing offline packs")
            .setContentText(message)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(open)
            .build()
    }

    private fun ensureChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Offline pack installs",
                NotificationManager.IMPORTANCE_LOW,
            ),
        )
    }
}

/**
 * The private holding area a folder import copies packs into before
 * installing them: inside the library's own holding directory, so each
 * verified copy is moved into the library rather than copied again. The
 * folder import empties it; official downloads beside it are not touched.
 */
fun holdingDir(library: RustOfflineLibrary): File = holdingDir(library.asInstaller())

fun holdingDir(library: PackInstaller): File {
    // Where it was before ADR 0012 (beside the library); emptied by every
    // import, so anything left there is an interrupted copy.
    File(library.dataDir.absoluteFile.parentFile, "import-holding").deleteRecursively()
    return File(library.holdingDir, "folder-import")
}
