package org.foundationlibrary.reader

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.LibraryPack
import uniffi.wiki_ffi.OfficialCatalogInfo
import uniffi.wiki_ffi.OfficialPackInfo
import uniffi.wiki_ffi.PackKind
import uniffi.wiki_ffi.PackReview
import uniffi.wiki_ffi.PackTrust

/*
 * "Update all": what one approval covers, and the loop that updates those
 * packs one at a time. The loop runs inside the folder import's machinery
 * ([FolderImportRun]): the same worker, notice, Stop, retry and merge batch.
 */

/** Stands for "an Update all" where [PendingImport] names a folder. */
internal val UPDATES_TREE: Uri get() = Uri.parse("updates://official")

/*
 * Room for the search index during an Update all, on top of the downloads:
 * a fixed headroom for the batch plus an amount for each of its packs.
 *
 * Measured on a PC (ext4 on NVMe) on 2026-12-24, with the store merging in
 * bounded steps during a batch (ADR 0014,
 * docs/REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md): updating 49 article
 * packs, the database and its log together peaked at 2,034 MB from a start of
 * 1,176 MB, 858 MB more, about 17.5 MB a pack; the old entries wait to be
 * rewritten, and the log stayed near 50 MB. Importing the same packs into an
 * empty library peaked 38 MB above its end size.
 *
 * The allowance is at least twice what was measured (2.2 times at 49 packs).
 * The phone, exFAT, a nearly full card and batches of a few packs are
 * unmeasured. Each pack is also checked before it starts, for its download
 * plus HOLDING_FREE_MARGIN_BYTES.
 */
internal const val UPDATE_INDEX_HEADROOM_BYTES = 256L shl 20
internal const val UPDATE_INDEX_BYTES_PER_PACK = 32L shl 20

/** The search index allowance for a batch of [packs] packs. */
internal fun updateIndexAllowanceBytes(packs: Int): Long =
    if (packs == 0) 0 else UPDATE_INDEX_HEADROOM_BYTES + packs * UPDATE_INDEX_BYTES_PER_PACK

/** Network failures in a row after which the batch waits for the person. */
private const val NETWORK_FAILURES_BEFORE_PAUSE = 3

/** How often a running download is checked against the download policy. */
private const val NETWORK_POLL_MILLIS = 500L

/** One pack the person approved updating. */
data class PackUpdateItem(
    val packId: String,
    val lineage: String,
    val project: String,
    val version: ULong,
    val previousVersion: ULong,
    /** The most this pack was approved to download, images included. */
    val downloadBytes: Long,
    val title: String,
    /** It was tried and failed. */
    val failed: Boolean = false,
) {
    /** One line of [PendingImport]. */
    fun encode(): String = listOf(
        packId, lineage, project, version, previousVersion, downloadBytes,
        if (failed) "failed" else "waiting",
        title.replace('\t', ' ').replace('\n', ' '),
    ).joinToString("\t")

    companion object {
        fun decode(line: String): PackUpdateItem? {
            val parts = line.split("\t")
            if (parts.size != 8) return null
            return PackUpdateItem(
                packId = parts[0],
                lineage = parts[1],
                project = parts[2],
                version = parts[3].toULongOrNull() ?: return null,
                previousVersion = parts[4].toULongOrNull() ?: return null,
                downloadBytes = parts[5].toLongOrNull() ?: return null,
                failed = parts[6] == "failed",
                title = parts[7],
            )
        }
    }
}

/** What the one review of an Update all says. */
internal data class UpdateAllPlan(
    val items: List<PackUpdateItem>,
    val publisher: String,
    val generated: String,
    /** Still to download, at most: images two packs share are counted twice. */
    val downloadBytes: Long,
    /** Estimate of the extra space the batch may need. */
    val extraBytes: Long,
    val freeBytes: Long,
    /** Packs that also download images. */
    val withImages: Int,
    val mobileData: Boolean,
    /** Titles of packs left out because the installed copy differs. */
    val leftOut: List<String>,
    /** Not even the smallest of them fits. */
    val nothingFits: Boolean,
) {
    val mayNotFit: Boolean get() = extraBytes > freeBytes
}

