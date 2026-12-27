package org.foundationlibrary.reader

import java.net.URI
import java.net.URISyntaxException
import java.net.URLDecoder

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
    private const val FONT_PATH = "/fonts/"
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
    /** The bundled fonts the article stylesheet names (wiki-source `STYLE`). */
    val FONTS = setOf(
        "literata_regular.ttf",
        "literata_bold.ttf",
        "literata_italic.ttf",
        "literata_bold_italic.ttf",
        "inter_regular.ttf",
        "inter_semibold.ttf",
        "stix_two_math.otf",
    )

    /**
     * The bundled font a page asks for at `https://foundation.invalid/fonts/<name>`,
     * exactly one of [FONTS]; anything else (another name, a query, another
     * host, a main-frame load) is not a font request.
     */
    fun fontName(url: String, mainFrame: Boolean): String? {
        if (mainFrame) return null
        return try {
            val request = URI(url)
            val name = request.rawPath?.removePrefix(FONT_PATH)
            name.takeIf {
                request.scheme == "https" && request.host == HOST && request.port == -1 &&
                    request.rawQuery == null && request.rawFragment == null && request.userInfo == null &&
                    request.rawPath.startsWith(FONT_PATH) && it in FONTS
            }
        } catch (_: URISyntaxException) {
            null
        }
    }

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
     * nothing in this WebView, which left the image unseen), on a page of
     * the theme's [background] with a white backing behind the image itself
     * (diagrams are often black lines on transparency), and allowed to load nothing but images of the reserved origin.
     */
    fun viewerDocument(digest: String, background: String = "#fff"): String {
        require(digest.length == 64 && digest.all { it in '0'..'9' || it in 'a'..'f' })
        require(Regex("#[0-9a-f]{3}|#[0-9a-f]{6}").matches(background))
        return """<!doctype html><html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,minimum-scale=1,maximum-scale=10">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src $ORIGIN; style-src 'unsafe-inline'">
<title>Image</title>
<style>
html,body{margin:0;height:100%;background:$background}
body{display:flex;align-items:center;justify-content:center}
img{display:block;width:100%;height:auto;max-height:100%;object-fit:contain;background:#fff}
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
        // A section name of our own links may hold characters no URI can
        // (`{`, `|`, a lone `%`), which WebView passes on as they are.
        val own = url.startsWith(ORIGIN + ARTICLE_PATH)
        val uri = try {
            URI(if (own) url.substringBefore('#') else url)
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
        val fragment = if (own) {
            decodeEscapes(url.substringAfter('#', "")).takeIf { it.isNotEmpty() }
        } else {
            uri.fragment?.takeIf { it.isNotEmpty() }
        }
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

    private val ESCAPES = Regex("(%[0-9A-Fa-f]{2})+")

    /** Percent-escapes read as UTF-8; a `%` that begins none stays. */
    private fun decodeEscapes(text: String): String =
        ESCAPES.replace(text) { URLDecoder.decode(it.value, "UTF-8") }
}

/** One search result: the article, and where it comes from if offline. */
data class SearchResult(val entry: ReaderEntry, val source: String?)

/** Where an offline search result is read from: its pack, or saved. */
fun offlineResultSource(packName: String): String =
    if (packName.isEmpty()) "Saved article" else "In $packName"

/**
 * One opened article in the reader's back stack: from an installed pack or a
 * saved copy, or [online] from live Wikipedia (MOB-002).
 */
data class ReaderEntry(
    val project: String,
    val pageId: Long,
    val title: String,
    val online: Boolean = false,
)

/**
 * The page the reader shows, for bookmarks and history (MOB-004): from an
 * installed pack or a saved copy, or [online] from live Wikipedia, whose [title] is then kept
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
 * Where a saved bookmark or visit opens: from an installed pack or saved copy
 * when one has the page ([packTitle]), else live from Wikipedia when it was saved while read
 * live ([liveTitle]), else nowhere.
 */
fun savedPageEntry(project: String, pageId: Long, packTitle: String?, liveTitle: String?): ReaderEntry? = when {
    packTitle != null -> ReaderEntry(project, pageId, packTitle)
    liveTitle != null -> ReaderEntry(project, pageId, liveTitle, online = true)
    else -> null
}

/** One stop in the reader's history: an article, or a page of search results. */
sealed interface ReaderStop {
    data class Page(val entry: ReaderEntry) : ReaderStop

    /**
     * The results of searching for [query], on Wikipedia when [online], else
     * in the packs. [hits] is null after the app was restored from saved
     * state, which keeps only the words: the search runs again when shown.
     * [scrollIndex] and [scrollOffset] are where the list was left.
     */
    data class Results(
        val query: String,
        val online: Boolean,
        val hits: List<SearchResult>?,
        val scrollIndex: Int = 0,
        val scrollOffset: Int = 0,
    ) : ReaderStop
}

/**
 * The reader's in-app history, kept only while the app runs (never written
 * to storage): Back and Forward move between the articles and search results
 * seen, like a browser. Opening something new drops what was ahead. Bounded
 * so a long reading session cannot grow without limit.
 */
data class ReaderNavigation(
    val stops: List<ReaderStop> = emptyList(),
    /** The stop shown; -1 is the welcome page before the first stop. */
    val position: Int = stops.lastIndex,
) {
    val stop: ReaderStop? get() = stops.getOrNull(position)

    /** The search results shown, if the current stop is a page of them. */
    val results: ReaderStop.Results? get() = stop as? ReaderStop.Results

    /** The article shown, or under search results the one read before them. */
    val current: ReaderEntry?
        get() = stops.take(position + 1).lastOrNull { it is ReaderStop.Page }
            ?.let { (it as ReaderStop.Page).entry }

    /** Every article in the history, behind and ahead (for scroll positions). */
    val entries: List<ReaderEntry> get() = stops.mapNotNull { (it as? ReaderStop.Page)?.entry }

    /**
     * Back from the first article leaves the app, as before; back from
     * search results first opened goes to the welcome page.
     */
    val canGoBack: Boolean get() = position > 0 || (position == 0 && stops[0] is ReaderStop.Results)
    val canGoForward: Boolean get() = position < stops.lastIndex

    fun open(entry: ReaderEntry): ReaderNavigation {
        val shown = (stop as? ReaderStop.Page)?.entry
        if (shown?.project == entry.project && shown.pageId == entry.pageId && shown.online == entry.online) {
            return this
        }
        return push(ReaderStop.Page(entry))
    }

    /** New results replace results being shown (a refined search), else follow the current stop. */
    fun showResults(query: String, online: Boolean, hits: List<SearchResult>): ReaderNavigation {
        val found = ReaderStop.Results(query, online, hits)
        return if (results != null) {
            ReaderNavigation(stops.take(position) + found, position)
        } else {
            push(found)
        }
    }

    /** The results at [at], found again after a restore, if they are still the same search. */
    fun refound(at: Int, query: String, online: Boolean, hits: List<SearchResult>): ReaderNavigation {
        val there = stops.getOrNull(at) as? ReaderStop.Results ?: return this
        if (there.query != query || there.online != online || there.hits != null) return this
        return copy(stops = stops.toMutableList().also { it[at] = there.copy(hits = hits) })
    }

    /** Remember where the results list shown was scrolled to. */
    fun withResultsScroll(index: Int, offset: Int): ReaderNavigation {
        val shown = results ?: return this
        return copy(stops = stops.toMutableList().also { it[position] = shown.copy(scrollIndex = index, scrollOffset = offset) })
    }

    /** Step back from search results shown (keeping them ahead), else stay. */
    fun leaveResults(): ReaderNavigation = if (results != null) back() else this

    fun back(): ReaderNavigation = if (canGoBack) copy(position = position - 1) else this

    fun forward(): ReaderNavigation = if (canGoForward) copy(position = position + 1) else this

    private fun push(next: ReaderStop): ReaderNavigation {
        val kept = (stops.take(position + 1) + next).takeLast(MAX_DEPTH)
        return ReaderNavigation(kept, kept.lastIndex)
    }

    /**
     * Flat form for saved instance state: the position, then each stop.
     * Search results keep only their words and source, not the hits.
     */
    fun save(): List<String> = listOf(FORMAT, position.toString()) + stops.flatMap {
        when (it) {
            is ReaderStop.Page -> listOf(
                PAGE, it.entry.project, it.entry.pageId.toString(), it.entry.title,
                if (it.entry.online) ONLINE else PACK,
            )
            is ReaderStop.Results -> listOf(RESULTS, it.query, if (it.online) ONLINE else PACK)
        }
    }

    companion object {
        const val MAX_DEPTH = 50
        private const val FORMAT = "reader-history-2"
        private const val PAGE = "page"
        private const val RESULTS = "results"
        private const val ONLINE = "online"
        private const val PACK = "pack"

        /** Restores [save] output; malformed input yields an empty history. */
        fun restore(saved: List<*>?): ReaderNavigation {
            if (saved == null || saved.size < 2 || saved[0] != FORMAT) return ReaderNavigation()
            val position = (saved[1] as? String)?.toIntOrNull() ?: return ReaderNavigation()
            val stops = mutableListOf<ReaderStop>()
            var at = 2
            fun source(value: Any?): Boolean? = when (value) {
                ONLINE -> true
                PACK -> false
                else -> null
            }
            while (at < saved.size) {
                when (saved[at]) {
                    PAGE -> {
                        if (at + 5 > saved.size) return ReaderNavigation()
                        val project = saved[at + 1] as? String
                        val id = (saved[at + 2] as? String)?.toLongOrNull()
                        val title = saved[at + 3] as? String
                        val online = source(saved[at + 4])
                        if (project == null || id == null || id <= 0 || title == null || online == null) {
                            return ReaderNavigation()
                        }
                        stops += ReaderStop.Page(ReaderEntry(project, id, title, online))
                        at += 5
                    }
                    RESULTS -> {
                        if (at + 3 > saved.size) return ReaderNavigation()
                        val query = saved[at + 1] as? String
                        val online = source(saved[at + 2])
                        if (query.isNullOrBlank() || online == null) return ReaderNavigation()
                        stops += ReaderStop.Results(query, online, hits = null)
                        at += 3
                    }
                    else -> return ReaderNavigation()
                }
            }
            if (stops.size > MAX_DEPTH || position !in -1..stops.lastIndex) return ReaderNavigation()
            return ReaderNavigation(stops, position)
        }
    }
}
