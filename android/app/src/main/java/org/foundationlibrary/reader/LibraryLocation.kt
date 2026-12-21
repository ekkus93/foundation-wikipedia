package org.foundationlibrary.reader

import android.content.Context
import android.os.Environment
import android.os.storage.StorageManager
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/**
 * MOBPACK-004: where the offline library lives — the app's private folder on
 * internal storage, or the app's private folder on a removable card
 * (`getExternalFilesDirs`, no storage permission). Packs, saved articles,
 * their shared images, downloads and on-device models all live there.
 */
data class StorageChoice(
    /** [LibraryLocation.INTERNAL] or the card's volume UUID. */
    val id: String,
    val name: String,
    /** The folder holding `offline-library`; null when not mounted. */
    val base: File?,
    val removable: Boolean,
    val freeBytes: Long,
) {
    val available: Boolean get() = base != null
    val libraryDir: File? get() = base?.let { File(it, LibraryLocation.LIBRARY) }
}

/** The chosen card is not inserted or not mounted. */
class LibraryUnavailableException(val volumeName: String) :
    IOException("The storage holding the offline library ($volumeName) is not available.")

object LibraryLocation {
    const val INTERNAL = "internal"
    const val LIBRARY = "offline-library"
    private const val PREFS = "foundation_reader_settings"
    private const val KEY = "library_volume"
    private const val KEY_NAME = "library_volume_name"
    private const val MOVING = "offline-library.moving"

    // The move journal (written before each phase, so a move cut short by a
    // killed process is finished or undone the next time the library opens).
    private const val MOVE_PHASE = "library_move_phase"
    private const val MOVE_FROM = "library_move_from"
    private const val MOVE_TO = "library_move_to"
    private const val PHASE_COPYING = "copying"
    private const val PHASE_SWITCHED = "switched"

    private fun prefs(context: Context) =
        context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The chosen location's ID (internal unless the user moved it). */
    fun chosenId(context: Context): String = prefs(context).getString(KEY, INTERNAL) ?: INTERNAL

    /** Internal storage first, then every removable volume the app can use. */
    fun choices(context: Context): List<StorageChoice> {
        val app = context.applicationContext
        val manager = app.getSystemService(StorageManager::class.java)
        val internal = StorageChoice(
            INTERNAL, "Phone storage", app.filesDir, removable = false,
            freeBytes = allocatableBytes(app, app.filesDir),
        )
        val cards = app.getExternalFilesDirs(null).filterNotNull().mapNotNull { dir ->
            val removable = try {
                Environment.isExternalStorageRemovable(dir)
            } catch (_: IllegalArgumentException) {
                false
            }
            if (!removable) return@mapNotNull null
            val volume = manager?.getStorageVolume(dir)
            val mounted = Environment.getExternalStorageState(dir) == Environment.MEDIA_MOUNTED
            StorageChoice(
                id = volume?.uuid ?: dir.absolutePath,
                name = volume?.getDescription(app) ?: "SD card",
                base = if (mounted) dir else null,
                removable = true,
                freeBytes = if (mounted) dir.usableSpace else 0,
            )
        }
        val chosen = chosenId(app)
        // The chosen card, even while it is out, so the app can say so.
        val missing = if (chosen != INTERNAL && cards.none { it.id == chosen }) {
            listOf(
                StorageChoice(
                    chosen, prefs(app).getString(KEY_NAME, "SD card") ?: "SD card",
                    base = null, removable = true, freeBytes = 0,
                ),
            )
        } else {
            emptyList()
        }
        return listOf(internal) + cards + missing
    }

    /** The current choice. */
    fun chosen(context: Context): StorageChoice =
        choices(context).first { it.id == chosenId(context) }

    /** The library folder to open; throws if its card is not available. */
    fun libraryDir(context: Context): File {
        recoverInterruptedMove(context)
        val choice = chosen(context)
        return choice.libraryDir ?: throw LibraryUnavailableException(choice.name)
    }

    /** Free bytes for downloads on the chosen location's volume. */
    fun freeBytes(context: Context): Long {
        val choice = chosen(context)
        return choice.base?.let { allocatableBytes(context.applicationContext, it) } ?: 0
    }

    private fun allocatableBytes(context: Context, dir: File): Long = try {
        val storage = context.getSystemService(StorageManager::class.java)
        storage.getAllocatableBytes(storage.getUuidForPath(dir))
    } catch (ignored: Exception) {
        ignored.rethrowIfCancelled()
        dir.usableSpace
    }

    /** Use internal storage again without moving anything (for a lost card). */
    fun useInternalWithoutMoving(context: Context) {
        check(prefs(context).edit().putString(KEY, INTERNAL).remove(KEY_NAME).commit())
    }

