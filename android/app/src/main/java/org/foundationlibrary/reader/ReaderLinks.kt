package org.foundationlibrary.reader

import java.net.URI
import java.net.URISyntaxException

/** Where a tapped link in an article document may go (MOB-002). */
sealed interface ReaderLink {
    /** Another article, resolved by title within the installed offline packs. */
    data class Article(val title: String, val fragment: String?) : ReaderLink

    /** An anchor in the current document; the WebView scrolls to it. */
    data class InPage(val fragment: String) : ReaderLink

    /** An outside web page; opened only by explicit user choice. */
    data class External(val url: String) : ReaderLink

    /** Anything else (other schemes, malformed URLs): ignored. */
    data object Blocked : ReaderLink
}

/**
 * Classifies URLs from documents built by `wiki_source::reader_document`,
 * which rewrites article links to [ORIGIN]`/wiki/<Title>`. Pure, so it can be
 * unit-tested without Android.
 */
object ReaderLinks {
    const val ORIGIN = "https://foundation.invalid"
    private const val HOST = "foundation.invalid"
    private const val ARTICLE_PATH = "/wiki/"
    private const val MEDIA_PATH = "/media/"
    private const val VIEWER_PATH = "/viewer/"
    private const val MAX_TITLE_LENGTH = 512

    /**
     * Whether a WebView request asks for exactly the document currently
     * shown (same reserved origin and decoded path, no query). Only that
     * main-frame request is answered with the document; all others are
     * refused.
     */
    fun isDocumentRequest(url: String, mainFrame: Boolean, documentUrl: String?): Boolean {
        if (!mainFrame || documentUrl == null) return false
        return try {
            val request = URI(url)
            val document = URI(documentUrl)
            request.scheme.equals("https", ignoreCase = true) &&
                request.host.equals(HOST, ignoreCase = true) &&
                request.port == -1 && request.rawQuery == null && request.userInfo == null &&
                request.path != null && request.path == document.path &&
                document.host.equals(HOST, ignoreCase = true)
        } catch (_: URISyntaxException) {
            false
        }
    }

    /**
     * The SHA-256 of a pack image request ([ORIGIN]`/media/<sha256>`, as the
     * Rust sanitizer writes it), or `null`. Never a main-frame navigation.
     */
    fun imageDigest(url: String, mainFrame: Boolean): String? {
        if (mainFrame) return null
        return try {
            val request = URI(url)
            val digest = request.rawPath?.removePrefix(MEDIA_PATH)
            digest.takeIf {
                request.scheme == "https" && request.host == HOST && request.port == -1 &&
                    request.rawQuery == null && request.rawFragment == null && request.userInfo == null &&
                    request.rawPath.startsWith(MEDIA_PATH) &&
                    it != null && it.length == 64 && it.all { c -> c in '0'..'9' || c in 'a'..'f' }
            }
        } catch (_: URISyntaxException) {
            null
        }
    }

    /** Where the full-screen viewer page for one pack image is served. */
    fun viewerUrl(digest: String): String = "$ORIGIN$VIEWER_PATH$digest"

    /**
     * The full-screen viewer page: one pack image at the full width of the
     * screen (sized by width only: heights in percent or `vh` resolve to
     * nothing in this WebView, which left the image unseen), on
     * white in both themes (diagrams are often black lines on transparency),
     * and allowed to load nothing but images of the reserved origin.
     */
    fun viewerDocument(digest: String): String {
        require(digest.length == 64 && digest.all { it in '0'..'9' || it in 'a'..'f' })
        return """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,minimum-scale=1,maximum-scale=10">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src $ORIGIN; style-src 'unsafe-inline'">
<title>Image</title>
<style>
html,body{margin:0;background:#fff}
img{display:block;width:100%;height:auto}
</style></head><body><img src="$ORIGIN$MEDIA_PATH$digest" alt="Image"></body></html>
"""
    }

    /**
     * Image sources a live Wikipedia page may load (MOB-002), the same as
     * `ONLINE_IMAGE_PREFIXES` in `wiki_source::reader_document`: Wikimedia's
     * media hosts and its formula renderer. Never a page (main frame), and
     * nothing with a port, credentials or an unusual character.
     */
    fun onlineImageAllowed(url: String, mainFrame: Boolean): Boolean {
        if (mainFrame || url.length > 2048) return false
        if (url.any { it.code <= 0x20 || it.code >= 0x7f || it in "\"\\<>`" }) return false
        return ONLINE_IMAGE_PREFIXES.any { url.startsWith(it) }
    }

    private val ONLINE_IMAGE_PREFIXES = listOf(
        "https://upload.wikimedia.org/",
        "https://thumb.wikimedia.org/",
        "https://wikimedia.org/api/rest_v1/media/math/render/",
    )

    /**
     * SEC-001: hosts on this phone or its local network (IP literals in any
     * spelling, `localhost`, local-only names). An article has no reason to
     * link there, and a tap could send a request to a router or printer.
     */
    fun localNetworkHost(hostname: String): Boolean {
        val host = hostname.lowercase().trimEnd('.')
        if (host.startsWith("[")) return true
        val numeric = host.isNotEmpty() && host.split('.').all { label ->
            label.matches(Regex("0x[0-9a-f]+")) || (label.isNotEmpty() && label.all { it in '0'..'9' })
        }
        return numeric || host == "localhost" ||
            listOf(".localhost", ".local", ".internal", ".lan", ".home.arpa").any { host.endsWith(it) }
    }

