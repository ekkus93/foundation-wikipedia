package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Snackbar
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.activity.compose.BackHandler
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.Key
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.launch

/** Native Compose application shell; Wikimedia loading will be bound through Rust. */
class MainActivity : ComponentActivity() {
    private val chatSession: ChatSession by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { FoundationApp(chatSession) }
    }

    override fun onResume() {
        super.onResume()
        FolderImportRun.appShown(this)
    }
}


@Composable
private fun FoundationApp(session: ChatSession) {
    val context = LocalContext.current
    val appearancePreferences = remember(context) {
        context.getSharedPreferences(ReaderAppearancePreference.FILE, Context.MODE_PRIVATE)
    }
    val initialTheme = remember(appearancePreferences) {
        // Legacy wrong-type preferences must not crash the reader.
        try {
            ReaderAppearancePreference.decode(
                appearancePreferences.getString(ReaderAppearancePreference.KEY, null)
            )
        } catch (_: ClassCastException) {
            ReaderThemeMode.SYSTEM
        }
    }
    // Read the durable value on activity recreation, rather than restoring an
    // older saveable UI value or writing it back asynchronously on startup.
    var themeMode by remember(appearancePreferences) { mutableStateOf(initialTheme) }
    var themePersistenceFailed by remember { mutableStateOf(false) }
    val setThemeChoice: (ReaderThemeMode) -> Unit = { requested ->
        val update = ReaderAppearancePreference.update(themeMode, requested) { value ->
            appearancePreferences.edit()
                .putString(ReaderAppearancePreference.KEY, value)
                .commit()
        }
        themeMode = update.mode
        themePersistenceFailed = !update.saved
    }
    val isDark = when (themeMode) {
        ReaderThemeMode.SYSTEM -> isSystemInDarkTheme()
        ReaderThemeMode.LIGHT -> false
        ReaderThemeMode.DARK -> true
    }
    // The app's own palette (ReaderTheme.kt), not the wallpaper's colours.
    val scheme = if (isDark) InkAndPaperDark else InkAndPaperLight
    // The bars are see-through and the app draws behind them, so the
    // status and navigation bars take the app's colours; only their icons
    // follow the theme. No grey scrim behind three-button navigation.
    val activity = context as? ComponentActivity
    // The window itself matches the theme, so nothing white shows behind a page that has not drawn yet.
    // Read when a selection's handles are made (see themes.xml).
    SideEffect {
        activity?.theme?.applyStyle(
            if (isDark) R.style.SelectionColorsDark else R.style.SelectionColorsLight,
            true,
        )
    }
    SideEffect { activity?.window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(ReaderBackground.argb(isDark))) }
    LaunchedEffect(activity, isDark) {
        val bars = if (isDark) {
            SystemBarStyle.dark(android.graphics.Color.TRANSPARENT)
        } else {
            SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT)
        }
        activity?.enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            activity?.window?.isNavigationBarContrastEnforced = false
        }
    }
    val offlinePreferences = remember(context) {
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    }
    val initialOffline = remember(offlinePreferences) {
        // A malformed or newer stored preference must not silently enable network access.
        try {
            ReaderOfflinePreference.decode(
                offlinePreferences.getString(ReaderOfflinePreference.KEY, null)
            )
        } catch (_: ClassCastException) {
            true
        }
    }
    // The history choice; Rust's copy is kept in step (MOB-004).
    val historyPreferences = remember(context) {
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    }
    val initialHistoryEnabled = remember(historyPreferences) {
        try {
            ReaderHistoryPreference.decode(
                historyPreferences.getString(ReaderHistoryPreference.KEY, null)
            )
        } catch (_: ClassCastException) {
            false
        }
    }
    // Consent changes are synchronous: a deferred apply() could be lost on process death.
    // Do not restore a stale saveable consent value over the durable preference.
    var historyEnabled by remember { mutableStateOf(initialHistoryEnabled) }
    var historyPersistenceFailed by remember { mutableStateOf(false) }
    // MOB-004: whether the shown article is bookmarked, the last recorded
    // visit (a theme reload is not a new visit) and a saved page to open.
    var bookmarked by remember { mutableStateOf(false) }
    var lastVisit by remember { mutableStateOf<ShownPage?>(null) }
    // The page shown, from a pack or live, for bookmarks and history.
    var shownPage by remember { mutableStateOf<ShownPage?>(null) }
    // UX-004: the Offline action's sheet for the shown page.
    var offlineSheet by remember { mutableStateOf(false) }
    var openEntry by remember { mutableStateOf<ReaderEntry?>(null) }
    // MOBPACK-003: the audio or video being streamed, and the one waiting
    // for the one-time notice about contacting Wikimedia.
    var playing by remember { mutableStateOf<AvFile?>(null) }
    var askToStream by remember { mutableStateOf<AvFile?>(null) }
    // Rust records visits only when its copy of the choice agrees.
    LaunchedEffect(historyEnabled) {
        try {
            val state = ReaderStateHolder.get(context)
            if (state.savedContent().historyEnabled != historyEnabled) state.setHistoryEnabled(historyEnabled)
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
            // Visits then stay unrecorded; Settings shows the storage error.
        } catch (_: LinkageError) {
        }
    }
    val shellSaver = remember {
        listSaver<ReaderShellState, Any>(
            save = {
                // Offline mode is durable; only restore presentation navigation.
                listOf(it.settingsOpen, it.settingsCategory?.name ?: "", it.settingsFromReader)
            },
            restore = {
                ReaderShellState.restore(
                    initialOffline,
                    it[0] as Boolean,
                    it.getOrNull(1) as? String,
                    chatOpen = session.open,
                    chatHeight = session.height,
                    settingsFromReader = it.getOrNull(2) as? Boolean ?: false,
                )
            },
        )
    }
    var shell by rememberSaveable(stateSaver = shellSaver) {
        mutableStateOf(ReaderShellState(offline = initialOffline))
    }
    SideEffect {
        session.open = shell.chatOpen
        session.height = shell.chatHeight
    }
    // The pack the pack manager is to show, with its volumes open.
    var focusPack by rememberSaveable { mutableStateOf<String?>(null) }
    // Offline changes must be durable before the shell can display "Go online".
    // A failed write retains offline mode for this session, never online.
    var offlinePersistenceFailed by remember { mutableStateOf(false) }
    val snackbarHostState = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val setOfflineChoice: (Boolean) -> Unit = { requested ->
        val update = ReaderOfflinePreference.update(requested) { value ->
            offlinePreferences.edit()
                .putString(ReaderOfflinePreference.KEY, value)
                .commit()
        }
        shell = shell.withOffline(update.offline)
        // Also when it could not be saved: the session stays offline.
        WorkOfflineSwitch.apply(update.offline)
        offlinePersistenceFailed = !update.saved
        if (!update.saved) {
            scope.launch {
                snackbarHostState.showSnackbar(
                    "Could not save offline choice. Staying offline for this session."
                )
            }
        }
    }
    val chatActionFocus = remember { FocusRequester() }
    // Set while the menu, the chat or Settings covers the reader; the menu
    // button then takes keyboard focus back (no effect while touching).
    var returnFocus by remember { mutableStateOf(false) }
    // The chat was opened with Ask, so focus goes back to Ask, not to ⋮.
    var focusAsk by rememberSaveable { mutableStateOf(false) }
    val readerControls = remember { ReaderControls() }

    fun toggleBookmark() {
        shell = shell.copy(actionsOpen = false)
        // The bar's button is disabled while no page is shown.
        val article = shownPage ?: return
        scope.launch {
            val note = try {
                bookmarked = ReaderStateHolder.get(context).toggleBookmark(
                    article.project, article.pageId, article.revisionId,
                    article.liveTitle,
                )
                if (bookmarked) "Bookmarked “${article.title}”."
                else "Removed the bookmark for “${article.title}”."
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                Log.w("FoundationLibrary", "Bookmark not changed: ${error.javaClass.simpleName}")
                readerStateErrorMessage(error)
            } catch (error: LinkageError) {
                readerStateErrorMessage(error)
            }
            snackbarHostState.showSnackbar(note)
        }
    }

    fun openOfflineSheet() {
        // UX-004: status, save and remove for the shown article.
        shell = shell.dismissActions()
        if (shownPage == null) {
            scope.launch {
                snackbarHostState.showSnackbar(
                    "Open an article to save it offline. Work offline is in Settings."
                )
            }
        } else {
            offlineSheet = true
        }
    }
    val focusManager = LocalFocusManager.current
    // MOB-003: the article shown in the reader, its chat and a citation to show.
    var chatTarget by remember { mutableStateOf<ArticleChatTarget?>(null) }
    var citation by remember { mutableStateOf<CitationRequest?>(null) }
    // Text chosen with "Ask about this" in the reader's selection menu.
    // REM-021.6: a search merge a batch left goes on, with its notice.
    LaunchedEffect(Unit) { FolderImportRun.resumeSearch(context) }
    // UPD-002: the automatic pack update check, if the user turned it on.
    LaunchedEffect(Unit) {
        val found = runAutomaticUpdateCheck(context)
        if (found != null && found > 0) {
            android.widget.Toast.makeText(
                context,
                packUpdatesFoundMessage(found) + " See Settings › Wikipedia & Offline Data.",
                android.widget.Toast.LENGTH_LONG,
            ).show()
        }
    }
    LaunchedEffect(Unit) {
        ReaderSelection.selections.collect { offered ->
            if (offered != null) {
                session.selection = ReaderSelection.take()
                focusAsk = true
                shell = shell.showChat()
            }
        }
    }

    BackHandler(enabled = shell.actionsOpen || shell.settingsOpen || shell.chatOpen) {
        shell = shell.back()
    }
    LaunchedEffect(shell.actionsOpen) {
        if (shell.actionsOpen) chatActionFocus.requestFocus()
    }

    val covered = shell.actionsOpen || shell.chatOpen || shell.settingsOpen
    SideEffect { if (covered) returnFocus = true }

    // Each Settings page scrolls on its own; the bar shows when it has.
    // Not `key(shell.settingsCategory) { … }`: that put everything composed
    // below it, the reader included, under the category's key, so opening a
    // page rebuilt the reader and a recreation there lost the open article.
    val settingsScroll = rememberSaveable(shell.settingsCategory, saver = ScrollState.Saver) {
        ScrollState(0)
    }

    MaterialTheme(colorScheme = scheme, typography = ReaderTypography) {
        Scaffold(
            modifier = Modifier.focusRing(),
            // Sideways, the camera cutout is at one side.
            contentWindowInsets = WindowInsets.systemBars.union(WindowInsets.displayCutout),
            // The reader is one surface in the article page's colour, behind
            // the system bars, the search field and the floating toolbar.
            containerColor = if (shell.settingsOpen) {
                MaterialTheme.colorScheme.background
            } else {
                Color(ReaderBackground.argb(isDark))
            },
            contentColor = MaterialTheme.colorScheme.onBackground,
            // Reading needs no title bar: the search bar is at the top.
            topBar = {
                if (shell.settingsOpen) {
                    SettingsTopBar(
                        title = shell.settingsCategory?.title ?: "Settings",
                        backLabel = if (shell.settingsCategory != null && !shell.settingsFromReader) {
                            "← Settings"
                        } else {
                            "← Reader"
                        },
                        // The pack page scrolls its own list.
                        scrolled = shell.settingsCategory != ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA &&
                            settingsScroll.canScrollBackward,
                        onBack = { shell = shell.back() },
                    )
                }
            },
            snackbarHost = {
                SnackbarHost(hostState = snackbarHostState) { data ->
                    Snackbar(data, shape = RoundedCornerShape(14.dp))
                }
            },
            bottomBar = {
                // Hidden in Settings and while chat is open (it would sit
                // under the sheet).
                if (!shell.settingsOpen && !shell.chatOpen) {
                    ReaderBottomBar(
                        controls = readerControls,
                        bookmarked = bookmarked,
                        pageShown = shownPage != null,
                        actionsOpen = shell.actionsOpen,
                        takeFocus = returnFocus && !covered,
                        focusAsk = focusAsk,
                        onFocusTaken = { returnFocus = false },
                        onBookmark = { toggleBookmark() },
                        offlineArticleShown = chatTarget != null,
                        onChat = {
                            focusAsk = true
                            snackbarHostState.currentSnackbarData?.dismiss()
                            shell = shell.showChat()
                        },
                        onActions = {
                            focusAsk = false
                            // A message would cover the menu above the bar.
                            snackbarHostState.currentSnackbarData?.dismiss()
                            shell = shell.toggleActions()
                        },
                    )
                }
            },
        ) { padding ->
            // Consumed so the chat sheet's keyboard padding does not add the
            // navigation bar a second time.
            // The toolbar floats over the article, which runs on beneath it
            // down to the phone's navigation bar.
            val direction = LocalLayoutDirection.current
            val navigationBar = WindowInsets.navigationBars.union(WindowInsets.displayCutout)
                .asPaddingValues().calculateBottomPadding()
            val underToolbar = (padding.calculateBottomPadding() - navigationBar).coerceAtLeast(0.dp)
            Box(
                modifier = Modifier.fillMaxSize()
                    .padding(
                        start = padding.calculateStartPadding(direction),
                        top = padding.calculateTopPadding(),
                        end = padding.calculateEndPadding(direction),
                        bottom = padding.calculateBottomPadding() - underToolbar,
                    )
                    .consumeWindowInsets(padding)
                    // REM-016.3: Escape closes the reader menu, as Back does.
                    .onPreviewKeyEvent { event ->
                        val escape = event.key == Key.Escape && event.type == KeyEventType.KeyDown
                        if (escape && shell.actionsOpen && !shell.settingsOpen) {
                            shell = shell.dismissActions()
                            true
                        } else {
                            false
                        }
                    },
            ) {
                // Keep the reader mounted while Settings is open: no reload or
                // loss of the current scroll position.
                ArticleReader(
                    dark = isDark,
                    hidden = shell.settingsOpen,
                    overlayOpen = shell.chatOpen || shell.actionsOpen || shell.settingsOpen,
                    workingOffline = shell.offline,
                    hideFromAccessibility = shell.readerCovered,
                    citation = citation,
                    onCitationConsumed = { citation = null },
                    onArticleShown = { shown -> chatTarget = shown },
                    onPageShown = { shown ->
                        shownPage = shown
                        scope.launch {
                            try {
                                val state = ReaderStateHolder.get(context)
                                bookmarked = shown != null && state.isBookmarked(shown.project, shown.pageId)
                                if (shown != null && shown != lastVisit && historyEnabled) {
                                    lastVisit = shown
                                    state.recordVisit(shown.project, shown.pageId, shown.revisionId, shown.liveTitle)
                                }
                            } catch (ignored: Exception) {
                                ignored.rethrowIfCancelled()
                                bookmarked = false
                            } catch (_: LinkageError) {
                                bookmarked = false
                            }
                        }
                    },
                    openEntry = openEntry,
                    onOpenConsumed = { openEntry = null },
                    onManagePacks = { pack ->
                        focusPack = pack
                        shell = shell.showPackManager()
                    },
                    controls = readerControls,
                    bottomOverlay = underToolbar,
                    onMessage = { requested, requestedUrl ->
                        // An outside link is offered only when it could work
                        // now; otherwise the reader says what is needed.
                        val gate = requestedUrl?.let { url ->
                            outsideLinkGate(
                                url,
                                workingOffline = shell.offline,
                                network = currentDownloadNetwork(context),
                                allowMobileData = OfficialPackPreference.mobileDataAllowed(
                                    offlinePreferences.getString(
                                        OfficialPackPreference.MOBILE_DATA_KEY, null,
                                    ),
                                ),
                            )
                        }
                        val message = when (gate) {
                            is OutsideLink.Offer -> gate.message
                            is OutsideLink.Refuse -> gate.message
                            null -> requested
                        }
                        val externalUrl = (gate as? OutsideLink.Offer)?.url
                        // Audio and video play here, after a one-time notice.
                        val media = externalUrl?.let(AvStream::fromCommonsPage)
                        if (media != null) {
                            val accepted = AvPreference.disclosureAccepted(
                                offlinePreferences.getString(AvPreference.DISCLOSURE_KEY, null),
                            )
                            if (accepted) playing = media else askToStream = media
                            return@ArticleReader
                        }
                        scope.launch {
                            val result = snackbarHostState.showSnackbar(
                                plainErrorMessage(context.resources, message),
                                actionLabel = externalUrl?.let { "Open in browser" },
                                withDismissAction = externalUrl != null,
                            )
                            if (externalUrl != null && result == SnackbarResult.ActionPerformed) {
                                try {
                                    context.startActivity(
                                        Intent(Intent.ACTION_VIEW, Uri.parse(externalUrl))
                                            .addCategory(Intent.CATEGORY_BROWSABLE),
                                    )
                                } catch (_: ActivityNotFoundException) {
                                    snackbarHostState.showSnackbar("No browser is available.")
                                }
                            }
                        }
                    },
                )
                val offlinePage = shownPage
                if (offlineSheet && offlinePage != null && !shell.settingsOpen) {
                    OfflineArticleSheet(
                        page = offlinePage,
                        workOffline = shell.offline,
                        onWorkOffline = setOfflineChoice,
                        onManagePacks = {
                            offlineSheet = false
                            focusPack = null
                            shell = shell.showPackManager()
                        },
                        onDismiss = { offlineSheet = false },
                    )
                }
                askToStream?.let { media ->
                    AppDialog(
                        onDismissRequest = { askToStream = null },
                        title = "Play from Wikimedia?",
                        text = AV_STREAM_DISCLOSURE,
                        confirmButton = {
                            InkButton(onClick = {
                                // Play only once the choice is stored.
                                val saved = offlinePreferences.edit()
                                    .putString(
                                        AvPreference.DISCLOSURE_KEY,
                                        AvPreference.encodeDisclosure(),
                                    )
                                    .commit()
                                askToStream = null
                                if (saved) playing = media
                            }) { Text("Play") }
                        },
                        dismissButton = {
                            PaperButton(onClick = { askToStream = null }) { Text("Cancel") }
                        },
                    )
                }
                playing?.let { media ->
                    AvPlayer(
                        title = media.title,
                        video = media.video,
                        streams = AvStream.candidates(media),
                        onOpenInBrowser = {
                            playing = null
                            try {
                                context.startActivity(
                                    Intent(
                                        Intent.ACTION_VIEW,
                                        Uri.parse("https://commons.wikimedia.org/wiki/File:")
                                            .buildUpon().appendEncodedPath(Uri.encode(media.name))
                                            .build(),
                                    ).addCategory(Intent.CATEGORY_BROWSABLE),
                                )
                            } catch (_: ActivityNotFoundException) {
                                scope.launch { snackbarHostState.showSnackbar("No browser is available.") }
                            }
                        },
                        onClose = { playing = null },
                    )
                }
                if (shell.chatOpen) {
                    // Opens at half height; peek keeps the article usable, full
                    // covers it. Under Settings it stays composed but hidden, so
                    // its question, height and any request in flight survive.
                    ChatSheetFrame(
                        height = shell.chatHeight,
                        onHeight = { shell = shell.resizeChat(it) },
                        hidden = shell.settingsOpen,
                    ) { compact ->
                        ArticleChatSheet(
                            workOffline = shell.offline,
                            target = chatTarget,
                            conversation = ChatConversation.forTarget(session.conversation, chatTarget),
                            onConversation = { session.conversation = it },
                            saveHistory = historyEnabled,
                            selection = session.selection,
                            onClearSelection = { session.selection = null },
                            draft = session.draft,
                            onCitation = { request ->
                                // Lower the sheet so the highlighted paragraph is
                                // visible; the conversation stays open below it.
                                citation = request
                                shell = shell.resizeChat(ChatSheetHeight.PEEK)
                            },
                            onOpenAiSettings = {
                                // Close the keyboard: Back should leave Settings, not hide it.
                                focusManager.clearFocus()
                                shell = shell.showSettings()
                                    .openSettingsCategory(ReaderSettingsCategory.AI_ASSISTANT)
                            },
                            // Close drops an unsent question; Back keeps it
                            // for the next time the chat is opened.
                            onClose = {
                                session.draft = ChatDraft()
                                shell = shell.closeChat()
                            },
                            onNeedRoom = { shell = shell.resizeChat(ChatSheetHeight.FULL) },
                            compact = compact,
                            active = !shell.settingsOpen,
                        )
                    }
                }
                if (shell.actionsOpen && !shell.settingsOpen) {
                    // Intercept outside taps without reloading or obscuring the reader.
                    Box(
                        modifier = Modifier.fillMaxSize().clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = { shell = shell.dismissActions() },
                        ).semantics { contentDescription = "Dismiss reader actions" },
                    )
                    // The menu opened from the bottom bar's ⋮, above that overlay.
                    if (!shell.chatOpen) {
                        ReaderActionsMenu(
                            modifier = Modifier.align(Alignment.BottomEnd)
                                .padding(start = 12.dp, end = 12.dp, top = 12.dp, bottom = underToolbar + 12.dp),
                            chatFocus = chatActionFocus,
                            onChat = { shell = shell.showChat() },
                            onOffline = { openOfflineSheet() },
                            onSettings = { shell = shell.showSettings() },
                        )
                    }
                }
                if (shell.settingsOpen && shell.settingsCategory == ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA) {
                    // The pack manager scrolls itself: its list is lazy and its button is docked.
                    CompositionLocalProvider(LocalWorkOffline provides shell.offline) { OfflinePacksSection(
                        modifier = Modifier.fillMaxSize()
                            .background(MaterialTheme.colorScheme.background),
                        focusPack = focusPack,
                        onPackFocused = { focusPack = null },
                        header = {
                            GroupHeading("Reading & offline", Modifier.semantics { heading() })
                            AppCard(modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp)) {
                                Row(
                                    modifier = Modifier.switchRow(
                                        checked = shell.offline,
                                        onCheckedChange = setOfflineChoice,
                                    ).padding(horizontal = CARD_INSET, vertical = 12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    Text("Work offline", modifier = Modifier.weight(1f))
                                    Switch(checked = shell.offline, onCheckedChange = null, colors = appSwitchColors())
                                }
                            }
                            if (offlinePersistenceFailed) {
                                ErrorLine(
                                    "The offline preference could not be saved. This session stays " +
                                        "offline; a previous choice may return after restart."
                                )
                            }
                            Note(
                                if (shell.offline) {
                                    "Work offline is on: the reader shows only articles from your " +
                                        "offline packs and saved articles, and the app makes no " +
                                        "network requests, to AI servers included. The on-device " +
                                        "model still works."
                                } else {
                                    "Work offline is off: you can also read live Wikipedia " +
                                        "articles, which are not saved."
                                },
                            )
                        },
                        footer = {
                            Note(
                                stringResource(R.string.offline_choice_note),
                            )
                        },
                    ) }
                } else if (shell.settingsOpen) {
                    Column(
                        modifier = Modifier.fillMaxSize()
                            .background(MaterialTheme.colorScheme.background)
                            .verticalScroll(settingsScroll)
                            .padding(start = 20.dp, end = 20.dp, top = 8.dp, bottom = 20.dp),
                    ) {
                        val category = shell.settingsCategory
                        if (category == null) {
                            SettingsMenu(
                                ReaderSettingsCategory.inMenu.map { item ->
                                    SettingsMenuEntry(item.title, item.description, item.icon) {
                                        shell = shell.openSettingsCategory(item)
                                    }
                                },
                            )
                        } else if (category == ReaderSettingsCategory.APPEARANCE_READING) {
                            GroupHeading("Colour theme", modifier = Modifier.padding(bottom = 8.dp))
                            AppCard(modifier = Modifier.fillMaxWidth()) {
                                ReaderThemeMode.entries.forEachIndexed { index, mode ->
                                    if (index > 0) HairlineDivider()
                                    Row(
                                        modifier = Modifier.choiceRow(selected = themeMode == mode) {
                                            setThemeChoice(mode)
                                        }.padding(horizontal = CARD_INSET, vertical = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                                    ) {
                                        RadioButton(selected = themeMode == mode, onClick = null, colors = appRadioColors())
                                        Text(mode.title)
                                    }
                                }
                            }
                            if (themePersistenceFailed) {
                                ErrorLine(
                                    "Could not save the appearance choice. The previous theme remains " +
                                        "active; try again when storage is available.",
                                    modifier = Modifier.padding(top = 8.dp),
                                )
                            }
                            Note(
                                "System follows the Android appearance setting. Light and Dark " +
                                    "override it for this app. Other reading controls are not available yet.",
                                modifier = Modifier.padding(top = 8.dp),
                            )
                        } else if (category == ReaderSettingsCategory.HISTORY_SAVED_CONTENT) {
                            SavedContentSection(
                                historyEnabled = historyEnabled,
                                historyPersistenceFailed = historyPersistenceFailed,
                                onHistoryChoice = { requested ->
                                    val update = ReaderHistoryPreference.update(requested) { value ->
                                        historyPreferences.edit()
                                            .putString(ReaderHistoryPreference.KEY, value)
                                            .commit()
                                    }
                                    historyEnabled = update.enabled
                                    historyPersistenceFailed = !update.saved
                                },
                                onOpen = { entry ->
                                    openEntry = entry
                                    shell = shell.closeSettings()
                                },
                            )
                        } else if (category == ReaderSettingsCategory.AI_ASSISTANT) {
                            OnDeviceModelSection()
                            HairlineDivider(modifier = Modifier.padding(vertical = 8.dp))
                            LocalAiSection(workOffline = shell.offline)
                            HairlineDivider(modifier = Modifier.padding(vertical = 8.dp))
                            HostedAiSection(workOffline = shell.offline)
                        } else if (category == ReaderSettingsCategory.STORAGE) {
                            StorageSection()
                        } else if (category == ReaderSettingsCategory.PRIVACY_NETWORK) {
                            PrivacyNetworkSection(workOffline = shell.offline)
                        } else if (category == ReaderSettingsCategory.ABOUT) {
                            AboutSection()
                        } else {
                            Note(
                                "No controls are available for this category in the development build. " +
                                    "Reader, AI and pack capabilities must be verified before settings " +
                                    "for those features are enabled.",
                            )
                        }
                    }
                }
            }
        }
    }
}