    /**
     * Finish or undo a move the process did not live to complete. Before the
     * switch (still copying, or the copy renamed into place but not yet
     * chosen) the copy is removed and the old location stays in use; after
     * it, the old copy is removed. Returns what was done, or null if there
     * was nothing to do. A location that is not available (a card that is
     * out) is left for later, and the journal kept.
     */
    fun recoverInterruptedMove(context: Context): String? {
        val prefs = prefs(context)
        val phase = prefs.getString(MOVE_PHASE, null) ?: return null
        val from = prefs.getString(MOVE_FROM, null)?.let(::File)
        val toBase = prefs.getString(MOVE_TO, null)?.let(::File)
        val done = when (phase) {
            PHASE_COPYING -> {
                // Written only after the target was checked to have no
                // library folder, so whatever is there now is this move's.
                if (toBase == null || !toBase.isDirectory) return null
                File(toBase, MOVING).deleteRecursively()
                File(toBase, LIBRARY).deleteRecursively()
                "An interrupted move was undone; the offline data stayed where it was."
            }
            PHASE_SWITCHED -> {
                if (from != null && from.parentFile?.isDirectory != true) return null
                from?.deleteRecursively()
                "An interrupted move was finished; the old copy was removed."
            }
            else -> "An unknown move record was cleared."
        }
        check(prefs.edit().remove(MOVE_PHASE).remove(MOVE_FROM).remove(MOVE_TO).commit())
        return done
    }

    /** Bytes in a folder tree (no links followed; FAT has none). */
    fun treeBytes(dir: File): Long =
        dir.walkTopDown().filter { it.isFile }.sumOf { it.length() }

    /**
     * Copy the library from [from] to [to], verifying every file's SHA-256,
     * then let [verifyOpens] open the copy. Only then is the choice switched
     * and the old copy deleted. On any failure the partial copy is removed and
     * the old location stays in use. `staging/` (interrupted-install residue)
     * is not copied. The caller must have closed the library. A journal
     * records each phase first, so a move cut short by a killed process is
     * undone, or finished once switched, by [recoverInterruptedMove].
     * [deleteOld] removes the old copy (tests interrupt it).
     */
    fun move(
        context: Context,
        from: StorageChoice,
        to: StorageChoice,
        onProgress: (done: Long, total: Long) -> Unit,
        verifyOpens: (File) -> Unit,
        deleteOld: (File) -> Unit = { it.deleteRecursively() },
    ) {
        recoverInterruptedMove(context)
        val source = from.libraryDir ?: throw LibraryUnavailableException(from.name)
        val base = to.base ?: throw LibraryUnavailableException(to.name)
        val target = File(base, LIBRARY)
        if (target.exists()) {
            throw IOException("${to.name} already has an offline library folder; nothing was moved.")
        }
        val files = if (source.exists()) {
            source.walkTopDown().onEnter { it.name != "staging" || it.parentFile != source }
                .filter { it.isFile }.toList()
        } else {
            emptyList()
        }
        val total = files.sumOf { it.length() }
        if (total + MARGIN > to.freeBytes) {
            throw IOException(
                "${to.name} has ${OfflineArticleText.bytes(to.freeBytes)} free; " +
                    "the library needs ${OfflineArticleText.bytes(total)}. Nothing was moved.",
            )
        }
        val staged = File(base, MOVING)
        staged.deleteRecursively()
        val prefs = prefs(context)
        if (!prefs.edit().putString(MOVE_PHASE, PHASE_COPYING)
                .putString(MOVE_FROM, source.absolutePath)
                .putString(MOVE_TO, base.absolutePath).commit()
        ) {
            throw IOException("Could not record the move; nothing was moved.")
        }
        val clearJournal = { prefs.edit().remove(MOVE_PHASE).remove(MOVE_FROM).remove(MOVE_TO).commit() }
        try {
            var done = 0L
            for (file in files) {
                val relative = file.relativeTo(source).path
                val copy = File(staged, relative)
                copy.parentFile?.mkdirs()
                val sourceHash = copyHashing(file, copy) { n -> done += n; onProgress(done, total) }
                if (sha256(copy) != sourceHash || copy.length() != file.length()) {
                    throw IOException("$relative did not copy correctly; nothing was moved.")
                }
            }
            if (!staged.exists()) staged.mkdirs()
            if (!staged.renameTo(target)) throw IOException("Could not finish the move; nothing was moved.")
            try {
                verifyOpens(target)
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                target.deleteRecursively()
                throw error
            }
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            staged.deleteRecursively()
            clearJournal()
            throw error
        }
        // The new location and the journal's "switched" phase in one commit.
        val saved = prefs.edit()
            .putString(KEY, to.id)
            .putString(KEY_NAME, to.name)
            .putString(MOVE_PHASE, PHASE_SWITCHED)
            .commit()
        if (!saved) {
            target.deleteRecursively()
            clearJournal()
            throw IOException("Could not save the new location; nothing was moved.")
        }
        deleteOld(source)
        clearJournal()
    }

    /** Space kept free beyond the library itself. */
    private const val MARGIN = 64L * 1024 * 1024

    private fun copyHashing(from: File, to: File, counted: (Long) -> Unit): String {
        val digest = MessageDigest.getInstance("SHA-256")
        from.inputStream().use { input ->
            to.outputStream().use { output ->
                val buffer = ByteArray(1 shl 20)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    digest.update(buffer, 0, read)
                    output.write(buffer, 0, read)
                    counted(read.toLong())
                }
                output.fd.sync()
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }

    private fun sha256(file: File): String {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(1 shl 20)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