    /** Longest link followed or offered. */
    private const val MAX_URL_LENGTH = 8192

    /** Unicode bidirectional-formatting characters. */
    private val BIDI_CONTROLS = setOf(
        '\u061C', '\u200E', '\u200F',
        '\u202A', '\u202B', '\u202C', '\u202D', '\u202E',
        '\u2066', '\u2067', '\u2068', '\u2069',
    )

    fun classify(url: String, currentDocumentUrl: String?): ReaderLink {
        // SEC-001: control and bidirectional-formatting characters can make
        // a link read as somewhere else; such a link goes nowhere (as on
        // the desktop).
        if (url.length > MAX_URL_LENGTH || url.any { it.isISOControl() || it in BIDI_CONTROLS }) {
            return ReaderLink.Blocked
        }
        val uri = try {
            URI(url)
        } catch (_: URISyntaxException) {
            return ReaderLink.Blocked
        }
        val scheme = uri.scheme?.lowercase() ?: return ReaderLink.Blocked
        if (scheme != "https" && scheme != "http") return ReaderLink.Blocked
        val host = uri.host?.lowercase() ?: return ReaderLink.Blocked
        if (host != HOST) {
            return if (uri.userInfo == null && !localNetworkHost(host)) {
                ReaderLink.External(url)
            } else {
                ReaderLink.Blocked
            }
        }
        if (scheme != "https" || uri.port != -1 || uri.rawQuery != null) return ReaderLink.Blocked
        val path = uri.path ?: return ReaderLink.Blocked
        if (!path.startsWith(ARTICLE_PATH)) return ReaderLink.Blocked
        val fragment = uri.fragment?.takeIf { it.isNotEmpty() }
        val current = currentDocumentUrl?.let {
            try {
                URI(it).path
            } catch (_: URISyntaxException) {
                null
            }
        }
        if (current == path) {
            return fragment?.let { ReaderLink.InPage(it) } ?: ReaderLink.Blocked
        }
        val title = path.removePrefix(ARTICLE_PATH).replace('_', ' ').trim()
        if (title.isEmpty() || title.length > MAX_TITLE_LENGTH || title.any { it.isISOControl() }) {
            return ReaderLink.Blocked
        }
        return ReaderLink.Article(title, fragment)
    }
}

/**
 * One opened article in the reader's back stack: from the active pack, or
 * [online] from live Wikipedia (MOB-002).
 */
/** One search result: the article, and where it comes from if offline. */
data class SearchResult(val entry: ReaderEntry, val source: String?)

/** Where an offline search result is read from: its pack, or saved. */
fun offlineResultSource(snapshotId: String): String =
    if (snapshotId.isEmpty()) "Saved article" else "In $snapshotId"

data class ReaderEntry(
    val project: String,
    val pageId: Long,
    val title: String,
    val online: Boolean = false,
)

/**
 * The page the reader shows, for bookmarks and history (MOB-004): from the
 * active pack, or [online] from live Wikipedia, whose [title] is then kept
 * with the bookmark or visit because no pack can name it later.
 */
data class ShownPage(
    val project: String,
    val pageId: Long,
    val revisionId: Long,
    val title: String,
    val online: Boolean,
) {
    /** The title to store, only for a live page. */
    val liveTitle: String? get() = title.takeIf { online }
}

/**
 * Where a saved bookmark or visit opens: from the active pack when it has the
 * page ([packTitle]), else live from Wikipedia when it was saved while read
 * live ([liveTitle]), else nowhere.
 */
fun savedPageEntry(project: String, pageId: Long, packTitle: String?, liveTitle: String?): ReaderEntry? = when {
    packTitle != null -> ReaderEntry(project, pageId, packTitle)
    liveTitle != null -> ReaderEntry(project, pageId, liveTitle, online = true)
    else -> null
}

/**
 * The reader's in-app history: Back returns to the previous article. Bounded
 * so a long reading session cannot grow without limit.
 */
data class ReaderNavigation(val entries: List<ReaderEntry> = emptyList()) {
    val current: ReaderEntry? get() = entries.lastOrNull()
    val canGoBack: Boolean get() = entries.size > 1

    fun open(entry: ReaderEntry): ReaderNavigation {
        if (current?.project == entry.project && current?.pageId == entry.pageId &&
            current?.online == entry.online
        ) {
            return this
        }
        return ReaderNavigation((entries + entry).takeLast(MAX_DEPTH))
    }

    fun back(): ReaderNavigation =
        if (canGoBack) ReaderNavigation(entries.dropLast(1)) else this

    /** Flat form for saved instance state. */
    fun save(): List<String> = entries.flatMap {
        listOf(it.project, it.pageId.toString(), it.title, if (it.online) ONLINE else PACK)
    }

    companion object {
        const val MAX_DEPTH = 50
        private const val ONLINE = "online"
        private const val PACK = "pack"

        /** Restores [save] output; malformed input yields an empty stack. */
        fun restore(saved: List<*>?): ReaderNavigation {
            if (saved == null || saved.size % 4 != 0) return ReaderNavigation()
            val entries = saved.chunked(4).map { (project, pageId, title, source) ->
                val id = (pageId as? String)?.toLongOrNull()
                if (project !is String || title !is String || id == null || id <= 0 ||
                    (source != ONLINE && source != PACK)
                ) {
                    return ReaderNavigation()
                }
                ReaderEntry(project, id, title, online = source == ONLINE)
            }
            return ReaderNavigation(entries.takeLast(MAX_DEPTH))
        }
    }
}
