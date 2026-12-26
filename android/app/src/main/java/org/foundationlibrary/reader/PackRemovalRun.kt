package org.foundationlibrary.reader

import android.content.Context
import android.util.Log
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * REM-021.6: a pack removal that outlives the screen that asked for it, and
 * its result, which also outlives the process: kept in app-private storage,
 * as [PendingImport] is, until it is dismissed or another removal starts.
 */
object PackRemovalRun {
    data class Removing(val digest: String, val name: String)

    internal data class State(
        val removing: Removing? = null,
        val outcome: RemovalOutcome? = null,
        /** Bumped when a removal ends, so the pack list is refreshed. */
        val finished: Int = 0,
    )

    private const val FILE = "pack-removal-result.txt"

    /** The record's first line; another version's record is dropped. */
    private const val VERSION = "1"
    private const val REMOVED = "removed"
    private const val FAILED = "failed"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val mutableState = MutableStateFlow(State())
    internal val state: StateFlow<State> = mutableState.asStateFlow()

    /** Runs [remove] for the pack called [name]; null if a removal is going. */
    @Synchronized
    fun start(context: Context, digest: String, name: String, remove: suspend () -> Unit): Job? {
        if (state.value.removing != null) return null
        val app = context.applicationContext
        file(app).delete()
        mutableState.update { State(Removing(digest, name), finished = it.finished) }
        return scope.launch {
            val outcome = try {
                remove()
                RemovalOutcome("Removed $name.", failed = false)
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                RemovalOutcome(packErrorMessage(error), failed = true)
            }
            ended(app, outcome)
        }
    }

    @Synchronized
    private fun ended(context: Context, outcome: RemovalOutcome) {
        try {
            val kind = if (outcome.failed) FAILED else REMOVED
            writeRecord(file(context), "$VERSION\n$kind\n${outcome.message}")
        } catch (error: java.io.IOException) {
            // Still told on screen, for as long as this process lasts.
            Log.w("FoundationLibrary", "The removal's result could not be kept", error)
        }
        mutableState.update { State(outcome = outcome, finished = it.finished + 1) }
    }

    /** Shows a result kept from an earlier process. */
    @Synchronized
    fun restore(context: Context) {
        if (state.value.removing != null || state.value.outcome != null) return
        val record = file(context).takeIf { it.isFile } ?: return
        val outcome = readRecord(record)?.let(::decode)
        if (outcome == null) {
            record.delete()
        } else {
            mutableState.update { it.copy(outcome = outcome) }
        }
    }

    /** The person has seen the result; it is not shown again. */
    @Synchronized
    fun dismiss(context: Context) {
        if (state.value.removing != null) return
        file(context).delete()
        mutableState.update { it.copy(outcome = null) }
    }

    /** Tests only: what a new process knows (nothing). */
    @androidx.annotation.VisibleForTesting
    fun resetForTest() {
        mutableState.value = State()
    }

    private fun decode(text: String): RemovalOutcome? {
        val parts = text.split("\n", limit = 3)
        if (parts.size < 3 || parts[0] != VERSION || parts[2].isEmpty()) return null
        if (parts[1] != REMOVED && parts[1] != FAILED) return null
        return RemovalOutcome(parts[2], failed = parts[1] == FAILED)
    }

    private fun file(context: Context) = File(context.applicationContext.filesDir, FILE)
}
