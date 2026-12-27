package org.foundationlibrary.reader

import androidx.compose.foundation.text.input.rememberTextFieldState
import android.content.Context
import android.annotation.SuppressLint
import android.net.Uri
import android.util.Log
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.View
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.res.stringResource
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import java.io.ByteArrayInputStream
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.RustOfflineLibrary
import org.foundationlibrary.reader.rust.RustWikipediaOnline
import uniffi.wiki_ffi.LibraryException
import uniffi.wiki_ffi.OnlinePage
import uniffi.wiki_ffi.ReaderPage

/** What the reader shows in the article WebView. */
private sealed interface ReaderContent {
    data object Welcome : ReaderContent
    /** [arrival] is where to go first; [nonce] repeats a citation's. */
    data class Article(val page: ReaderPage, val arrival: Arrival? = null, val nonce: Long = 0) : ReaderContent
    /** A live Wikipedia revision (MOB-002); its images load from Wikimedia. */
    data class Online(val page: OnlinePage, val arrival: Arrival? = null) : ReaderContent
}

/**
 * A place in a page to go to as it is first shown: the section a link named,
 * or a cited passage. Once there ([done]) the reader's own place counts.
 * Used on the main thread only.
 */
private class Arrival(val fragment: String) {
    var done = false

    /** [url] at this place. Chromium matches the decoded name to an id. */
    fun address(url: String) = "$url#${Uri.encode(fragment)}"
}

/** The place still to be gone to. */
private val ReaderContent.arrival: Arrival?
    get() = when (this) {
        is ReaderContent.Article -> arrival
        is ReaderContent.Online -> arrival
        ReaderContent.Welcome -> null
    }?.takeUnless { it.done }

/** Names the article a view is for: the same one laid out again keeps its view. */
private fun articleKey(online: Boolean, project: String, pageId: Long) =
    "${if (online) "online" else "pack"}:$project:$pageId"

private fun ReaderContent.articleKey() = when (this) {
    is ReaderContent.Article -> articleKey(false, page.project, page.pageId.toLong())
    is ReaderContent.Online -> articleKey(true, page.project, page.pageId.toLong())
    ReaderContent.Welcome -> "welcome"
}

/** The Wikipedia read online. */
internal const val ONLINE_PROJECT = "enwiki"

/** User-facing text for a failed online request. */
internal fun onlineErrorMessage(error: Throwable): String = when (error) {
    is LibraryException.Network, is java.io.IOException ->
        "Could not reach Wikipedia. Check your connection and try again."
    is LibraryException.InvalidInput -> "That search was not valid."
    is LibraryException.Storage ->
        "Storage error. Check free space and try again." + errorDetail(error.detail)
    else -> "Wikipedia's reply could not be checked, so it was not shown."
}

/** Shown instead of an online page while Work offline is on. */
internal const val ONLINE_NEEDS_NETWORK =
    "Reading Wikipedia online needs Work offline to be off."

/**
 * Every request other than the current document is refused: the document has
 * no scripts or styles to fetch, and the reserved origin never reaches the
 * network. The only other answered request is a pack image (PACK-003):
 * [imageResponse] serves it from an installed pack or a saved article,
 * re-hashed in Rust.
 */
internal fun refuseResource(): WebResourceResponse =
    WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", emptyMap(), ByteArrayInputStream(ByteArray(0)))

/** One verified image of an installed pack or saved article, or a refusal if none holds it. */
internal fun imageResponse(library: RustOfflineLibrary?, digest: String): WebResourceResponse {
    val reading = android.os.SystemClock.elapsedRealtime()
    val image = try {
        library?.readImageBlocking(digest)
    } catch (ignored: Exception) {
        ignored.rethrowIfCancelled()
        null
    } ?: return refuseResource()
    // REM-017: measured on the device from this line.
    Log.i(
        "FoundationLibrary",
        "Read an image (${image.bytes.size} bytes) in ${android.os.SystemClock.elapsedRealtime() - reading} ms",
    )
    return WebResourceResponse(
        image.mime,
        null,
        200,
        "OK",
        mapOf(
            "Cache-Control" to "no-store",
            "X-Content-Type-Options" to "nosniff",
            "Content-Security-Policy" to PACK_IMAGE_CSP,
        ),
        ByteArrayInputStream(image.bytes),
    )
}

/**
 * Sent with every pack image, the same as `wiki_store::pack_media::PACK_IMAGE_CSP`:
 * a packed SVG shown as an image runs nothing and loads nothing, and even
 * opened as a document it could not.
 */
internal const val PACK_IMAGE_CSP = "default-src 'none'; style-src 'unsafe-inline'; sandbox"

/** The pack image under the last touch (its SHA-256), linked or not, or `null`. */
internal fun tappedImage(view: WebView): String? {
    val hit = view.hitTestResult
    if (hit.type != WebView.HitTestResult.IMAGE_TYPE &&
        hit.type != WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE
    ) {
        return null
    }
    return ReaderLinks.imageDigest(hit.extra ?: return null, mainFrame = false)
}

/** The current document, served by the WebView client for its exact URL. */
/** Bundled font files by the name the article stylesheet uses. */
private val FONT_FILES = mapOf(
    "literata_regular.ttf" to R.font.literata_regular,
    "literata_bold.ttf" to R.font.literata_bold,
    "literata_italic.ttf" to R.font.literata_italic,
    "literata_bold_italic.ttf" to R.font.literata_bold_italic,
    "inter_regular.ttf" to R.font.inter_regular,
    "inter_semibold.ttf" to R.font.inter_semibold,
    "stix_two_math.otf" to R.font.stix_two_math,
)

