package org.foundationlibrary.reader

import android.os.Build
import android.os.Bundle
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.TextButton
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.launch

/** Native Compose application shell; Wikimedia loading will be bound through Rust. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { FoundationApp() }
    }
}


@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FoundationApp() {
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
    val scheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        if (isDark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
    } else {
        if (isDark) darkColorScheme() else lightColorScheme()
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
        } catch (_: Exception) {
            // Visits then stay unrecorded; Settings shows the storage error.
        } catch (_: LinkageError) {
        }
    }
    val shellSaver = remember {
        listSaver<ReaderShellState, Any>(
            save = {
                // Offline mode is durable; only restore presentation navigation.
                listOf(it.settingsOpen, it.settingsCategory?.name ?: "")
            },
            restore = {
                ReaderShellState.restore(
                    initialOffline,
                    it[0] as Boolean,
                    it.getOrNull(1) as? String,
                )
            },
        )
    }
    var shell by rememberSaveable(stateSaver = shellSaver) {
        mutableStateOf(ReaderShellState(offline = initialOffline))
    }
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
    val focusManager = LocalFocusManager.current
    // MOB-003: the article shown in the reader, its chat and a citation to show.
    var chatTarget by remember { mutableStateOf<ArticleChatTarget?>(null) }
    var conversation by remember { mutableStateOf<ChatConversation?>(null) }
    var citation by remember { mutableStateOf<CitationRequest?>(null) }
    // Text chosen with "Ask about this" in the reader's selection menu.
    var selection by remember { mutableStateOf<String?>(null) }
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
                selection = ReaderSelection.take()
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

    MaterialTheme(colorScheme = scheme) {
        Scaffold(
            topBar = {
                TopAppBar(
                    title = {
                        // QA-001: one line, so large text is not cut in half;
                        // the page repeats its full name as a heading.
                        Text(
                            if (shell.settingsOpen) shell.settingsCategory?.title ?: "Settings"
                            else stringResource(R.string.app_name),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    navigationIcon = {
                        if (shell.settingsOpen) {
                            TextButton(onClick = { shell = shell.back() }) {
                                Text(if (shell.settingsCategory != null) "← Settings" else "← Reader")
                            }
                        }
                    },
                )
            },
            snackbarHost = { SnackbarHost(hostState = snackbarHostState) },
            floatingActionButton = {
                if (!shell.settingsOpen && !shell.chatOpen) {
                    // Hidden while chat is open: it would cover the sheet.
                    // QA-001: kept clear of a navigation bar at the side of
                    // the screen (landscape), which Scaffold does not do.
                    Column(
                        horizontalAlignment = Alignment.End,
                        modifier = Modifier.windowInsetsPadding(
                            WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal),
                        ),
                    ) {
                        // Visually nearest the main FAB: Chat, Bookmark, Offline, Settings.
                        if (shell.actionsOpen) {
                            for (label in listOf("Settings", "Offline", "Bookmark", "Chat")) {
                                OutlinedButton(
                                    onClick = {
                                        when (label) {
                                            "Settings" -> shell = shell.showSettings()
                                            "Offline" -> {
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
                                            "Chat" -> shell = shell.showChat()
                                            else -> {
                                                shell = shell.copy(actionsOpen = false)
                                                val article = shownPage
                                                scope.launch {
                                                    val note = if (article == null) {
                                                        "Open an article to bookmark it."
                                                    } else {
                                                        try {
                                                            bookmarked = ReaderStateHolder.get(context).toggleBookmark(
                                                                article.project, article.pageId, article.revisionId,
                                                                article.liveTitle,
                                                            )
                                                            if (bookmarked) "Bookmarked “${article.title}”."
                                                            else "Removed the bookmark for “${article.title}”."
                                                        } catch (error: Exception) {
                                                            readerStateErrorMessage(error)
                                                        } catch (error: LinkageError) {
                                                            readerStateErrorMessage(error)
                                                        }
                                                    }
                                                    snackbarHostState.showSnackbar(note)
                                                }
                                            }
                                        }
                                    },
                                    modifier = if (label == "Chat") {
                                        Modifier.focusRequester(chatActionFocus)
                                    } else {
                                        Modifier
                                    },
                                    // QA-001: an opaque surface, so the labels
                                    // stay legible over the article text.
                                    colors = ButtonDefaults.outlinedButtonColors(
                                        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                                    ),
                                    elevation = ButtonDefaults.buttonElevation(defaultElevation = 3.dp),
                                ) {
                                    Text(
                                        when {
                                            label == "Bookmark" && bookmarked -> "Remove bookmark"
                                            else -> label
                                        },
                                    )
                                }
                            }
                        }
                        FloatingActionButton(
                            onClick = { shell = shell.toggleActions() },
                            modifier = Modifier.semantics {
                                contentDescription = if (shell.actionsOpen) {
                                    "Close reader actions"
                                } else {
                                    "Open reader actions"
                                }
                            },
                        ) {
                            Text(if (shell.actionsOpen) "Close" else "Actions")
                        }
                    }
                }
            },
        ) { padding ->
            // Consumed so the chat sheet's keyboard padding does not add the
            // navigation bar a second time.
            Box(modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                // Keep the reader mounted while Settings is open: no reload or
                // loss of the current scroll position.
                ArticleReader(
                    dark = isDark,
                    hidden = shell.settingsOpen,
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
                            } catch (_: Exception) {
                                bookmarked = false
                            } catch (_: LinkageError) {
                                bookmarked = false
                            }
                        }
                    },
                    openEntry = openEntry,
                    onOpenConsumed = { openEntry = null },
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
                                message,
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
                            shell = shell.showSettings()
                                .openSettingsCategory(ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA)
                        },
                        onDismiss = { offlineSheet = false },
                    )
                }
                askToStream?.let { media ->
                    AlertDialog(
                        onDismissRequest = { askToStream = null },
                        title = { Text("Play from Wikimedia?") },
                        text = { Text(AV_STREAM_DISCLOSURE) },
                        confirmButton = {
                            TextButton(onClick = {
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
                            TextButton(onClick = { askToStream = null }) { Text("Cancel") }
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
                            target = chatTarget,
                            conversation = ChatConversation.forTarget(conversation, chatTarget),
                            onConversation = { conversation = it },
                            saveHistory = historyEnabled,
                            selection = selection,
                            onClearSelection = { selection = null },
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
                            onClose = { shell = shell.closeChat() },
                            compact = compact,
                            active = !shell.settingsOpen,
                        )
                    }
                }
                if (shell.actionsOpen && !shell.settingsOpen) {
                    // Intercept outside taps without reloading or obscuring the reader.
                    // The Scaffold FAB and its action buttons remain above this overlay.
                    Box(
                        modifier = Modifier.fillMaxSize().clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = { shell = shell.dismissActions() },
                        ).semantics { contentDescription = "Dismiss reader actions" },
                    )
                }
                if (shell.settingsOpen) {
                    Column(
                        modifier = Modifier.fillMaxSize()
                            .background(MaterialTheme.colorScheme.background)
                            .verticalScroll(rememberScrollState()).padding(20.dp),
                    ) {
                        val category = shell.settingsCategory
                        if (category == null) {
                            Text("Settings", style = MaterialTheme.typography.titleLarge)
                            for (item in ReaderSettingsCategory.entries) {
                                OutlinedButton(
                                    onClick = { shell = shell.openSettingsCategory(item) },
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Text(item.title)
                                }
                            }
                        } else if (category == ReaderSettingsCategory.APPEARANCE_READING) {
                            Text("Appearance & Reading", style = MaterialTheme.typography.titleLarge)
                            Text("Color theme")
                            for (mode in ReaderThemeMode.entries) {
                                Row(
                                    modifier = Modifier.choiceRow(selected = themeMode == mode) {
                                        setThemeChoice(mode)
                                    },
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    RadioButton(selected = themeMode == mode, onClick = null)
                                    Text(mode.title)
                                }
                            }
                            if (themePersistenceFailed) {
                                Text(
                                    "Could not save the appearance choice. The previous theme remains " +
                                        "active; try again when storage is available.",
                                )
                            }
                            Text(
                                "System follows the Android appearance setting. Light and Dark " +
                                    "override it for this app. Other reading controls are not available yet.",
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
                        } else if (category == ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA) {
                            Text("Reading & offline", style = MaterialTheme.typography.titleLarge)
                            Row(
                                modifier = Modifier.switchRow(
                                    checked = shell.offline,
                                    onCheckedChange = setOfflineChoice,
                                ),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text("Work offline", modifier = Modifier.weight(1f))
                                Switch(checked = shell.offline, onCheckedChange = null)
                            }
                            if (offlinePersistenceFailed) {
                                Text(
                                    "The offline preference could not be saved. This session stays " +
                                        "offline; a previous choice may return after restart."
                                )
                            }
                            Text(
                                if (shell.offline) {
                                    "Work offline is on: the reader shows only articles from the " +
                                        "active offline pack and makes no network requests."
                                } else {
                                    "Work offline is off: you can also read live Wikipedia " +
                                        "articles, which are not saved."
                                },
                            )
                            OfflinePacksSection()
                            Text(
                                "The offline choice persists across app restarts. It does not download " +
                                    "articles, enable bookmarks, or certify missing images and attribution.",
                            )
                        } else if (category == ReaderSettingsCategory.AI_ASSISTANT) {
                            Text("AI Assistant", style = MaterialTheme.typography.titleLarge)
                            OnDeviceModelSection()
                            HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))
                            LocalAiSection()
                            HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))
                            HostedAiSection()
                        } else if (category == ReaderSettingsCategory.STORAGE) {
                            StorageSection()
                        } else if (category == ReaderSettingsCategory.PRIVACY_NETWORK) {
                            PrivacyNetworkSection()
                        } else if (category == ReaderSettingsCategory.ABOUT) {
                            AboutSection()
                        } else {
                            Text(category.title, style = MaterialTheme.typography.titleLarge)
                            Text(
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