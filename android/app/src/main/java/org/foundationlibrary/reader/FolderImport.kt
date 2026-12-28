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
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.foundationlibrary.reader.rust.RustOfflineLibrary

/**
 * The folder import that is still owed: which folder, and which of its
 * files. Kept in app-private storage so an import the system cut off (the
 * low-memory killer closed the app on the A54, 2026-12-11, after 7 of 148
 * packs) resumes without anyone reopening the app. Installed packs are
 * skipped on resume after reading only their manifest.
 *
 * A run that ends without installing every file it owes records [problem],
 * what the person is told (REM-009.3): the import then waits for them to
 * try again or forget it, and is not run by itself.
 *
 * A run that leaves nothing owed puts its [ImportResult] in the record's
 * place (REM-021.6), so it is told even if the process goes first.
 *
 * A run the person stopped owes the files it did not try (REM-021): they are
 * kept, with the folder's permission, and offered as "Continue". The press
 * is recorded at once, so a process that dies before the pack in hand is
 * done does not go on by itself. Every write is made holding
 * [FolderImportRun]'s monitor, as is the press.
 */
data class PendingImport(
    val tree: Uri,
    val names: List<String>,
    val problem: String? = null,
    /**
     * REM-021.6: the installs are over and the search merge is owed. [names]
     * are then the files that still could not be installed, and [problem] is
     * the summary of the installs, told when the merge has ended.
     */
    val search: SearchOwed? = null,
    /** The person stopped the run: [names] can be continued. */
    val stopped: Stopped? = null,
    /** The folder could not be read, or no longer holds a file. */
    val chooseAgain: Boolean = false,
) {
    /** A stopped run with no failures: only an offer, which blocks nothing. */
    val offer: Boolean get() = stopped == Stopped.CLEAN

    /**
     * One line for the folder, one per file name, one each for an owed
     * merge, a stop and choosing again, then one per problem line.
     */
    fun encode(): String {
        val merge = listOfNotNull(search?.let { SEARCH + it.name })
        val told = problem?.split("\n")?.map { PROBLEM + it }.orEmpty()
        val flags = listOfNotNull(
            stopped?.let { STOPPED + it.name },
            CHOOSE_AGAIN.toString().takeIf { chooseAgain },
        )
        return (listOf(tree.toString()) + names + merge + flags + told).joinToString("\n")
    }

    companion object {
        private const val FILE = "pending-folder-import.txt"

        /** Starts a problem line; no file name holds it. */
        private const val PROBLEM = '\u0000'

        /** Starts the line of an owed search merge. */
        private const val SEARCH = '\u0001'

        /** Starts the first line of a finished run's result. */
        private const val RESULT = '\u0002'

        /** Starts the line of a run the person stopped. */
        private const val STOPPED = '\u0003'

        /** The line saying the folder should be chosen again. */
        private const val CHOOSE_AGAIN = '\u0004'

        /** Null for anything that is not a folder line and file names. */
        fun decode(text: String): PendingImport? {
            val lines = text.split("\n").filter { it.isNotEmpty() }
            val tree = lines.firstOrNull() ?: return null
            if (!tree.contains("://")) return null
            val (told, others) = lines.drop(1).partition { it.first() == PROBLEM }
            val (merge, more) = others.partition { it.first() == SEARCH }
            val (stop, rest) = more.partition { it.first() == STOPPED }
            val (again, names) = rest.partition { it.first() == CHOOSE_AGAIN }
            return PendingImport(
                Uri.parse(tree),
                names,
                told.takeIf { it.isNotEmpty() }?.joinToString("\n") { it.drop(1) },
                merge.firstOrNull()?.let { line ->
                    SearchOwed.entries.firstOrNull { it.name == line.drop(1) }
                },
                stop.firstOrNull()?.let { line ->
                    Stopped.entries.firstOrNull { it.name == line.drop(1) }
                },
                again.isNotEmpty(),
            )
        }

        private fun file(context: Context) = File(context.filesDir, FILE)

        private fun decodeResult(text: String): ImportResult? {
            val lines = text.split("\n")
            val first = lines.first()
            if (first.firstOrNull() != RESULT) return null
            val review = first.drop(1).toIntOrNull() ?: return null
            val told = lines.drop(1)
            if (told.isEmpty() || told.any { it.firstOrNull() != PROBLEM }) return null
            return ImportResult(told.joinToString("\n") { it.drop(1) }, review)
        }

        /** The record's text, if it is one this version reads; other data is removed. */
        private fun text(context: Context): String? {
            val record = file(context).takeIf { it.isFile } ?: return null
            val text = readRecord(record)
            if (text != null && (decode(text) != null || decodeResult(text) != null)) return text
            record.delete()
            return null
        }

        /** What is owed; null when nothing is, also when only a result is kept. */
        fun read(context: Context): PendingImport? = text(context)?.let(::decode)

        /** What the last finished run has to say, until dismissed. */
        fun readResult(context: Context): ImportResult? = text(context)?.let(::decodeResult)

        fun write(context: Context, pending: PendingImport) =
            writeRecord(file(context), pending.encode())

        /** In place of what was owed. */
        fun writeResult(context: Context, result: ImportResult) {
            val told = result.summary.split("\n").map { PROBLEM + it }
            writeRecord(file(context), (listOf("$RESULT${result.review}") + told).joinToString("\n"))
        }

        fun clear(context: Context) {
            file(context).delete()
        }
    }
}

