package org.foundationlibrary.reader

import android.content.SharedPreferences
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import uniffi.wiki_ffi.OmittedImage
import uniffi.wiki_ffi.UnavailableImage

/*
 * The images notice, once dismissed, stays away from that article until the
 * set of image volumes it lacks changes. The record is one string in the
 * app's preferences: a line per article, the newest last, so that it survives
 * restarts and updates without growing for ever.
 */

/** The volumes an article lacks, as one comparable value; empty when it lacks none. */
internal fun missingVolumes(unavailable: List<UnavailableImage>): String =
    // Older packs do not say which volume holds an image.
    unavailable.map { it.volume?.lineage ?: "?" }.distinct().sorted().joinToString(",")

internal object DismissedNotices {
    const val KEY = "dismissed_image_notices"
    const val MAX = 300

    /** An article's identity. */
    fun article(project: String, pageId: ULong): String = "$project:$pageId"

    private fun decode(stored: String?): Map<String, String> = stored.orEmpty().lineSequence()
        .mapNotNull { line ->
            val tab = line.indexOf('\t')
            if (tab > 0) line.substring(0, tab) to line.substring(tab + 1) else null
        }
        .toMap(LinkedHashMap())

    private fun encode(entries: Map<String, String>): String =
        entries.entries.toList().takeLast(MAX).joinToString("\n") { "${it.key}\t${it.value}" }

    fun isDismissed(stored: String?, article: String, volumes: String): Boolean =
        decode(stored)[article] == volumes

    /** The record with [article] dismissed while it lacks [volumes]. */
    fun dismiss(stored: String?, article: String, volumes: String): String {
        val entries = LinkedHashMap(decode(stored))
        entries.remove(article)
        entries[article] = volumes
        return encode(entries)
    }

    /**
     * The record without [article] if it was dismissed while lacking other
     * volumes than [volumes]; null when there is nothing to change.
     */
    fun forgetIfChanged(stored: String?, article: String, volumes: String): String? {
        val entries = LinkedHashMap(decode(stored))
        val before = entries[article] ?: return null
        if (before == volumes) return null
        entries.remove(article)
        return encode(entries)
    }
}

/**
 * The images notice of the article shown: whether it was dismissed (kept in
 * [preferences], so across restarts) and whether its list of volumes is open
 * ([open]: the article whose list is, saved with the screen's state).
 */
internal class ImageNoticeState(
    private val preferences: SharedPreferences,
    private val open: MutableState<String?>,
) {
    private var record by mutableStateOf(
        try {
            preferences.getString(DismissedNotices.KEY, null)
        } catch (_: ClassCastException) {
            null
        },
    )

    private fun keep(changed: String) {
        record = changed
        // Losing it only shows a notice again.
        preferences.edit().putString(DismissedNotices.KEY, changed).apply()
    }

    /** [document] as it is to be shown: with the notice unless it was dismissed. */
    fun page(
        project: String,
        pageId: ULong,
        document: String,
        unavailable: List<UnavailableImage>,
        omitted: List<OmittedImage>,
    ): String {
        val article = DismissedNotices.article(project, pageId)
        val body = withShortImageNotes(document)
        if (DismissedNotices.isDismissed(record, article, missingVolumes(unavailable))) return body
        // REM-014 and REM-014.2: images this article cannot show, and what
        // its pack left out.
        return withImageNotice(
            body,
            ImageAvailabilityText.articleBanner(unavailable),
            ImageAvailabilityText.omittedLine(omitted),
            volumesOpen = open.value == article,
        )
    }

    /** An article is now shown. */
    fun shown(project: String, pageId: ULong, unavailable: List<UnavailableImage>) {
        val article = DismissedNotices.article(project, pageId)
        // An open list is kept only while its page is shown.
        if (open.value != article) open.value = null
        DismissedNotices.forgetIfChanged(record, article, missingVolumes(unavailable))?.let(::keep)
    }

    fun dismiss(project: String, pageId: ULong, unavailable: List<UnavailableImage>) {
        val article = DismissedNotices.article(project, pageId)
        keep(DismissedNotices.dismiss(record, article, missingVolumes(unavailable)))
    }

    fun toggleVolumes(project: String, pageId: ULong) {
        val article = DismissedNotices.article(project, pageId)
        open.value = if (open.value == article) null else article
    }
}
