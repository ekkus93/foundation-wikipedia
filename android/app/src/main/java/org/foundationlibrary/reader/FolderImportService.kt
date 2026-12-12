package org.foundationlibrary.reader

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary

/**
 * A folder import that outlives the screen that started it (MOBPACK-002).
 * Found on the A54, 2026-12-07: switching to another app during a 69-pack
 * import let Android close the app (and with it the import) after 40 packs.
 * The run belongs to the process, not to a composable, and
 * [FolderImportService] keeps the process in the foreground while it runs.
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

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mutableState = MutableStateFlow(State())
    val state: StateFlow<State> = mutableState.asStateFlow()
    @Volatile private var stopRequested = false
    private var job: Job? = null

    /**
     * Starts installing [files] from [tree]; false if a run is already going.
     * The folder's read permission is kept for the run and released after.
     */
    @Synchronized
    fun start(
        context: Context,
        library: RustOfflineLibrary,
        tree: Uri,
        files: List<FolderPackFile>,
    ): Boolean {
        if (job?.isActive == true) return false
        val app = context.applicationContext
        val resolver = app.contentResolver
        val kept = try {
            resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            true
        } catch (error: SecurityException) {
            // Not persistable: the picker's grant still covers this process.
            false
        }
        stopRequested = false
        mutableState.update { State(running = true, finished = it.finished) }
        // Filing a pack's images waits for each migration batch; let the
        // import have the card to itself and resume the move afterwards.
        SharedMediaMigration.pause(library)
        FolderImportService.start(app)
        job = scope.launch {
            var failed: List<FolderPackFile> = emptyList()
            val summary = try {
                val results = importPackFolder(
                    library,
                    files,
                    holding = holdingDir(library),
                    onProgress = { done, total, name ->
                        val line = "Installing ${done + 1} of $total: $name…"
                        mutableState.update { it.copy(message = line) }
                    },
                    shouldStop = { stopRequested },
                )
                val failedNames = results
                    .filter { it.second is FolderImportOutcome.Failed }
                    .map { it.first }
                    .toSet()
                failed = files.filter { it.name in failedNames }
                folderImportSummary(results, files.size)
            } catch (error: Exception) {
                failed = files
                packErrorMessage(error)
            } finally {
                // Kept while there are packs to retry; the picker's grant
                // covers the retry if it was not persistable.
                if (kept && failed.isEmpty()) {
                    try {
                        resolver.releasePersistableUriPermission(
                            tree,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION,
                        )
                    } catch (error: SecurityException) {
                        Log.w("FoundationLibrary", "Releasing the folder permission failed", error)
                    }
                }
            }
            mutableState.update {
                State(
                    running = false,
                    message = summary,
                    finished = it.finished + 1,
                    failed = failed,
                    failedTree = tree.takeIf { failed.isNotEmpty() },
                )
            }
            SharedMediaMigration.start(library)
        }
        return true
    }

    /** Stops after the pack being installed. */
    fun requestStop() {
        stopRequested = true
        mutableState.update { if (it.running) it.copy(stopping = true) else it }
    }
}

/**
 * Keeps the app running, with a progress notification, while
 * [FolderImportRun] installs packs. It does no work itself and stops when
 * the run ends.
 */
class FolderImportService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var watching: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureChannel(this)
        val current = FolderImportRun.state.value
        ServiceCompat.startForeground(
            this,
            NOTIFICATION_ID,
            notification(current.message),
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
            } else {
                0
            },
        )
        if (!current.running) {
            finish()
            return START_NOT_STICKY
        }
        if (watching == null) {
            watching = scope.launch {
                FolderImportRun.state.collect { state ->
                    if (!state.running) {
                        finish()
                    } else if (mayNotify(this@FolderImportService)) {
                        getSystemService(NotificationManager::class.java)
                            ?.notify(NOTIFICATION_ID, notification(state.message))
                    }
                }
            }
        }
        // Not restarted by the system: a killed process has lost the run.
        return START_NOT_STICKY
    }

    // Android 15 limits data-sync services; the import itself goes on.
    override fun onTimeout(startId: Int, fgsType: Int) {
        finish()
    }

    override fun onDestroy() {
        scope.coroutineContext[Job]?.cancel()
        super.onDestroy()
    }

    private fun finish() {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun notification(message: String?): Notification {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle("Installing offline packs")
            .setContentText(message ?: "Starting…")
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(open)
            .build()
    }

    companion object {
        private const val CHANNEL_ID = "pack-import"
        private const val NOTIFICATION_ID = 2001

        /** Without the permission the service still runs; its notice is hidden. */
        fun mayNotify(context: Context): Boolean =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                ContextCompat.checkSelfPermission(
                    context,
                    android.Manifest.permission.POST_NOTIFICATIONS,
                ) == android.content.pm.PackageManager.PERMISSION_GRANTED

        fun start(context: Context) {
            ContextCompat.startForegroundService(
                context,
                Intent(context, FolderImportService::class.java),
            )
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
}

/**
 * The private holding area a folder import copies packs into before
 * installing them: beside the library, so on the same disk.
 */
fun holdingDir(library: RustOfflineLibrary): java.io.File =
    java.io.File(library.dataDir.absoluteFile.parentFile, "import-holding")