/**
 * REM-021.6: what a finished import or update had to say. [review] counts the
 * packs an Update all left for the person to look at.
 */
data class ImportResult(val summary: String, val review: Int = 0)

/** REM-021: what a run the person stopped left behind. */
enum class Stopped {
    /** Only packs not tried yet: "Continue" or "Dismiss". */
    CLEAN,

    /** Some failed too: the import is unfinished, and "Continue" tries all. */
    WITH_FAILURES,
}

/** REM-021.6: why the search merge after a batch is still owed. */
enum class SearchOwed {
    /** The job is at it; after the process dies it goes on by itself. */
    FINISHING,

    /** Stopped or failed: left until the app next starts, or the person asks. */
    DEFERRED,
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
        /** While installing: how many packs are done, and of how many. */
        val progress: Pair<Int, Int>? = null,
        /** Bumped when a run finishes, so the pack list is refreshed. */
        val finished: Int = 0,
        /** Files the last run could not install, for "Retry failed packs". */
        val failed: List<FolderPackFile> = emptyList(),
        /** The folder those files are in. */
        val failedTree: Uri? = null,
        /** An import that is not finished waits to be retried or forgotten. */
        val unfinished: Boolean = false,
        /** Set when this is an Update all rather than a folder import. */
        val update: UpdateState? = null,
        /** REM-021.6: set while the job merges the search index, after its installs. */
        val finishing: Finishing? = null,
        /** The installs are over, but the search merge was left for later. */
        val searchDeferred: Boolean = false,
        /** [message] is a finished run's result, kept until dismissed. */
        val result: Boolean = false,
        /** REM-021: the person stopped the import, and it can be continued. */
        val resumable: Boolean = false,
        /** REM-021: the folder should be chosen again. */
        val chooseAgain: Boolean = false,
    ) {
        /** A finished run left something the person should look at. */
        val troubled: Boolean
            get() = unfinished || failed.isNotEmpty() || (update?.review ?: 0) > 0
    }

    /**
     * The finishing phase: the store's steps so far (their number is not
     * known beforehand), and when it started, by
     * [android.os.SystemClock.elapsedRealtime].
     */
    data class Finishing(val step: Int = 0, val since: Long = 0)

    /** What an Update all adds to [State]. */
    data class UpdateState(
        /** The pack being updated. */
        val title: String? = null,
        val downloaded: Long = 0,
        val downloadTotal: Long = 0,
        /** Owed packs that were tried and failed. */
        val failed: Int = 0,
        /** Owed packs not tried yet. */
        val waiting: Int = 0,
        /** Packs not installed because they are not what was approved. */
        val review: Int = 0,
    )

    private const val WORK = "folder-import"

    /** The finishing phase's notice is not rewritten more often than this. */
    private const val NOTICE_INTERVAL_MILLIS = 1_000L
    private val mutableState = MutableStateFlow(State())
    val state: StateFlow<State> = mutableState.asStateFlow()
    @Volatile private var stopRequested = false
    /** Whether [run] is under way in this process. */
    @Volatile private var active = false

    /** A run of this process ended to be run again. */
    @Volatile private var waiting = false
    private val mutableShown = MutableStateFlow(0)

    /** Counts the times the app came to the front; see [appShown]. */
    val shown: StateFlow<Int> = mutableShown.asStateFlow()

    /**
     * The app is in front. A running job that was refused its foreground
     * service asks again; one waiting to be run again is run now rather than
     * after WorkManager's backoff, which grows with every refusal.
     */
    @Synchronized
    fun appShown(context: Context) {
        mutableShown.update { it + 1 }
        if (waiting && !active) {
            waiting = false
            enqueue(context.applicationContext, ExistingWorkPolicy.REPLACE)
        }
    }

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
        // An unfinished import of another folder is replaced by this one.
        PendingImport.read(app)?.tree?.takeIf { it != tree }?.let { release(app, it) }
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
        enqueue(app, ExistingWorkPolicy.REPLACE)
        return true
    }

    /**
     * Starts updating [items], which the person approved together; false if a
     * run is going or a folder import is still owed (which this would drop).
     * The offer to continue a stopped import is given up.
     */
    @Synchronized
    fun startUpdates(context: Context, items: List<PackUpdateItem>): Boolean {
        if (state.value.running || items.isEmpty()) return false
        val app = context.applicationContext
        val owed = PendingImport.read(app)
        if (owed != null && owed.tree != UPDATES_TREE) {
            if (!owed.offer && (owed.search == null || owed.names.isNotEmpty())) return false
            release(app, owed.tree)
        }
        PendingImport.write(app, PendingImport(UPDATES_TREE, items.map { it.encode() }))
        stopRequested = false
        mutableState.update {
            State(
                running = true,
                finished = it.finished,
                message = app.getString(R.string.update_all_starting),
                update = UpdateState(),
            )
        }
        enqueue(app, ExistingWorkPolicy.REPLACE)
        return true
    }

    /** What is owed of an Update all; null for a folder import. */
    private fun updateState(pending: PendingImport): UpdateState? {
        if (pending.tree != UPDATES_TREE) return null
        val items = pending.names.mapNotNull(PackUpdateItem::decode)
        val failed = items.count { it.failed }
        return UpdateState(failed = failed, waiting = items.size - failed)
    }

    /**
     * What this process should know of an import owed from before it: an
     * unfinished one is shown with its problem, and one cut off is handed to
     * WorkManager again in case the process died before it was.
     */
    @Synchronized
    fun restore(context: Context) {
        if (state.value.running) return
        val app = context.applicationContext
        val pending = PendingImport.read(app) ?: return showResult(app)
        val update = updateState(pending)
        if (pending.search != null) {
            // Stopped in this process: it stays stopped until asked.
            if (!state.value.searchDeferred) finishLater(app, pending, update)
        } else if (pending.problem == null) {
            val message = if (update == null) {
                "Resuming the pack import…"
            } else {
                app.getString(R.string.update_all_resuming)
            }
            mutableState.update {
                State(running = true, finished = it.finished, message = message, update = update)
            }
            enqueue(app)
        } else if (pending.offer) {
            if (state.value.message != null) return
            mutableState.update {
                State(
                    finished = it.finished,
                    message = pending.problem,
                    result = true,
                    resumable = true,
                )
            }
        } else if (!state.value.unfinished) {
            mutableState.update {
                State(
                    finished = it.finished,
                    message = pending.problem,
                    unfinished = true,
                    update = update,
                    resumable = pending.stopped != null,
                    chooseAgain = pending.chooseAgain,
                )
            }
        }
    }

    /** A result kept from an earlier process, unless this one has news. */
    private fun showResult(context: Context) {
        if (state.value.message != null) return
        val result = PendingImport.readResult(context) ?: return
        mutableState.update {
            State(
                finished = it.finished,
                message = result.summary,
                update = UpdateState(review = result.review).takeIf { result.review > 0 },
                result = true,
            )
        }
    }

    /**
     * REM-021.6: the person has seen the result; it is not shown again.
     * Dismissing a stopped import's summary gives up continuing it.
     */
    @Synchronized
    fun dismissResult(context: Context) {
        if (state.value.running || !state.value.result) return
        val app = context.applicationContext
        val pending = PendingImport.read(app)
        if (pending?.offer == true) {
            if (pending.search == null) return forget(app)
            // The search merge is still owed; only the offer goes.
            release(app, pending.tree)
            PendingImport.write(
                app,
                pending.copy(names = emptyList(), problem = null, stopped = null),
            )
            mutableState.update { State(finished = it.finished, searchDeferred = true) }
            return
        }
        if (PendingImport.readResult(app) != null) PendingImport.clear(app)
        mutableState.update { State(finished = it.finished) }
    }

    /**
     * REM-021.6: hand an owed search merge to a new job, as when the app
     * starts or the person asks for it.
     */
    private fun finishLater(
        context: Context,
        pending: PendingImport,
        update: UpdateState?,
        policy: ExistingWorkPolicy = ExistingWorkPolicy.KEEP,
    ) {
        PendingImport.write(context, pending.copy(search = SearchOwed.FINISHING))
        stopRequested = false
        mutableState.update {
            State(
                running = true,
                finished = it.finished,
                message = context.getString(R.string.finishing_title),
                update = update,
                finishing = Finishing(since = android.os.SystemClock.elapsedRealtime()),
            )
        }
        enqueue(context, policy)
    }

    /**
     * Called when the app starts: a merge that was stopped or failed goes on
     * as a job with its notice, not only on the library's own quiet timer.
     */
    @Synchronized
    fun resumeSearch(context: Context) {
        if (state.value.running || state.value.searchDeferred) return
        val app = context.applicationContext
        val pending = PendingImport.read(app)?.takeIf { it.search != null } ?: return
        finishLater(app, pending, updateState(pending))
    }

    /** "Finish preparing search now", on the pack screen. */
    @Synchronized
    fun finishNow(context: Context) {
        if (state.value.running) return
        val app = context.applicationContext
        val pending = PendingImport.read(app)?.takeIf { it.search != null } ?: return
        // After the job that was stopped, should it not quite have returned.
        finishLater(app, pending, updateState(pending), ExistingWorkPolicy.APPEND_OR_REPLACE)
    }

    /** Tries the files an unfinished or stopped import still owes. */
    @Synchronized
    fun retry(context: Context) {
        if (state.value.running) return
        val app = context.applicationContext
        val pending = PendingImport.read(app) ?: return
        PendingImport.write(
            app,
            pending.copy(problem = null, search = null, stopped = null, chooseAgain = false),
        )
        stopRequested = false
        val update = updateState(pending)
        mutableState.update {
            State(running = true, finished = it.finished, message = "Starting…", update = update)
        }
        enqueue(app, ExistingWorkPolicy.REPLACE)
    }

    /** Drops an unfinished import; what it installed stays. */
    @Synchronized
    fun forget(context: Context) {
        if (state.value.running) return
        val app = context.applicationContext
        PendingImport.read(app)?.let { release(app, it.tree) }
        PendingImport.clear(app)
        started = null
        mutableState.update { State(finished = it.finished) }
    }

    private fun release(context: Context, tree: Uri) {
        if (tree == UPDATES_TREE) return
        try {
            context.contentResolver.releasePersistableUriPermission(
                tree,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        } catch (error: SecurityException) {
            // Never kept (not persistable) or already released.
        }
    }

    /** Hand the pending import to WorkManager (again). */
    internal fun enqueue(context: Context, policy: ExistingWorkPolicy = ExistingWorkPolicy.KEEP) {
        WorkManager.getInstance(context).enqueueUniqueWork(
            WORK,
            policy,
            OneTimeWorkRequestBuilder<FolderImportWorker>().build(),
        )
    }

    /** Tests only: what a new process knows (nothing). */
    @androidx.annotation.VisibleForTesting
    fun resetForTest() {
        stopRequested = false
        active = false
        waiting = false
        started = null
        mutableState.value = State()
    }

    /**
     * Stops after the pack being installed. A folder import keeps what it
     * has not installed, to be continued by the person (REM-021): that is
     * recorded at once, and the job's own record of the run replaces it.
     * While finishing, stops after the merge's step; that is resumed later.
     */
    @Synchronized
    fun requestStop(context: Context) {
        stopRequested = true
        val app = context.applicationContext
        val pending = PendingImport.read(app)
        val stopped = pending
            ?.takeIf { it.tree != UPDATES_TREE && it.search == null && it.problem == null }
            ?.copy(
                problem = app.getString(R.string.import_stopped),
                search = SearchOwed.FINISHING,
                stopped = Stopped.CLEAN,
            )
        stopped?.let { PendingImport.write(app, it) }
        if (active) {
            mutableState.update { it.copy(stopping = true) }
        } else if (stopped != null) {
            // No job has started. An earlier one may have left a search
            // merge owed: a job for that replaces the one that would install.
            finishLater(app, stopped, null, ExistingWorkPolicy.REPLACE)
        } else if (pending?.search != null) {
            WorkManager.getInstance(context).cancelUniqueWork(WORK)
            deferSearch(context)
        } else {
            // Nothing runs in this process: drop what is owed.
            WorkManager.getInstance(context).cancelUniqueWork(WORK)
            mutableState.update { it.copy(running = false) }
            forget(context)
        }
    }

    /**
     * The owed merge is left for later: the summary says the packs are
     * installed and search is still being prepared.
     */
    @Synchronized
    internal fun deferSearch(context: Context) {
        val app = context.applicationContext
        val pending = PendingImport.read(app)?.takeIf { it.search != null } ?: return
        PendingImport.write(app, pending.copy(search = SearchOwed.DEFERRED))
        val summary = stillPreparing(app, pending.problem.orEmpty())
        val update = updateState(pending)
        mutableState.update {
            State(
                message = summary,
                finished = it.finished + 1,
                unfinished = pending.names.isNotEmpty() && !pending.offer,
                update = update?.copy(review = it.update?.review ?: 0),
                searchDeferred = true,
                result = pending.offer,
                resumable = pending.stopped != null,
                chooseAgain = pending.chooseAgain,
            )
        }
    }

    private fun stillPreparing(context: Context, summary: String): String =
        (summary.split("\n").filter { it.isNotEmpty() && it != NOW_SEARCHABLE_LINE } +
            context.getString(R.string.finishing_deferred)).joinToString("\n")

    /**
     * The job's last phase: merge the search index for the [pending] record,
     * whose installs are over, and only then say how the installs went.
     * True once this run is over, false if it should run again.
     */
    private suspend fun finishSearch(
        app: Context,
        finish: suspend (stop: () -> Boolean, onStep: (Int) -> Unit) -> Boolean,
        pending: PendingImport,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
        review: Int = 0,
        failed: List<FolderPackFile> = emptyList(),
    ): Boolean {
        // A Stop pressed for the installs is spent; this phase has its own.
        stopRequested = false
        val since = android.os.SystemClock.elapsedRealtime()
        val update = updateState(pending)?.copy(review = review)
        mutableState.update {
            State(
                running = true,
                finished = it.finished,
                message = app.getString(R.string.finishing_title),
                update = update,
                finishing = Finishing(since = since),
            )
        }
        onProgress(app.getString(R.string.finishing_title))
        var told = 0L
        val done = try {
            finish({ stopRequested || systemStopped() }) { step ->
                val line = app.getString(R.string.finishing_step, step)
                mutableState.update {
                    it.copy(message = line, finishing = Finishing(step, since))
                }
                val now = android.os.SystemClock.elapsedRealtime()
                if (now - told >= NOTICE_INTERVAL_MILLIS) {
                    told = now
                    onProgress(line)
                }
            }
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            Log.w("FoundationLibrary", "The search index was not merged", error)
            false
        }
        if (!done) {
            if (stopRequested) {
                deferSearch(app)
                return true
            }
            if (systemStopped()) {
                interrupted(app)
                return false
            }
            deferSearch(app)
            return true
        }
        val summary = pending.problem.orEmpty()
        val kept = pending.names.isEmpty() && summary.isNotEmpty()
        synchronized(this) {
            if (kept) {
                PendingImport.writeResult(app, ImportResult(summary, update?.review ?: 0))
            } else if (pending.names.isEmpty()) {
                PendingImport.clear(app)
            } else {
                PendingImport.write(app, pending.copy(search = null))
            }
        }
        mutableState.update {
            State(
                // Empty when the offer was dismissed before the merge.
                message = summary.ifEmpty { null },
                finished = it.finished + 1,
                failed = failed,
                failedTree = pending.tree.takeIf { failed.isNotEmpty() },
                unfinished = pending.names.isNotEmpty() && !pending.offer,
                update = update,
                result = kept || pending.offer,
                resumable = pending.stopped != null,
                chooseAgain = pending.chooseAgain,
            )
        }
        return true
    }

    /** The system cut the finishing phase off: still owed, and run again. */
    private fun interrupted(context: Context) {
        waiting = true
        mutableState.update {
            it.copy(
                running = false,
                finishing = null,
                stopping = false,
                message = context.getString(R.string.finishing_continue_later),
            )
        }
    }

    /** Leaves [pending] owed, telling the person why it did not finish. */
    @Synchronized
    internal fun block(context: Context, pending: PendingImport, problem: String) {
        // Stop was pressed as the job started: that stands.
        if (pending.search == null &&
            PendingImport.read(context.applicationContext)?.search != null
        ) {
            return deferSearch(context)
        }
        PendingImport.write(context.applicationContext, pending.copy(problem = problem))
        val update = updateState(pending)
        mutableState.update {
            State(
                finished = it.finished + 1,
                message = problem,
                unfinished = true,
                update = update,
            )
        }
    }

    /** [run] into [library]. */
    internal suspend fun run(
        context: Context,
        library: RustOfflineLibrary,
        pending: PendingImport,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
    ): Boolean = run(context, library.asInstaller(), pending, systemStopped, onProgress)

    /**
     * The worker's run of [pending]. Returns true once this run is over
     * (every file installed, stopped by the person, or unable to go on until
     * they act), false if it should run again.
     */
    internal suspend fun run(
        context: Context,
        library: PackInstaller,
        pending: PendingImport,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
    ): Boolean {
        val app = context.applicationContext
        // Read again, together with becoming active: a Stop pressed since the
        // worker read [pending] wins.
        val owed = synchronized(this) {
            PendingImport.read(app)
                ?.takeIf { it.search == SearchOwed.FINISHING || it.problem == null }
                ?.also { active = true }
        } ?: return true
        try {
            return if (owed.search == null) {
                runOwed(app, library, owed, systemStopped, onProgress)
            } else {
                finishSearch(app, library::finishSearch, owed, systemStopped, onProgress)
            }
        } catch (error: kotlinx.coroutines.CancellationException) {
            // Stopped by the system: still owed, and run again.
            waiting = true
            if (PendingImport.read(app)?.search != null) {
                interrupted(app)
            } else {
                mutableState.update {
                    it.copy(running = false, message = "The pack import will continue shortly.")
                }
            }
            throw error
        } finally {
            active = false
        }
    }

    /**
     * The worker's run of an owed Update all, as [run] is for a folder: true
     * once this run is over, false if it should run again.
     */
    internal suspend fun runUpdates(
        context: Context,
        updater: PackUpdater,
        pending: PendingImport,
        gate: (neededBytes: Long?) -> DownloadGate,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
    ): Boolean {
        val app = context.applicationContext
        val items = pending.names.mapNotNull(PackUpdateItem::decode)
        active = true
        try {
            if (pending.search != null) {
                return finishSearch(app, updater::finishSearch, pending, systemStopped, onProgress)
            }
            mutableState.update {
                it.copy(running = true, update = it.update ?: UpdateState())
            }
            val run = updatePacks(
                updater,
                items,
                gate,
                shouldStop = { stopRequested || systemStopped() },
                onPack = { index, item ->
                    val line = app.getString(
                        R.string.update_all_progress_title, index + 1, items.size,
                    )
                    mutableState.update {
                        it.copy(
                            message = line,
                            progress = index to items.size,
                            update = UpdateState(title = item.title),
                        )
                    }
                    onProgress(app.getString(R.string.update_all_pack_line, line, item.title))
                },
                onBytes = { done, total -> downloaded(done, total) },
            )
            if (run.pause == null && run.results.size < items.size && !stopRequested) {
                return continueLater(app)
            }
            val summary = updateSummary(app, items.size, run)
            val owed = updatesOwed(items, run).map { it.encode() }
            val next = PendingImport(pending.tree, owed, summary, SearchOwed.FINISHING)
            PendingImport.write(app, next)
            return finishSearch(
                app, updater::finishSearch, next, systemStopped, onProgress,
                review = run.results.count { r -> r.second is UpdateOutcome.NeedsReview },
            )
        } catch (error: kotlinx.coroutines.CancellationException) {
            if (PendingImport.read(app)?.search != null) interrupted(app) else continueLater(app)
            throw error
        } catch (error: LibraryUnavailableException) {
            return continueLater(app)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            block(app, pending, app.getString(R.string.update_all_unfinished, packErrorMessage(error)))
            return true
        } finally {
            active = false
        }
    }

    private fun continueLater(context: Context): Boolean {
        waiting = true
        mutableState.update {
            it.copy(running = false, message = context.getString(R.string.update_all_continue_later))
        }
        return false
    }

    /** Download progress, passed on only when the bar or the numbers would change. */
    private fun downloaded(done: Long, total: Long) {
        mutableState.update {
            val update = it.update ?: return@update it
            val step = total / 200
            if (done < total && update.downloadTotal == total && done - update.downloaded < step) {
                it
            } else {
                it.copy(update = update.copy(downloaded = done, downloadTotal = total))
            }
        }
    }

    private suspend fun runOwed(
        app: Context,
        library: PackInstaller,
        pending: PendingImport,
        systemStopped: () -> Boolean,
        onProgress: (String) -> Unit,
    ): Boolean {
        mutableState.update {
            it.copy(running = true, message = it.message ?: "Resuming the pack import…")
        }
        var failed: List<FolderPackFile> = emptyList()
        var unfinished = pending.names
        var stopped: Stopped? = null
        var chooseAgain = false
        var done = true
        val summary = try {
            val files = started?.takeIf { it.first == pending.tree }?.second
                ?: listFolderPacks(app, pending.tree).filter { it.name in pending.names }
            val present = files.map { it.name }.toSet()
            val gone = pending.names.filter { it !in present }.map {
                it to FolderImportOutcome.Failed("It is no longer in the folder.")
            }
            val results = importPackFolder(
                library,
                files,
                holding = holdingDir(library),
                onProgress = { index, total, name ->
                    val line = "Installing ${index + 1} of $total: $name…"
                    mutableState.update { it.copy(message = line, progress = index to total) }
                    onProgress(line)
                },
                shouldStop = { stopRequested || systemStopped() },
            )
            if (results.size < files.size && !stopRequested) done = false
            val failedNames = (results + gone)
                .filter { it.second is FolderImportOutcome.Failed }
                .map { it.first }
            // Only a Stop leaves files of a finished run untried.
            val tried = results.map { it.first }.toSet()
            val untried = if (done) files.map { it.name }.filter { it !in tried } else emptyList()
            failed = files.filter { it.name in failedNames }
            unfinished = failedNames + untried
            if (untried.isNotEmpty()) {
                stopped = if (failedNames.isEmpty()) Stopped.CLEAN else Stopped.WITH_FAILURES
                // "Continue" tries the failed ones too: one button for both.
                failed = emptyList()
            }
            chooseAgain = gone.isNotEmpty()
            val counted =
                folderImportSummary(app.resources, results + gone, files.size + gone.size)
            // A card pulled or access revoked during the run shows here.
            if (failedNames.isEmpty() || folderReadable(app, pending.tree)) {
                counted
            } else {
                chooseAgain = true
                counted + "\n" + packErrorMessage(FolderUnavailableException())
            }
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (error: LibraryUnavailableException) {
            // The card is out: try again later rather than give up.
            done = false
            packErrorMessage(error)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            // An interrupted run's partial copy is not left to take space.
            holdingDir(library).deleteRecursively()
            chooseAgain = error is FolderUnavailableException
            "The pack import is not finished. " + packErrorMessage(error)
        }
        if (!done) {
            // Stopped, though the run could not go on: the press's record stands.
            PendingImport.read(app)?.takeIf { stopRequested && it.search != null }?.let {
                return finishSearch(app, library::finishSearch, it, systemStopped, onProgress)
            }
            waiting = true
            mutableState.update {
                it.copy(running = false, message = "The pack import will continue shortly.")
            }
            return false
        }
        started = null
        val next = PendingImport(
            pending.tree, unfinished, summary, SearchOwed.FINISHING, stopped, chooseAgain,
        )
        synchronized(this) {
            if (unfinished.isEmpty()) release(app, pending.tree)
            PendingImport.write(app, next)
        }
        return finishSearch(
            app, library::finishSearch, next, systemStopped, onProgress, failed = failed,
        )
    }

    private suspend fun folderReadable(context: Context, tree: Uri): Boolean =
        try {
            listFolderPacks(context, tree)
            true
        } catch (error: FolderUnavailableException) {
            false
        }
}

/** A small state file's text; null if it cannot be read. */
internal fun readRecord(file: File): String? =
    try {
        file.readText()
    } catch (error: java.io.IOException) {
        Log.w("FoundationLibrary", "A state file could not be read", error)
        null
    }

/** Replaces [target] whole: a reader never sees half of [text]. */
internal fun writeRecord(target: File, text: String) {
    val partial = File(target.path + ".part")
    partial.writeText(text)
    if (!partial.renameTo(target)) {
        target.delete()
        partial.renameTo(target)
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
        val updating = pending.tree == UPDATES_TREE
        // Reported already: it waits for the person (FolderImportRun.retry).
        // A deferred merge waits for the app to start (resumeSearch).
        if (pending.search == SearchOwed.DEFERRED) return Result.success()
        if (pending.problem != null && pending.search == null) return Result.success()
        val notice = JobNotice(
            applicationContext,
            updating,
            finishing = pending.search != null,
            enter = ::setForeground,
        )
        // Read first: the app may be opened while the first start is refused.
        val seen = FolderImportRun.shown.value
        notice.start()
        return coroutineScope {
            val again = launch {
                FolderImportRun.shown.collect { if (it != seen) notice.retry() }
            }
            try {
                work(pending, updating, notice)
            } finally {
                withContext(NonCancellable) { again.cancelAndJoin() }
                notice.end()
                if (isStopped && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    Log.w("FoundationLibrary", "The system stopped the pack job: reason $stopReason")
                }
            }
        }
    }

    private suspend fun work(pending: PendingImport, updating: Boolean, notice: JobNotice): Result {
        val library = try {
            OfflineLibraryHolder.get(applicationContext)
        } catch (error: LibraryUnavailableException) {
            // The installs are over; the merge can wait for the card.
            if (pending.search != null) {
                FolderImportRun.deferSearch(applicationContext)
                return Result.success()
            }
            return Result.retry()
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            if (pending.search != null) {
                FolderImportRun.deferSearch(applicationContext)
                return Result.success()
            }
            val problem = if (updating) {
                applicationContext.getString(R.string.update_all_unfinished, packErrorMessage(error))
            } else {
                "The pack import is not finished. " + packErrorMessage(error)
            }
            FolderImportRun.block(applicationContext, pending, problem)
            return Result.success()
        }
        val progress = { line: String -> notice.progress(line, stopped = isStopped) }
        val finished = if (updating) {
            FolderImportRun.runUpdates(
                applicationContext,
                library.asUpdater(applicationContext),
                pending,
                gate = { needed -> packDownloadGate(applicationContext, needed) },
                systemStopped = { isStopped },
                onProgress = progress,
            )
        } else {
            FolderImportRun.run(
                applicationContext,
                library,
                pending,
                systemStopped = { isStopped },
                onProgress = progress,
            )
        }
        return if (finished) Result.success() else Result.retry()
    }
}

/**
 * The job's notification over one run of [FolderImportWorker]. [enter] is
 * the worker's `setForeground`.
 *
 * Only a foreground service carries the ongoing progress notice: the system
 * removes it with the service. Android refuses the service to an app in the
 * background (a job restarted after the process died) and ends it after six
 * hours of `dataSync` in a day; the work then goes on as ordinary background
 * work, with a notice the person can dismiss, until the app is opened.
 *
 * [finishing]: only the search merge is owed, which in a new process nothing
 * else says until the merge is under way.
 */
internal class JobNotice(
    private val context: Context,
    private val updating: Boolean,
    private val finishing: Boolean = false,
    private val enter: suspend (ForegroundInfo) -> Unit,
) {
    @Volatile private var foreground = false
    private var line = "Starting…"
    private var ended = false

    suspend fun start() {
        foreground = try {
            val message = synchronized(this) { line }
            enter(FolderImportNotices.foregroundInfo(context, message, updating, finishing))
            true
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            Log.w("FoundationLibrary", "Pack import runs without a foreground notice", error)
            synchronized(this) {
                if (!ended) FolderImportNotices.restricted(context, updating, finishing)
            }
            false
        }
    }

    /** The app is in front again, where the service is allowed. */
    suspend fun retry() {
        if (!foreground) start()
    }

    /** [stopped]: the system stopped the worker, and its service with it. */
    @Synchronized
    fun progress(line: String, stopped: Boolean) {
        this.line = line
        if (foreground && !stopped && !ended) {
            FolderImportNotices.update(context, line, updating, finishing)
        }
    }

    /** Nothing of this run is left in the shade, whatever became of the service. */
    @Synchronized
    fun end() {
        ended = true
        FolderImportNotices.cancel(context)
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

    fun foregroundInfo(
        context: Context,
        message: String,
        updating: Boolean = false,
        owed: Boolean = false,
    ): ForegroundInfo {
        val notice = notification(context, message, updating, owed)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(NOTIFICATION_ID, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(NOTIFICATION_ID, notice)
        }
    }

    fun update(context: Context, message: String, updating: Boolean = false, owed: Boolean = false) {
        post(context, notification(context, message, updating, owed))
    }

    /** Without a foreground service: not ongoing, so it can be dismissed. */
    fun restricted(context: Context, updating: Boolean, owed: Boolean = false) {
        val text = context.getString(R.string.job_restricted)
        post(
            context,
            builder(context, updating, owed)
                .setContentText(text)
                .setStyle(NotificationCompat.BigTextStyle().bigText(text))
                .setAutoCancel(true)
                .build(),
        )
    }

    fun cancel(context: Context) {
        context.getSystemService(NotificationManager::class.java)?.cancel(NOTIFICATION_ID)
    }

    private fun post(context: Context, notice: Notification) {
        if (!mayNotify(context)) return
        context.getSystemService(NotificationManager::class.java)
            ?.notify(NOTIFICATION_ID, notice)
    }

    private fun builder(
        context: Context,
        updating: Boolean,
        owed: Boolean,
    ): NotificationCompat.Builder {
        ensureChannel(context)
        val open = PendingIntent.getActivity(
            context,
            0,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val finishing = FolderImportRun.state.value.finishing
        return NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(
                context.getString(
                    when {
                        owed || finishing != null -> R.string.finishing_title
                        updating -> R.string.update_all_notice_title
                        else -> R.string.import_notice_title
                    },
                ),
            )
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(open)
    }

    private fun notification(
        context: Context,
        message: String,
        updating: Boolean,
        owed: Boolean,
    ): Notification {
        // REM-021.6: the finishing phase has no known length: a bar that
        // only moves, and the time it has taken.
        val finishing = FolderImportRun.state.value.finishing
        return builder(context, updating, owed)
            .apply {
                if (owed || finishing != null) setProgress(0, 0, true)
                if (finishing != null) {
                    setUsesChronometer(true)
                    setShowWhen(true)
                    setWhen(
                        System.currentTimeMillis() -
                            (android.os.SystemClock.elapsedRealtime() - finishing.since),
                    )
                }
            }
            .setContentText(
                when {
                    // The title says what this is; the step is what moves.
                    finishing == null && !owed -> plainErrorMessage(context.resources, message)
                    finishing != null && finishing.step > 0 ->
                        context.getString(R.string.finishing_notice_step, finishing.step)
                    else -> context.getString(R.string.finishing_notice_start)
                },
            )
            .setOngoing(true)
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