/**
 * What "Update all" would do with [catalog]'s updates for the [installed]
 * packs. A pack whose installed copy is not this project's pack from a
 * verified publisher is left for its own review. (Today the Rust library
 * offers no such update; this does not rely on it.)
 */
internal fun planUpdateAll(
    catalog: OfficialCatalogInfo,
    installed: List<LibraryPack>,
    freeBytes: Long,
    mobileData: Boolean,
): UpdateAllPlan {
    val (same, different) = packUpdates(catalog).partition { update ->
        installed.any {
            it.lineage == update.lineage && it.kind == PackKind.ARTICLES &&
                it.project == update.project && it.trust == PackTrust.VERIFIED_PUBLISHER
        }
    }
    val download = updateBytes(same)
    return UpdateAllPlan(
        items = same.map { it.asUpdateItem() },
        publisher = catalog.publisher,
        generated = catalog.generated,
        downloadBytes = download,
        extraBytes = download + updateIndexAllowanceBytes(same.size),
        freeBytes = freeBytes,
        withImages = same.count { it.downloadBytes > it.bytes },
        mobileData = mobileData,
        leftOut = different.map { it.title },
        nothingFits = same.isNotEmpty() &&
            same.minOf { it.requiredFreeBytes.toLong() } + HOLDING_FREE_MARGIN_BYTES > freeBytes,
    )
}

private fun OfficialPackInfo.asUpdateItem() = PackUpdateItem(
    packId = packId,
    lineage = lineage,
    project = project,
    version = version,
    previousVersion = updatesVersion ?: 0u,
    downloadBytes = downloadBytes.toLong(),
    title = title,
)

/**
 * Whether a review's licence sentence names the same article text licence as
 * [installedName], an installed pack's licence as its notices give it. Both
 * sentences are worded by Rust; wording this does not know counts as
 * different, so the pack is left for its own review.
 */
internal fun sameTextLicence(installedName: String, reviewNotice: String): Boolean {
    val named = "the licence the pack names as "
    val expected = when {
        installedName == "a licence this pack does not state" ->
            "Article text: no licence stated by this pack."
        installedName.startsWith(named) ->
            "Article text: licence named ${installedName.removePrefix(named)} by this pack."
        else -> "Article text: $installedName."
    }
    return reviewNotice.startsWith(expected)
}

/** What an Update all needs of the offline library, so it is testable on the JVM. */
interface PackUpdater {
    suspend fun <T> batch(block: suspend () -> T): T

    /** [RustOfflineLibrary.finishSearch]: the merge a batch leaves. */
    suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit): Boolean
    suspend fun catalog(): OfficialCatalogInfo?

    /** The text licence of the installed article pack of [lineage]; null if it cannot be said. */
    suspend fun installedLicence(lineage: String): String?

    /** [RustOfflineLibrary.downloadOfficialPack]. */
    suspend fun download(
        packId: String,
        onProgress: (done: Long, total: Long) -> Unit,
        approve: suspend (PackReview) -> Boolean,
    )
}

fun RustOfflineLibrary.asUpdater(context: Context): PackUpdater {
    val library = this
    val app = context.applicationContext
    return object : PackUpdater {
        override suspend fun <T> batch(block: suspend () -> T) = library.batch(block)
        override suspend fun finishSearch(stop: () -> Boolean, onStep: (Int) -> Unit) =
            library.finishSearch(stop, onStep)
        override suspend fun catalog() = library.officialCatalog()
        override suspend fun installedLicence(lineage: String): String? {
            val pack = library.listPacks()
                .firstOrNull { it.lineage == lineage && it.kind == PackKind.ARTICLES }
                ?: return null
            return library.packNotices(pack.digest, 0, 1).licenseName
        }
        override suspend fun download(
            packId: String,
            onProgress: (done: Long, total: Long) -> Unit,
            approve: suspend (PackReview) -> Boolean,
        ) {
            library.downloadOfficialPack(app, packId, onProgress, approve)
        }
    }
}

