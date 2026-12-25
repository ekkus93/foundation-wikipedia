package org.foundationlibrary.reader

import uniffi.wiki_ffi.OmittedImage
import uniffi.wiki_ffi.RepairAction
import uniffi.wiki_ffi.RepairKind
import uniffi.wiki_ffi.UnavailableImage
import uniffi.wiki_ffi.VolumeDependency
import uniffi.wiki_ffi.VolumeStatus

/**
 * REM-014: what the app says about an article pack's image volumes, and the
 * repair actions it offers. Pure, so the wording is unit-tested; the states
 * and actions themselves come from Rust (`LibraryPack.volumes`,
 * `repairActions`) and are never re-derived here.
 */
object ImageAvailabilityText {
    /** One line about a volume, worded by its status; null when it is present. */
    fun volumeLine(volume: VolumeDependency): String? {
        val name = volume.lineage
        return when (volume.status) {
            VolumeStatus.PRESENT -> null
            VolumeStatus.NOT_INSTALLED -> "Image volume $name is not installed."
            VolumeStatus.FILE_MISSING ->
                "Image volume $name is installed, but its file is missing."
            VolumeStatus.DAMAGED -> "Image volume $name is installed, but its file is damaged."
            VolumeStatus.FAILED_VERIFICATION ->
                "Image volume $name is installed, but it failed verification."
            VolumeStatus.OTHER_SOURCE ->
                "Image volume $name is present, but from another source; it is not used."
        }
    }

    /** A volume's state in a few words, beside its name in the pack's list. */
    fun stateLabel(status: VolumeStatus): String = when (status) {
        VolumeStatus.PRESENT -> "Installed"
        VolumeStatus.NOT_INSTALLED -> "Not installed"
        VolumeStatus.FILE_MISSING -> "File missing"
        VolumeStatus.DAMAGED -> "File damaged"
        VolumeStatus.FAILED_VERIFICATION -> "Failed verification"
        VolumeStatus.OTHER_SOURCE -> "From another source, not used"
    }

    /** Lines for every volume that is not present, in the order given. */
    fun volumeLines(volumes: List<VolumeDependency>): List<String> =
        volumes.mapNotNull(::volumeLine)

    /**
     * One line for a pack with several volumes not present, in place of a
     * line each; null when there are fewer than two.
     */
    fun volumesSummary(textInstalled: Boolean, volumes: List<VolumeDependency>): String? {
        val absent = volumes.filter { it.status != VolumeStatus.PRESENT }
        if (absent.size < 2) return null
        val state = if (absent.all { it.status == VolumeStatus.NOT_INSTALLED }) {
            "not installed"
        } else {
            "not available"
        }
        val count = "${absent.size} image volumes are $state."
        return if (textInstalled) "Text installed. $count" else count
    }

    /**
     * The one-line state of an article pack's text and images. Never says the
     * pack works fully offline unless its text is installed and every image
     * volume is present. Null when the text is not installed (the pack's own
     * condition note says why).
     */
    fun summary(textInstalled: Boolean, imagesComplete: Boolean): String? = when {
        !textInstalled -> null
        imagesComplete -> "Text and images installed."
        else -> "Text installed. Images incomplete."
    }

    /** The button label for an action. */
    fun actionLabel(action: RepairAction): String = when (action.kind) {
        RepairKind.DOWNLOAD_OFFICIAL_VOLUME -> "Download ${action.lineage} (official)"
        RepairKind.IMPORT_VOLUME_FILE -> "Import ${action.lineage} from a file"
        RepairKind.RESTORE_VOLUME_FILE -> "Restore ${action.lineage} from its file"
    }

    /** Shown beside a disabled official download: its pack is not in the verified catalog yet. */
    const val REFRESH_CATALOG_HINT =
        "Refresh the official catalog to download missing volumes, or import their files."

    /** Shown when a volume download is asked for while another download is running. */
    const val VOLUME_DOWNLOAD_BUSY_MESSAGE =
        "Another download is running. Download this volume when it finishes."

    /** True for actions that open the pack file picker. */
    fun usesFilePicker(kind: RepairKind): Boolean = kind != RepairKind.DOWNLOAD_OFFICIAL_VOLUME

    /**
     * REM-014.2: one line naming what the pack deliberately left out of this
     * article, by category, e.g. "Left out of this pack: too large to pack
     * (1), map not drawn (2)." Labels come from Rust. Null when nothing was
     * left out. Never offers a repair: no volume holds these.
     */
    fun omittedLine(omitted: List<OmittedImage>): String? {
        if (omitted.isEmpty()) return null
        val counts = omitted.groupingBy { it.label }.eachCount()
        return "Left out of this pack: " +
            counts.entries.joinToString(", ") { (label, n) -> "$label ($n)" } + "."
    }

    /**
     * What the reader says about the images an open article cannot show: the
     * [headline] counts them and their volumes; [volumeLines] name each
     * volume (with its state where they differ), for whoever asks.
     */
    data class ArticleBanner(val headline: String, val volumeLines: List<String>)

    /** Null when every image can be shown. */
    fun articleBanner(unavailable: List<UnavailableImage>): ArticleBanner? {
        if (unavailable.isEmpty()) return null
        val n = unavailable.size
        val images = if (n == 1) "1 image in this article is not available offline"
        else "$n images in this article are not available offline"
        val volumes = unavailable.mapNotNull { it.volume }.distinctBy { it.lineage }
        // Older packs do not say which volume holds an image.
        if (volumes.isEmpty()) {
            val whose = if (n == 1) "its" else "their"
            return ArticleBanner("$images: $whose image volume is not installed.", emptyList())
        }
        val count = volumes.size
        // "Not installed" only when that is what is wrong with all of them.
        val state = if (volumes.all { it.status == VolumeStatus.NOT_INSTALLED }) "not installed" else "unavailable"
        val why = if (count == 1) "1 image volume is $state" else "$count image volumes are $state"
        // Names only when the headline already says what is wrong with each.
        val lines = volumes.map {
            when {
                state == "not installed" -> it.lineage
                it.status == VolumeStatus.PRESENT -> "${it.lineage} · Does not hold them"
                else -> "${it.lineage} · ${stateLabel(it.status)}"
            }
        }
        return ArticleBanner("$images: $why.", lines)
    }
}
