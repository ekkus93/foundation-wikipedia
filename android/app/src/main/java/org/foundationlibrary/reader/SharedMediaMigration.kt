package org.foundationlibrary.reader

import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary

/**
 * MOBPACK-002: moves a library's shared images from the legacy flat
 * directory into the fanned-out one, in the background. Found on the A54,
 * 2026-12-11: with about 110,000 images in one directory of the exFAT card,
 * filing each image of a new pack took about a fifth of a second. The move
 * is safe to stop at any point and resumes at the next start; it pauses
 * while a folder import runs and while the library is closed.
 */
object SharedMediaMigration {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var job: Job? = null
    @Volatile private var finished = false

    /** Start (or keep) the move for [library], unless an import is running. */
    @Synchronized
    fun start(library: RustOfflineLibrary) {
        if (finished || job?.isActive == true || FolderImportRun.state.value.running) return
        job = scope.launch {
            val started = android.os.SystemClock.elapsedRealtime()
            try {
                val report = library.migrateSharedMedia()
                val took = android.os.SystemClock.elapsedRealtime() - started
                if (report.finished) finished = true
                if (report.moved > 0uL || report.duplicates > 0uL || report.finished) {
                    Log.i(
                        "FoundationLibrary",
                        "Shared images: moved ${report.moved}, removed ${report.duplicates} " +
                            "duplicates in $took ms; finished: ${report.finished}",
                    )
                }
            } catch (error: Exception) {
                Log.w("FoundationLibrary", "Moving shared images failed", error)
            }
        }
    }

    /** Ask a running move to stop after its current batch. */
    fun pause(library: RustOfflineLibrary) {
        library.stopMediaMigration()
    }

    /** Stop a running move and wait until it has stopped. */
    suspend fun stop(library: RustOfflineLibrary) {
        library.stopMediaMigration()
        job?.join()
    }
}