/** What became of one pack of an Update all. */
sealed class UpdateOutcome {
    data object Updated : UpdateOutcome()

    /** Worth trying again. */
    data class Failed(val message: String) : UpdateOutcome()

    /** Not installed, because it is not what was approved. */
    data class NeedsReview(val reason: ReviewReason) : UpdateOutcome()
}

enum class ReviewReason { CHANGED, TRUST, LICENCE }

/** Why the whole batch waits for the person. */
sealed class UpdatePause {
    data class Blocked(val gate: DownloadGate) : UpdatePause()
    /** [detail] is what failed (REM-021.6). */
    data class Storage(val detail: String) : UpdatePause()
    data object NetworkFailing : UpdatePause()
}

/** The results so far, and why the run ended early if something other than Stop ended it. */
data class UpdateRun(
    val results: List<Pair<PackUpdateItem, UpdateOutcome>>,
    val pause: UpdatePause? = null,
)

/**
 * Update [items] one at a time, as one [PackUpdater.batch]. A pack that
 * fails does not stop the rest; a network the policy does not allow, a full
 * disk or a network that keeps failing does, leaving the rest to be resumed.
 * [gate] is asked before each pack, with the space it needs, and while it
 * downloads, so a change to mobile data stops the transfer. [shouldStop] is
 * checked between packs.
 */
suspend fun updatePacks(
    updater: PackUpdater,
    items: List<PackUpdateItem>,
    gate: (neededBytes: Long?) -> DownloadGate,
    shouldStop: () -> Boolean = { false },
    onPack: (index: Int, item: PackUpdateItem) -> Unit = { _, _ -> },
    onBytes: (done: Long, total: Long) -> Unit = { _, _ -> },
    pollMillis: Long = NETWORK_POLL_MILLIS,
    report: (Throwable) -> Unit = ::logUnexpectedPackError,
): UpdateRun = updater.batch {
    val results = mutableListOf<Pair<PackUpdateItem, UpdateOutcome>>()
    var pause: UpdatePause? = null
    var networkFailures = 0
    for ((index, item) in items.withIndex()) {
        if (shouldStop()) break
        onPack(index, item)
        val entry = updater.catalog()?.packs?.firstOrNull { it.packId == item.packId }
        if (entry != null && entry.installed && entry.version == item.version) {
            results += item to UpdateOutcome.Updated
            continue
        }
        if (entry == null || entry.version != item.version || entry.updatesVersion == null ||
            entry.downloadBytes.toLong() > item.downloadBytes
        ) {
            results += item to UpdateOutcome.NeedsReview(ReviewReason.CHANGED)
            continue
        }
        val allowed = gate(entry.requiredFreeBytes.toLong() + HOLDING_FREE_MARGIN_BYTES)
        if (allowed != DownloadGate.Allowed) {
            pause = UpdatePause.Blocked(allowed)
            break
        }
        var refused: ReviewReason? = null
        var blocked: DownloadGate? = null
        try {
            val licence = updater.installedLicence(item.lineage)
            coroutineScope {
                val download = async {
                    updater.download(item.packId, onBytes) { review ->
                        refused = refusal(review, item, licence)
                        refused == null
                    }
                }
                val watcher = launch {
                    while (true) {
                        delay(pollMillis)
                        val now = gate(null)
                        if (now != DownloadGate.Allowed) {
                            blocked = now
                            download.cancel()
                            break
                        }
                    }
                }
                try {
                    download.await()
                } finally {
                    watcher.cancel()
                }
            }
            networkFailures = 0
            results += item to UpdateOutcome.Updated
        } catch (error: CancellationException) {
            // Cancelled from outside (the system stopped the work): resumed later.
            // Otherwise the watcher stopped the transfer, and what arrived is kept.
            pause = UpdatePause.Blocked(blocked ?: throw error)
            break
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            val stoppedByPolicy = blocked ?: gate(null).takeIf { it != DownloadGate.Allowed }
            val reason = refused
            when {
                reason != null -> results += item to UpdateOutcome.NeedsReview(reason)
                error is LibraryException.AlreadyInstalled ->
                    results += item to UpdateOutcome.Updated
                error is LibraryException.NewerVersionInstalled ->
                    results += item to UpdateOutcome.NeedsReview(ReviewReason.CHANGED)
                error is LibraryUnavailableException -> throw error
                stoppedByPolicy != null -> pause = UpdatePause.Blocked(stoppedByPolicy)
                error is LibraryException.Storage ->
                    pause = UpdatePause.Storage(error.detail)
                error is LibraryException.Network &&
                    ++networkFailures >= NETWORK_FAILURES_BEFORE_PAUSE -> {
                    results += item to UpdateOutcome.Failed(packErrorMessage(error, report))
                    pause = UpdatePause.NetworkFailing
                }
                else -> results += item to UpdateOutcome.Failed(packErrorMessage(error, report))
            }
            if (pause != null) break
        }
    }
    UpdateRun(results, pause)
}