/** One of the app's bundled fonts, or a refusal. */
internal fun fontResponse(context: android.content.Context?, name: String): WebResourceResponse {
    val id = FONT_FILES[name] ?: return refuseResource()
    val stream = try {
        context?.resources?.openRawResource(id)
    } catch (_: android.content.res.Resources.NotFoundException) {
        null
    } ?: return refuseResource()
    val type = if (name.endsWith(".otf")) "font/otf" else "font/ttf"
    return WebResourceResponse(type, null, 200, "OK", mapOf("Cache-Control" to "max-age=86400"), stream)
}

internal fun documentResponse(html: String): WebResourceResponse = WebResourceResponse(
    "text/html",
    "utf-8",
    200,
    "OK",
    mapOf("Cache-Control" to "no-store"),
    ByteArrayInputStream(html.toByteArray(Charsets.UTF_8)),
)

/**
 * MOB-002 article reader: search live Wikipedia or every installed pack, read an
 * article in a locked-down WebView, follow article links within the same
 * source and go Back through the articles opened. While Work offline is on
 * nothing is requested online.
 */
@SuppressLint("ClickableViewAccessibility") // taps only open an image; TalkBack double-tap sends the same tap
@Composable
fun ArticleReader(
    dark: Boolean,
    hidden: Boolean,
    workingOffline: Boolean,
    hideFromAccessibility: Boolean,
    onMessage: (message: String, externalUrl: String?) -> Unit,
    modifier: Modifier = Modifier,
    citation: CitationRequest? = null,
    onCitationConsumed: () -> Unit = {},
    onArticleShown: (ArticleChatTarget?) -> Unit = {},
    onPageShown: (ShownPage?) -> Unit = {},
    openEntry: ReaderEntry? = null,
    onOpenConsumed: () -> Unit = {},
    /** Open the pack manager, at this pack (its digest) when one is known. */
    onManagePacks: (pack: String?) -> Unit = {},
    controls: ReaderControls = remember { ReaderControls() },
    /** The chat sheet, actions menu or Settings is open above the reader: Back belongs to it. */
    overlayOpen: Boolean = false,
    /** The height at the foot that the floating toolbar covers. */
    bottomOverlay: Dp = 0.dp,
) {
    val context = LocalContext.current
    val focusManager = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    var library by remember { mutableStateOf<RustOfflineLibrary?>(null) }
    // MOBPACK-004: why the offline library could not be opened (card out).
    var libraryProblem by remember { mutableStateOf<String?>(null) }
    var searchProblem by remember { mutableStateOf<String?>(null) }
    var navigation by rememberSaveable(
        stateSaver = androidx.compose.runtime.saveable.listSaver<ReaderNavigation, String>(
            save = { it.save() },
            restore = { ReaderNavigation.restore(it) },
        ),
    ) { mutableStateOf(ReaderNavigation()) }
    var content by remember { mutableStateOf<ReaderContent>(ReaderContent.Welcome) }
    // Where each history entry was scrolled to; restored after recreation.
    var scroll by rememberSaveable(
        stateSaver = androidx.compose.runtime.saveable.listSaver<ReaderScroll, String>(
            save = { it.save() },
            restore = { ReaderScroll.restore(it) },
        ),
    ) { mutableStateOf(ReaderScroll()) }
    // What the WebView was last given, set when it is handed the document:
    // its callbacks can arrive before composed state becomes visible.
    val shownContent = remember { AtomicReference<ReaderContent>(ReaderContent.Welcome) }
    val shownEntries = remember { AtomicReference<List<ReaderEntry>>(emptyList()) }
    // True from loading a document until its saved position is restored, so
    // the reset to the top while loading is not recorded as the position.
    val loading = remember { java.util.concurrent.atomic.AtomicBoolean(false) }
    // When the current document started loading, for the REM-017 timing log.
    val loadStarted = remember { java.util.concurrent.atomic.AtomicLong(0) }
    // In saved instance state, as the field itself would be.
    val query = rememberTextFieldState()
    // The results list shown and the history position it belongs to, read
    // when leaving it so Back returns to the same place in the list.
    val resultsList = remember { AtomicReference<Pair<Int, LazyListState>?>(null) }
    // Search live Wikipedia or the installed packs: the user's choice, else
    // the packs when any is installed (offline first) and Wikipedia otherwise.
    var searchOnline by rememberSaveable { mutableStateOf<Boolean?>(null) }
    // Null until the library has opened and listed them.
    var hasPacks by remember { mutableStateOf<Boolean?>(null) }
    var installed by remember { mutableStateOf<InstalledArticles?>(null) }
    // REM-021.4: an older library being upgraded, or refused for lack of space.
    val upgrade by OfflineLibraryHolder.upgrade.collectAsState()
    val offlineNow by rememberUpdatedState(workingOffline)
    // Read on WebView background threads: no online image while offline.
    val offlineFlag = remember { java.util.concurrent.atomic.AtomicBoolean(workingOffline) }
    offlineFlag.set(workingOffline)
    var busy by remember { mutableStateOf(false) }
    // The search bar hides while an article is scrolled down.
    var barShown by remember { mutableStateOf(true) }
    val served = remember { AtomicReference<Pair<String, String>?>(null) }
    // A place to jump to once its page has fully loaded.
    val pendingArrival = remember { AtomicReference<Arrival?>(null) }
    // The section named by the link that opened an article, for that article.
    val section = remember { AtomicReference<Pair<ReaderEntry, Arrival>?>(null) }
    // The library for image requests, read on WebView background threads.
    val imageLibrary = remember { AtomicReference<RustOfflineLibrary?>(null) }
    // The chat citation to highlight while its article is the current entry.
    var highlight by remember { mutableStateOf<CitationRequest?>(null) }
    // The jump to its passage, by the citation's nonce: made once, not again
    // when the article is loaded again for Forward or a theme change.
    val citedArrival = remember { AtomicReference<Pair<Long, Arrival>?>(null) }
    // The pack image opened full screen (its SHA-256); survives rotation.
    var zoomed by rememberSaveable { mutableStateOf<String?>(null) }

    // A saved page chosen in Settings › History & Saved Content.
    LaunchedEffect(openEntry) {
        val entry = openEntry ?: return@LaunchedEffect
        onOpenConsumed()
        section.set(null)
        navigation = navigation.open(entry)
    }

    LaunchedEffect(citation) {
        val request = citation ?: return@LaunchedEffect
        onCitationConsumed()
        highlight = request
        section.set(null)
        navigation = navigation.open(
            ReaderEntry(request.target.project, request.target.pageId, request.target.title),
        )
    }

    /** Use the stored position of this exact revision when none is saved in state. */
    suspend fun restoreStoredPosition(project: String, pageId: Long, revisionId: Long) {
        if (scroll.at(project, pageId) != null) return
        val stored = try {
            ReaderStateHolder.get(context).position(project, pageId, revisionId)
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
            null
        } catch (_: LinkageError) {
            null
        } ?: return
        scroll = scroll.with(project, pageId, stored / 1_000_000f, navigation.entries)
    }

    val libraryChanges by remember(library) {
        library?.contentChanges ?: kotlinx.coroutines.flow.MutableStateFlow(0L)
    }.collectAsState()

    // Rechecked on returning from Settings, where packs may be installed.
    LaunchedEffect(library, hidden, libraryChanges) {
        val lib = library ?: return@LaunchedEffect
        hasPacks = try {
            val packs = lib.listPacks()
            installed = installedArticles(packs)
            packs.isNotEmpty()
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
            false
        }
    }

    // Again whenever the library is reopened (moved between phone storage
    // and a card): the object held before is closed.
    val libraryGeneration by OfflineLibraryHolder.generation.collectAsState()
    LaunchedEffect(libraryGeneration) {
        library = try {
            OfflineLibraryHolder.get(context).also { imageLibrary.set(it) }
        } catch (_: LinkageError) {
            onMessage("The offline reader is not available in this build.", null)
            hasPacks = false
            null
        } catch (_: LibraryException.NoRoomToUpgrade) {
            // The upgrade card says so; the packs are still there.
            null
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            hasPacks = false
            if (error is LibraryUnavailableException) libraryProblem = packErrorMessage(error)
            onMessage(packErrorMessage(error), null)
            null
        }
    }

    // REM-014.4: an offline page reloads when packs, image volumes or saved
    // articles change, so figures whose volume arrives later appear in it.
    // (An online page is not refetched for that.)
    val offlineContent = if (navigation.current?.online == true) 0L else libraryChanges

    // Load (or reload, e.g. on theme change, after restore, or when the
    // library's content changes) the current entry.
    LaunchedEffect(library, navigation.current, dark, highlight, offlineContent) {
        val entry = navigation.current
        if (entry == null) {
            content = ReaderContent.Welcome
            return@LaunchedEffect
        }
        val arrival = section.get()?.takeIf { it.first == entry }?.second
        if (entry.online) {
            if (offlineNow) {
                onMessage(ONLINE_NEEDS_NETWORK, null)
                content = ReaderContent.Welcome
                return@LaunchedEffect
            }
            content = try {
                RustWikipediaOnline.get(context).openPage(entry.project, entry.pageId, dark)
                    ?.let { ReaderContent.Online(it, arrival) }
                    ?: run {
                        onMessage("“${entry.title}” is no longer on Wikipedia.", null)
                        ReaderContent.Welcome
                    }
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                onMessage(onlineErrorMessage(error), null)
                ReaderContent.Welcome
            } catch (_: LinkageError) {
                onMessage("Online reading is not available in this build.", null)
                ReaderContent.Welcome
            }
            return@LaunchedEffect
        }
        val lib = library ?: return@LaunchedEffect
        val cite = highlight?.takeIf {
            it.target.project == entry.project && it.target.pageId == entry.pageId
        }
        if (cite != null) {
            val cited = try {
                lib.openReaderCitation(
                    cite.target.project,
                    cite.target.pageId,
                    cite.target.revisionId,
                    cite.blockId,
                    dark,
                )
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                onMessage(packErrorMessage(error), null)
                null
            }
            if (cited == null) {
                onMessage("The cited revision of “${entry.title}” is not in your offline packs.", null)
                highlight = null // reloads the current page without a highlight
            } else {
                if (!cited.located) {
                    onMessage("The cited passage is shown at the top: its exact place was not found.", null)
                }
                val jump = citedArrival.get()?.takeIf { it.first == cite.nonce }?.second
                    ?: Arrival(cited.fragment).also { citedArrival.set(cite.nonce to it) }
                content = ReaderContent.Article(cited.page, jump, cite.nonce)
            }
            return@LaunchedEffect
        }
        content = try {
            val opening = android.os.SystemClock.elapsedRealtime()
            lib.openReaderPage(entry.project, entry.pageId, dark)
                ?.also { page ->
                    Log.i(
                        "FoundationLibrary",
                        "Opened an article (${page.document.length} chars) in " +
                            "${android.os.SystemClock.elapsedRealtime() - opening} ms",
                    )
                }
                ?.also { page -> restoreStoredPosition(page.project, page.pageId.toLong(), page.revisionId.toLong()) }
                ?.let { ReaderContent.Article(it, arrival) }
                ?: run {
                    onMessage("“${entry.title}” is not in your offline packs or saved articles.", null)
                    ReaderContent.Welcome
                }
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            onMessage(packErrorMessage(error), null)
            ReaderContent.Welcome
        }
    }

    // Keep where each page was left across restarts too (Rust decides
    // whether it may: history on or the page bookmarked), once scrolling stops.
    LaunchedEffect(scroll) {
        val page = (content as? ReaderContent.Article)?.page ?: return@LaunchedEffect
        val fraction = scroll.at(page.project, page.pageId.toLong()) ?: return@LaunchedEffect
        delay(1_500)
        try {
            ReaderStateHolder.get(context).savePosition(
                page.project, page.pageId.toLong(), page.revisionId.toLong(), (fraction * 1_000_000).toInt(),
            )
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
            // Unsaved positions only mean starting at the top next time.
        } catch (_: LinkageError) {
        }
    }

    LaunchedEffect(content) {
        onPageShown(
            when (val shown = content) {
                is ReaderContent.Article -> shown.page.let {
                    ShownPage(it.project, it.pageId.toLong(), it.revisionId.toLong(), it.title, online = false)
                }
                is ReaderContent.Online -> shown.page.let {
                    ShownPage(it.project, it.pageId.toLong(), it.revisionId.toLong(), it.title, online = true)
                }
                ReaderContent.Welcome -> null
            },
        )
        onArticleShown(
            (content as? ReaderContent.Article)?.page?.let {
                ArticleChatTarget(it.project, it.pageId.toLong(), it.revisionId.toLong(), it.title)
            },
        )
    }

    // ADR 0010: prepare the shown offline article's passage vectors in the
    // background so questions about it use hybrid retrieval. Reading never
    // waits for it; any failure only means keyword search.
    val shownOffline = (content as? ReaderContent.Article)?.page
    LaunchedEffect(library, shownOffline?.project, shownOffline?.pageId, shownOffline?.revisionId) {
        val page = shownOffline ?: return@LaunchedEffect
        val lib = library ?: return@LaunchedEffect
        if (!OfflineLibraryHolder.awaitEmbeddingModel()) return@LaunchedEffect
        try {
            lib.prepareArticleVectors(page.project, page.pageId.toLong())
        } catch (error: kotlinx.coroutines.CancellationException) {
            throw error
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
        } catch (_: LinkageError) {
        }
    }

    /**
     * Move through the history: remember where the results list being left
     * was scrolled, and put a results page's words back in the search box.
     */
    fun go(step: (ReaderNavigation) -> ReaderNavigation) {
        // Leave the search box, so the keyboard closes and the article can
        // be scrolled.
        focusManager.clearFocus()
        val list = resultsList.get()?.takeIf { it.first == navigation.position }?.second
        val from = if (list == null) {
            navigation
        } else {
            navigation.withResultsScroll(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
        }
        val next = step(from)
        next.results?.let { query.replaceText(it.query) }
        navigation = next
    }

    fun openPage(project: String, pageId: Long, title: String, online: Boolean = false, fragment: String? = null) {
        highlight = null
        val entry = ReaderEntry(project, pageId, title, online)
        section.set(fragment?.let { entry to Arrival(it) })
        go { it.open(entry) }
    }

    /**
     * A link with a section led to the article already shown, by a redirect
     * to it: go there within the page.
     */
    fun jumpWithin(view: WebView, fragment: String) {
        if ((view as? SelectionWebView)?.retired != false) return
        val document = served.get()?.first ?: return
        view.loadUrl(Arrival(fragment).address(document))
    }

    fun followLink(view: WebView, title: String, fragment: String?) {
        // A link on a live page opens the live article it names.
        (content as? ReaderContent.Online)?.page?.let { current ->
            if (offlineNow) {
                onMessage(ONLINE_NEEDS_NETWORK, null)
                return
            }
            scope.launch {
                try {
                    val page = RustWikipediaOnline.get(context).openTitle(current.project, title, dark)
                    if (page == null) {
                        onMessage("“$title” is not on Wikipedia.", null)
                    } else if (fragment != null && page.pageId == current.pageId) {
                        jumpWithin(view, fragment)
                    } else {
                        openPage(page.project, page.pageId.toLong(), page.title, online = true, fragment = fragment)
                    }
                } catch (error: Exception) {
                    error.rethrowIfCancelled()
                    onMessage(onlineErrorMessage(error), null)
                } catch (_: LinkageError) {
                    onMessage("Online reading is not available in this build.", null)
                }
            }
            return
        }
        val lib = library ?: return
        val current = (content as? ReaderContent.Article)?.page ?: return
        val project = current.project
        scope.launch {
            try {
                val page = lib.openReaderTitle(project, title, dark)
                if (page == null) {
                    onMessage("“$title” is not in your offline packs or saved articles.", null)
                } else if (fragment != null && page.pageId == current.pageId) {
                    jumpWithin(view, fragment)
                } else {
                    openPage(page.project, page.pageId.toLong(), page.title, fragment = fragment)
                }
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                onMessage(packErrorMessage(error), null)
            }
        }
    }

    val online = searchesOnline(searchOnline, hasPacks, workingOffline)
    // The upgrade card covers the reader unless what it shows is from
    // Wikipedia, which needs no library.
    val shownOnline = navigation.results?.online ?: (content is ReaderContent.Online)
    val upgradeCard = upgrade?.takeUnless { hidden || shownOnline }

    /** Search Wikipedia or the packs; null (with the reason shown) when it fails. */
    suspend fun findHits(text: String, online: Boolean): List<SearchResult>? {
        searchProblem = null
        busy = true
        try {
            if (online) {
                return try {
                    RustWikipediaOnline.get(context).search(ONLINE_PROJECT, text)
                        .map {
                            SearchResult(
                                ReaderEntry(ONLINE_PROJECT, it.pageId.toLong(), it.title, online = true),
                                source = null,
                            )
                        }
                } catch (error: CancellationException) {
                    throw error
                } catch (error: Exception) {
                    error.rethrowIfCancelled()
                    searchProblem = onlineErrorMessage(error)
                    null
                } catch (_: LinkageError) {
                    searchProblem = "Online reading is not available in this build."
                    null
                }
            }
            return try {
                // MOBPACK-004: the library may have been unavailable (card
                // out) when the reader started; try again and say why if not.
                val lib = library ?: OfflineLibraryHolder.get(context).also {
                    imageLibrary.set(it)
                    library = it
                    libraryProblem = null
                }
                val searching = android.os.SystemClock.elapsedRealtime()
                val packNames = lib.listPacks().associate { it.digest to it.packId }
                lib.search(text).also {
                    val took = android.os.SystemClock.elapsedRealtime() - searching
                    Log.i("FoundationLibrary", "Offline search found ${it.size} in $took ms")
                }.map {
                    SearchResult(
                        ReaderEntry(it.project, it.pageId.toLong(), it.title),
                        source = offlineResultSource(packNames[it.pack] ?: it.pack),
                    )
                }
            } catch (error: CancellationException) {
                throw error
            } catch (error: LibraryUnavailableException) {
                // The library notice already explains why the card is unavailable.
                libraryProblem = packErrorMessage(error)
                null
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                searchProblem = packErrorMessage(error)
                null
            }
        } finally {
            busy = false
        }
    }

    fun search() {
        val text = query.text.toString().trim()
        if (text.isEmpty() || busy) return
        // QA-001: close the keyboard so the results are not covered (and,
        // in landscape, the search controls are not squeezed).
        focusManager.clearFocus()
        val from = online
        scope.launch {
            val hits = findHits(text, from) ?: return@launch
            go { it.showResults(text, from, hits) }
        }
    }

    // Back steps through the history; from the first article it leaves the
    // app as before.
    BackHandler(enabled = readerOwnsBack(hidden, navigation.canGoBack, overlayOpen)) {
        go { it.back() }
    }

    // The app's bottom bar moves through this history.
    SideEffect {
        controls.canGoBack = navigation.canGoBack
        controls.canGoForward = navigation.canGoForward
        controls.goBack = { go { it.back() } }
        controls.goForward = { go { it.forward() } }
    }
    // The article last seen, which a later one being loaded has not replaced.
    val seenArticle = remember { AtomicReference(ReaderContent.Welcome.articleKey()) }
    // A new page starts with the search bar showing. When another article is
    // on its way, the bar comes back with it (onRevealed below): sooner, it
    // would push down the old one, still on the screen.
    LaunchedEffect(navigation.position, navigation.stops.size) {
        val next = navigation.current
        if (navigation.results != null || next == null ||
            articleKey(next.online, next.project, next.pageId) == seenArticle.get()
        ) {
            barShown = true
        }
    }

    // What the article page is painted in; the reader's own surfaces match it.
    val pageColor = Color(ReaderBackground.argb(dark))
    // The page's bottom padding follows the tallest toolbar seen, so that it
    // does not change (and reload the page) when the toolbar is put away.
    val tallestToolbar = remember { floatArrayOf(0f) }
    tallestToolbar[0] = maxOf(tallestToolbar[0], bottomOverlay.value)
    val pagePadding = pageBottomPaddingDp(tallestToolbar[0])
    // Dismissal is kept across restarts; an open volume list across
    // configuration changes.
    val openVolumes = rememberSaveable { mutableStateOf<String?>(null) }
    val notice = remember {
        ImageNoticeState(
            context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE),
            openVolumes,
        )
    }
    // Where the page was when the notice was opened or closed, in pixels.
    val keptScroll = remember { java.util.concurrent.atomic.AtomicReference<Int?>(null) }
    LaunchedEffect(content) {
        val page = (content as? ReaderContent.Article)?.page ?: return@LaunchedEffect
        notice.shown(page.project, page.pageId, page.unavailableImages)
    }
    val welcome = welcomeText(context.resources, online, workingOffline, installed)
    fun newArticleView(viewContext: Context): SelectionWebView =
        SelectionWebView(viewContext).apply {
            controls.selecting = false
            ReaderWebViewPolicy.lockDown(settings)
            // No white flash before the first page draws.
            setBackgroundColor(ReaderBackground.argb(dark))
            // The reader's own "Ask about this" button follows the selection.
            onSelectionChanged = { controls.selecting = it }
            controls.askAboutSelection = { askAboutSelection() }
            // A tap on a pack image opens it full screen. The
            // reader runs no scripts, so the WebView's own hit
            // test says what was tapped.
            val taps = GestureDetector(
                viewContext,
                object : GestureDetector.SimpleOnGestureListener() {
                    // "Confirmed", a moment after the finger lifts:
                    // the hit test of a very quick tap is not
                    // ready when it lifts.
                    override fun onSingleTapConfirmed(event: MotionEvent): Boolean {
                        if (!retired) tappedImage(this@apply)?.let { zoomed = it }
                        return false
                    }
                },
            )
            setOnTouchListener { _, event ->
                if (event.actionMasked == MotionEvent.ACTION_DOWN) place.touched()
                taps.onTouchEvent(event)
                false
            }
            setOnScrollChangeListener { view, _, y, _, oldY ->
                // Not at the very end: hiding the bar makes the page
                // taller, which moves the end up and would read as
                // scrolling up.
                // Nor by a view not yet seen: the bar would move the old page.
                val unseen = (view.parent as? ArticleViewHost)?.covered == true
                if (!unseen && !loading.get() && !place.restoring && view.canScrollVertically(1)) {
                    // Hide the search bar on scrolling down, show it on
                    // scrolling up or near the top.
                    val step = (8 * view.resources.displayMetrics.density).toInt()
                    if (y < step * 6 || oldY - y > step) barShown = true
                    else if (y - oldY > step) barShown = false
                }
                if (loading.get()) return@setOnScrollChangeListener
                val fraction = place.scrolled(y) ?: return@setOnScrollChangeListener
                val page = (shownContent.get() as? ReaderContent.Article)?.page ?: return@setOnScrollChangeListener
                scroll = scroll.with(
                    page.project, page.pageId.toLong(),
                    fraction,
                    shownEntries.get(),
                )
            }
        }
    Column(modifier = modifier.fillMaxSize()) {
        if (!hidden && libraryProblem != null) {
            ReaderErrorLine(libraryProblem!!)
        }
        val problem = searchProblem
        if (!hidden && problem != null) {
            ReaderErrorLine(
                problem,
                modifier = Modifier.testTag("reader-search-problem")
                    .semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        // The search bar: one rounded field, the search button at its
        // start and where to search at its end. It hides while an article
        // is scrolled down and comes back on scrolling up.
        // Shown or hidden at once: an animated size change here left the
        // bar undrawn beside the WebView (emulator, 2026-12-09).
        if (!hidden && (barShown || navigation.results != null)) {
            ReaderSearchBar(
                query = query,
                online = online,
                ready = online || library != null,
                opening = library == null && libraryProblem == null,
                libraryNote = when (upgrade) {
                    is LibraryUpgrade.Running -> stringResource(R.string.library_upgrade_title)
                    is LibraryUpgrade.NoRoom -> stringResource(R.string.library_upgrade_search_closed)
                    null -> null
                },
                busy = busy,
                workingOffline = workingOffline,
                onSearch = { search() },
                onChooseSource = { chosen ->
                    searchOnline = chosen
                    searchProblem = null
                    go { it.leaveResults() }
                },
            )
        }
        Box(modifier = Modifier.fillMaxSize()) {
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { viewContext -> ArticleViewHost(viewContext) },
                onRelease = { host ->
                    controls.askAboutSelection = { false }
                    controls.selecting = false
                    host.release()
                },
                update = { host ->
                    val shown = content
                    host.pageColor = ReaderBackground.argb(dark)
                    host.onRevealed = {
                        seenArticle.set(it)
                        barShown = true
                    }
                    val view = host.viewFor(shown.articleKey(), ::newArticleView)
                    // Nothing of it is seen, and a hidden WebView reports no
                    // draw: nothing to wait for.
                    if (hidden) host.reveal(view)
                    view.webViewClient = object : WebViewClient() {
                        override fun onPageFinished(view: WebView?, url: String?) {
                            val web = view ?: return
                            // On a cold start the A54 (Samsung, Vulkan
                            // rendering) can leave the WebView's first frame
                            // drawn over the search bar until the WebView next
                            // redraws; ask it to redraw once laid out.
                            web.postInvalidateOnAnimation()
                            web.postDelayed({ web.invalidate() }, 300)
                            // Only the document being loaded now: an earlier
                            // page finishing late must not end the guard.
                            if (url?.substringBefore('#') != served.get()?.first) return
                            val place = (web as? SelectionWebView)?.place ?: return
                            val withFragment = url?.contains('#') == true
                            // The reader's place is where the view is now.
                            fun remember() {
                                val page = (shownContent.get() as? ReaderContent.Article)?.page ?: return
                                val kept = place.scrolled(web.scrollY) ?: return
                                scroll = scroll.with(page.project, page.pageId.toLong(), kept, shownEntries.get())
                            }
                            // A link within the page finishes it again, before
                            // the view has scrolled: the saved place is by now
                            // the old one, and must not be put back.
                            if (withFragment && place.finished) {
                                place.jumped()
                                loading.set(false)
                                val document = served.get()?.first
                                web.postVisualStateCallback(0, object : WebView.VisualStateCallback() {
                                    override fun onComplete(requestId: Long) {
                                        if (served.get()?.first == document) remember()
                                    }
                                })
                                return
                            }
                            // Once this document is drawn, it can be seen in
                            // place of what was there before.
                            val loadedDocument = served.get()?.first
                            fun revealWhenDrawn() = web.postVisualStateCallback(
                                0,
                                object : WebView.VisualStateCallback() {
                                    override fun onComplete(requestId: Long) {
                                        if (served.get()?.first != loadedDocument) return
                                        (web as? SelectionWebView)?.let(host::reveal)
                                    }
                                },
                            )
                            // The same page again, with the notice opened or
                            // closed: exactly where it was.
                            keptScroll.getAndSet(null)?.let { y ->
                                place.finished = true
                                val document = served.get()?.first
                                web.postVisualStateCallback(0, object : WebView.VisualStateCallback() {
                                    override fun onComplete(requestId: Long) {
                                        if (served.get()?.first != document) return
                                        loading.set(false)
                                        if (place.moved(web.scrollY)) remember() else web.scrollTo(0, y)
                                    }
                                })
                                return
                            }
                            loadStarted.getAndSet(0).takeIf { it > 0 }?.let { started ->
                                Log.i(
                                    "FoundationLibrary",
                                    "Showed the page in ${android.os.SystemClock.elapsedRealtime() - started} ms",
                                )
                            }
                            // The new document is loaded: now go to the place it
                            // was opened at, an in-page jump. Not if the reader
                            // moved it first, seen before it finished loading.
                            pendingArrival.getAndSet(null)?.let { jump ->
                                val document = served.get()?.first ?: return
                                loading.set(false)
                                if (!place.moved(web.scrollY)) {
                                    web.loadUrl(jump.address(document))
                                    return
                                }
                                jump.done = true
                            }
                            val arrival = shownContent.get().arrival
                            if (arrival != null) {
                                // Reported finished again before the jump.
                                if (!withFragment) return
                                place.finished = true
                                arrival.done = true
                                loading.set(false)
                                val document = served.get()?.first
                                web.postVisualStateCallback(0, object : WebView.VisualStateCallback() {
                                    override fun onComplete(requestId: Long) {
                                        if (served.get()?.first != document) return
                                        // Where the jump ended, the top for a
                                        // section the page does not have.
                                        remember()
                                        (web as? SelectionWebView)?.let(host::reveal)
                                    }
                                })
                                return
                            }
                            place.finished = true
                            val article = shownContent.get() as? ReaderContent.Article
                            // A link within the page was followed before the
                            // load was reported finished.
                            if (withFragment) place.jumped()
                            val saved = article
                                ?.let { scroll.at(it.page.project, it.page.pageId.toLong()) }
                            if (saved == null) {
                                loading.set(false)
                                revealWhenDrawn()
                                // The page can be scrolled before it has finished loading, and
                                // that scrolling was not recorded: record where the view is.
                                val page = article?.page ?: return
                                val kept = place.loaded(web.scrollY) ?: return
                                scroll = scroll.with(page.project, page.pageId.toLong(), kept, shownEntries.get())
                                return
                            }
                            // After the page has laid out, return to its place.
                            val document = served.get()?.first
                            web.postVisualStateCallback(0, object : WebView.VisualStateCallback() {
                                override fun onComplete(requestId: Long) {
                                    if (served.get()?.first != document) return // another page now
                                    loading.set(false)
                                    if (place.moved(web.scrollY)) {
                                        remember()
                                        revealWhenDrawn()
                                        return
                                    }
                                    // Seen only once it is where it was left.
                                    place.whenPlaced = { revealWhenDrawn() }
                                    place.restore(saved)
                                }
                            })
                        }

                        override fun shouldOverrideUrlLoading(
                            view: WebView?,
                            request: WebResourceRequest?,
                        ): Boolean {
                            val url = request?.url?.toString() ?: return true
                            // The welcome page's link to the pack manager.
                            if (url == MANAGE_PACKS_URL && content == ReaderContent.Welcome) {
                                onManagePacks(null)
                                return true
                            }
                            // The images notice's own links.
                            (content as? ReaderContent.Article)?.page?.let { page ->
                                when (url) {
                                    MANAGE_IMAGES_URL -> {
                                        scope.launch {
                                            onManagePacks(packOfArticle(library, page))
                                        }
                                        return true
                                    }
                                    DISMISS_NOTICE_URL -> {
                                        notice.dismiss(page.project, page.pageId, page.unavailableImages)
                                        return true
                                    }
                                    TOGGLE_VOLUMES_URL -> {
                                        keptScroll.set(view?.scrollY)
                                        notice.toggleVolumes(page.project, page.pageId)
                                        return true
                                    }
                                }
                            }
                            // A linked image opens full screen (the tap
                            // listener does that); its link is not followed.
                            if (view != null && tappedImage(view) != null) return true
                            val current = when (val shown = content) {
                                is ReaderContent.Article -> shown.page.baseUrl
                                is ReaderContent.Online -> shown.page.baseUrl
                                ReaderContent.Welcome -> null
                            }
                            return when (val link = ReaderLinks.classify(url, current)) {
                                is ReaderLink.InPage -> false
                                is ReaderLink.Article -> {
                                    view?.let { followLink(it, link.title, link.fragment) }
                                    true
                                }
                                is ReaderLink.External -> {
                                    onMessage(outsideLinkText(link.url), link.url)
                                    true
                                }
                                ReaderLink.Blocked -> true
                            }
                        }

                        // Runs on a WebView background thread: read only the
                        // atomically published current document.
                        override fun shouldInterceptRequest(
                            view: WebView?,
                            request: WebResourceRequest?,
                        ): WebResourceResponse? {
                            val shown = served.get() ?: return refuseResource()
                            val url = request?.url?.toString() ?: return refuseResource()
                            if (ReaderLinks.isDocumentRequest(url, request.isForMainFrame, shown.first)) {
                                return documentResponse(shown.second)
                            }
                            // The reader's own fonts, from the app, for any page.
                            ReaderLinks.fontName(url, request.isForMainFrame)?.let { name ->
                                return fontResponse(view?.context, name)
                            }
                            // A live page's images load from Wikimedia itself
                            // (null lets the WebView fetch it), never while
                            // Work offline is on.
                            if (shownContent.get() is ReaderContent.Online) {
                                return if (!offlineFlag.get() &&
                                    ReaderLinks.onlineImageAllowed(url, request.isForMainFrame)
                                ) {
                                    null
                                } else {
                                    refuseResource()
                                }
                            }
                            val digest = ReaderLinks.imageDigest(url, request.isForMainFrame)
                                ?: return refuseResource()
                            return imageResponse(imageLibrary.get(), digest)
                        }
                    }
                    shownEntries.set(navigation.entries)
                    // Only a live page may reach the network, and only while
                    // Work offline is off; the request filter above narrows
                    // that to Wikimedia's image hosts.
                    val block = shown !is ReaderContent.Online || workingOffline
                    // Work offline turned on: stop images still on their way.
                    if (workingOffline && !view.settings.blockNetworkLoads) view.stopLoading()
                    view.settings.blockNetworkLoads = block
                    val (url, plain) = when (shown) {
                        is ReaderContent.Article -> shown.page.baseUrl to shown.page.let { page ->
                            notice.page(
                                page.project, page.pageId, page.document,
                                page.unavailableImages, page.omittedImages,
                            )
                        }
                        is ReaderContent.Online -> shown.page.baseUrl to shown.page.document
                        ReaderContent.Welcome -> ReaderLinks.ORIGIN + "/" to welcomeHtml(dark, welcome)
                    }
                    val html = withAppStyle(plain, pagePadding)
                    val arrival = shown.arrival
                    val nonce = (shown as? ReaderContent.Article)?.nonce ?: 0
                    // Reload only when the document (or a citation tap) changes, so
                    // scrolling and in-page anchors survive unrelated recompositions.
                    // The tag holds the string the client serves, not a copy.
                    val loaded = LoadedPage(nonce, html)
                    if (view.tag != loaded) {
                        view.tag = loaded
                        // The document is served by the client above for this
                        // URL only (loadDataWithBaseURL with an https base is
                        // blocked as a network load by blockNetworkLoads). A
                        // fragment is not part of the request; it scrolls the
                        // loaded page to the section or cited passage.
                        served.set(url to html)
                        shownContent.set(shown)
                        loading.set(true)
                        (view as? SelectionWebView)?.place?.newPage()
                        loadStarted.set(android.os.SystemClock.elapsedRealtime())
                        // Loading the page already shown with a fragment added
                        // is only an in-page jump: the WebView would keep the
                        // old document, without the highlight. Load the page
                        // itself first, then jump (onPageFinished above).
                        // A view that has loaded nothing does the same, so
                        // that it has a page laid out to jump in.
                        val sameUrl = view.url?.substringBefore('#').let { it == null || it == url }
                        pendingArrival.set(arrival?.takeIf { sameUrl && keptScroll.get() == null })
                        view.loadUrl(if (arrival != null && !sameUrl) arrival.address(url) else url)
                    }
                    view.setBackgroundColor(ReaderBackground.argb(dark))
                    view.visibility = if (hidden) View.INVISIBLE else View.VISIBLE
                    view.importantForAccessibility = if (
                        hidden || hideFromAccessibility || upgradeCard != null
                    ) {
                        View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                    } else {
                        View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
                    }
                },
            )
            zoomed?.let { digest ->
                ImageViewer(digest, library) { zoomed = null }
            }
            val shownResults = navigation.results
            if (!hidden && shownResults != null) {
                val at = navigation.position
                // Restored from saved state with only the words: search again.
                if (shownResults.hits == null) {
                    LaunchedEffect(at, shownResults.query, shownResults.online) {
                        val hits = findHits(shownResults.query, shownResults.online) ?: return@LaunchedEffect
                        navigation = navigation.refound(at, shownResults.query, shownResults.online, hits)
                    }
                }
                val hits = shownResults.hits.orEmpty()
                key(at, shownResults.query, shownResults.online) {
                    val listState = rememberLazyListState(shownResults.scrollIndex, shownResults.scrollOffset)
                    SideEffect { resultsList.set(at to listState) }
                    LazyColumn(
                        state = listState,
                        // Ends above the toolbar, so that a row reached by
                        // keyboard is never behind it.
                        modifier = Modifier.fillMaxSize()
                            .background(pageColor)
                            .padding(bottom = bottomOverlay)
                            .semantics { contentDescription = "Search results" },
                    ) {
                        if (!shownResults.online) {
                            library?.let { lib ->
                                item(key = "search-preparation") {
                                    val preparation by lib.searchPreparation.collectAsState()
                                    SearchPreparationNote(
                                        preparation,
                                        Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                                    )
                                }
                            }
                        }
                        if (shownResults.hits == null) {
                            item {
                                Text(
                                    if (busy) "Searching again for “${shownResults.query}”…"
                                    else "Search for “${shownResults.query}” again with the Search button.",
                                    modifier = Modifier.padding(16.dp),
                                )
                            }
                        } else if (hits.isEmpty()) {
                            item {
                                Text(
                                    if (shownResults.online) "No Wikipedia articles match “${shownResults.query}”."
                                    else "No articles in your offline packs match “${shownResults.query}”.",
                                    modifier = Modifier.padding(16.dp),
                                )
                            }
                        }
                        itemsIndexed(hits, key = { _, it -> "${it.entry.online}:${it.entry.project}:${it.entry.pageId}" }) { index, result ->
                            val hit = result.entry
                            SearchResultRow(result, first = index == 0, last = index == hits.lastIndex) {
                                openPage(hit.project, hit.pageId, hit.title, hit.online)
                            }
                        }
                    }
                }
            }
            // Last, so that nothing restored beneath it shows through.
            upgradeCard?.let {
                LibraryUpgradeCard(
                    it,
                    onRetry = OfflineLibraryHolder::retry,
                    modifier = Modifier.fillMaxSize()
                        .background(pageColor)
                        .padding(bottom = bottomOverlay)
                        .verticalScroll(rememberScrollState())
                        .padding(24.dp),
                )
            }
        }
    }
}

/**
 * What the app's bottom bar needs from the reader: whether Back and Forward
 * can go anywhere, and how to go. The reader keeps it up to date.
 */
class ReaderControls {
    var canGoBack by mutableStateOf(false)
    var canGoForward by mutableStateOf(false)
    var goBack: () -> Unit = {}
    var goForward: () -> Unit = {}

    /** A text selection is active in the reader. */
    var selecting by mutableStateOf(false)
    var askAboutSelection: () -> Boolean = { false }
}