/** Why [review] is not what the person approved for [item], if it is not. */
private fun refusal(review: PackReview, item: PackUpdateItem, licence: String?): ReviewReason? =
    when {
        review.trust != PackTrust.VERIFIED_PUBLISHER -> ReviewReason.TRUST
        review.project != item.project -> ReviewReason.CHANGED
        // An image volume the pack needs.
        review.kind == PackKind.IMAGES -> null
        review.lineage != item.lineage || review.version != item.version -> ReviewReason.CHANGED
        licence == null || !sameTextLicence(licence, review.licenseNotice) -> ReviewReason.LICENCE
        else -> null
    }

/** The packs still owed: those that failed, and, after a pause, those not tried. */
internal fun updatesOwed(items: List<PackUpdateItem>, run: UpdateRun): List<PackUpdateItem> {
    val failed = run.results.filter { it.second is UpdateOutcome.Failed }
        .map { it.first.copy(failed = true) }
    if (run.pause == null) return failed
    val tried = run.results.map { it.first.packId }.toSet()
    return failed + items.filter { it.packId !in tried }
}

/** One message for a finished, stopped or paused Update all. */
internal fun updateSummary(context: Context, total: Int, run: UpdateRun): String {
    val res = context.resources
    val updated = run.results.count { it.second == UpdateOutcome.Updated }
    val failed = run.results.mapNotNull { (item, outcome) ->
        (outcome as? UpdateOutcome.Failed)?.let { item.title to it.message }
    }
    val review = run.results.mapNotNull { (item, outcome) ->
        (outcome as? UpdateOutcome.NeedsReview)?.let { item.title to it.reason }
    }
    val lines = mutableListOf<String>()
    lines += if (failed.isEmpty()) {
        context.getString(R.string.update_all_updated, updated)
    } else {
        context.getString(R.string.update_all_updated_failed, updated, failed.size)
    }
    for ((title, message) in failed) {
        lines += context.getString(R.string.update_all_pack_line, title, message)
    }
    for ((title, reason) in review) {
        val why = context.getString(
            when (reason) {
                ReviewReason.CHANGED -> R.string.update_all_review_changed
                ReviewReason.TRUST -> R.string.update_all_review_trust
                ReviewReason.LICENCE -> R.string.update_all_review_licence
            },
        )
        lines += context.getString(R.string.update_all_pack_line, title, why)
    }
    val left = total - run.results.size
    val pause = run.pause
    if (pause != null) {
        val why = when (pause) {
            is UpdatePause.Blocked -> downloadGateMessage(pause.gate)
            is UpdatePause.Storage ->
                context.getString(R.string.update_all_paused_storage) + errorDetail(pause.detail)
            UpdatePause.NetworkFailing -> context.getString(R.string.update_all_paused_network)
        }
        if (left > 0) lines += res.getQuantityString(R.plurals.update_all_paused_left, left, left)
        why?.let { lines += it }
    } else if (left > 0) {
        lines += res.getQuantityString(R.plurals.update_all_stopped_left, left, left)
    }
    if (failed.isNotEmpty() || left > 0 || review.isNotEmpty()) {
        lines += context.getString(R.string.update_all_old_usable)
    }
    return lines.joinToString("\n")
}
