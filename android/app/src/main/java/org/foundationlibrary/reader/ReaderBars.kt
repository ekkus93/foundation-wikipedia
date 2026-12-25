package org.foundationlibrary.reader

import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.dp

/*
 * The reader's bottom bar: Back, Forward, Bookmark and the menu, where a thumb
 * reaches them, and Ask. It floats inset from the screen's edges above the
 * phone's navigation bar; the space it takes is kept free of the article.
 */

/**
 * Sizes of the reader's chrome (search bar and bottom bar). On a short window
 * (a phone in landscape) both shrink so the article keeps most of the height;
 * touch targets never go under [MIN_TARGET_DP]. Portrait is unchanged.
 */
object ReaderChrome {
    /** Windows shorter than this are compact (a phone held sideways). */
    const val COMPACT_HEIGHT_DP = 480
    const val MIN_TARGET_DP = 48

    /** Under this much to type in, the search source moves under the field. */
    private const val MIN_TYPING_DP = 120

    /** Whether the source button (about 75 dp of text at 1.0) no longer fits beside the query. */
    fun sourceBelowSearch(windowWidthDp: Int, fontScale: Float): Boolean =
        windowWidthDp - 120 - 75 * fontScale < MIN_TYPING_DP

    fun isCompact(windowHeightDp: Int): Boolean = windowHeightDp < COMPACT_HEIGHT_DP

    fun bottomBarMinHeightDp(compact: Boolean): Int = if (compact) 52 else 64

    /** The gap above and below the floating bar. */
    fun bottomBarMarginDp(compact: Boolean): Int = if (compact) 4 else 10

    /** Narrower than this inside, Ask drops its icon to keep its word whole. */
    const val ASK_ICON_MIN_WIDTH_DP = 300

    // The search field keeps its own height (56 dp) even when compact: the
    // Material text field's built-in padding clipped the query at 48 dp
    // (A54 landscape, 2026-12-21).

    fun searchTopPaddingDp(compact: Boolean): Int = if (compact) 4 else 8

    fun searchBottomPaddingDp(compact: Boolean): Int = if (compact) 4 else 6
}

@Composable
fun ReaderBottomBar(
    controls: ReaderControls,
    bookmarked: Boolean,
    /** Whether an article is shown: with none there is nothing to bookmark. */
    pageShown: Boolean,
    actionsOpen: Boolean,
    onBookmark: () -> Unit,
    onActions: () -> Unit,
    /** Give the menu button keyboard focus: what it opened has closed. */
    takeFocus: Boolean = false,
    onFocusTaken: () -> Unit = {},
    /** What closed was opened with Ask: focus that button instead. */
    focusAsk: Boolean = false,
    /** An article from the offline packs is shown: the only kind chat reads. */
    offlineArticleShown: Boolean = false,
    /** Open the chat, as the menu's Chat does. */
    onChat: () -> Unit = {},
) {
    val menuFocus = remember { FocusRequester() }
    val askFocus = remember { FocusRequester() }
    LaunchedEffect(takeFocus) {
        if (takeFocus) {
            (if (focusAsk) askFocus else menuFocus).requestFocus()
            onFocusTaken()
        }
    }
    val compact = ReaderChrome.isCompact(LocalConfiguration.current.screenHeightDp)
    val margin = ReaderChrome.bottomBarMarginDp(compact).dp
    val colors = MaterialTheme.colorScheme
    val askAboutSelection = SelectionMenu.showAskButton(
        selecting = controls.selecting,
        offlineArticleShown = offlineArticleShown,
        coveredByChatOrSettings = actionsOpen,
    )
    // No background of its own: the bar floats over the page.
    Box(
        modifier = Modifier.fillMaxWidth()
            .windowInsetsPadding(
                WindowInsets.navigationBars.union(WindowInsets.displayCutout)
                    .only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom),
            )
            .padding(horizontal = 12.dp, vertical = margin),
    ) {
        val shape = RoundedCornerShape(22.dp)
        Surface(
            // Opaque: Android draws an elevated surface's shadow underneath
            // it, which shows through any translucency as a pale rectangle.
            color = colors.surfaceContainerLowest,
            contentColor = colors.onSurface,
            shape = shape,
            border = BorderStroke(1.dp, colors.outlineVariant),
            shadowElevation = 8.dp,
            modifier = Modifier.fillMaxWidth(),
        ) {
            BoxWithConstraints {
                val askIcon = maxWidth >= ReaderChrome.ASK_ICON_MIN_WIDTH_DP.dp
                Row(
                    modifier = Modifier.fillMaxWidth()
                        .heightIn(min = ReaderChrome.bottomBarMinHeightDp(compact).dp)
                        .padding(start = 6.dp, end = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        modifier = Modifier.weight(1f),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(enabled = controls.canGoBack, onClick = { controls.goBack() }) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                        }
                        IconButton(enabled = controls.canGoForward, onClick = { controls.goForward() }) {
                            Icon(Icons.AutoMirrored.Filled.ArrowForward, contentDescription = "Forward")
                        }
                        IconButton(enabled = pageShown, onClick = onBookmark) {
                            Icon(
                                if (bookmarked) BookmarkFilled else BookmarkOutline,
                                contentDescription = if (bookmarked) "Remove bookmark" else "Bookmark",
                            )
                        }
                        IconButton(onClick = onActions, modifier = Modifier.focusRequester(menuFocus)) {
                            Icon(
                                Icons.Filled.MoreVert,
                                contentDescription = if (actionsOpen) "Close reader actions" else "Open reader actions",
                            )
                        }
                    }
                    // The one accent: ask about the selection, else open the chat.
                    val spoken = when {
                        askAboutSelection -> ASK_SELECTION
                        offlineArticleShown -> ASK_ARTICLE
                        else -> ASK_CHAT
                    }
                    AccentButton(
                        onClick = { if (askAboutSelection) controls.askAboutSelection() else onChat() },
                        // In the compact bar a full-height button filled it
                        // over its rim.
                        modifier = Modifier.padding(start = 4.dp)
                            .then(
                                if (compact) Modifier.padding(vertical = 3.dp).height(ReaderChrome.MIN_TARGET_DP.dp)
                                else Modifier,
                            )
                            .focusRequester(askFocus)
                            .semantics { contentDescription = spoken },
                        // With text selected the well shows a selection, so
                        // that the change can be seen as well as heard.
                        icon = when {
                            !askIcon -> null
                            askAboutSelection -> SelectionGlyph
                            else -> ChatBubble
                        },
                    ) { Text("Ask", maxLines = 1) }
                }
            }
        }
    }
}

/** What TalkBack and voice control hear for Ask; each begins with the word shown. */
internal const val ASK_SELECTION = "Ask about selection"
internal const val ASK_ARTICLE = "Ask about this article"
internal const val ASK_CHAT = "Ask, open chat"

/** The menu opened from the bar's ⋮: Chat, Offline copy and Settings. */
@Composable
fun ReaderActionsMenu(
    modifier: Modifier,
    chatFocus: FocusRequester,
    onChat: () -> Unit,
    onOffline: () -> Unit,
    onSettings: () -> Unit,
) {
    Surface(
        modifier = modifier.widthIn(min = 200.dp, max = 320.dp),
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        shadowElevation = 8.dp,
    ) {
        Column(modifier = Modifier.width(IntrinsicSize.Max)) {
            MenuRow(ChatBubble, "Chat", onChat, Modifier.focusRequester(chatFocus))
            HairlineDivider()
            MenuRow(SaveOffline, "Offline copy", onOffline)
            HairlineDivider()
            MenuRow(Icons.Filled.Settings, "Settings", onSettings)
        }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier = modifier.fillMaxWidth()
            .heightIn(min = 54.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(start = 14.dp, end = 28.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // The icon sits in a small well.
        Box(
            modifier = Modifier.size(30.dp)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest, RoundedCornerShape(9.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = null, modifier = Modifier.size(18.dp))
        }
        Text(label, style = MaterialTheme.typography.bodyLarge)
    }
}

/** A 24-dp icon from Material path data (the core icon set lacks these). */
private fun materialIcon(name: String, pathData: String): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        // Even-odd, so an outline's inner shape is a hole.
        addPath(addPathNodes(pathData), fill = SolidColor(Color.Black), pathFillType = PathFillType.EvenOdd)
    }.build()

private val BookmarkOutline = materialIcon(
    "BookmarkBorder",
    "M17,3H7c-1.1,0 -1.99,0.9 -1.99,2L5,21l7,-3 7,3V5c0,-1.1 -0.9,-2 -2,-2zM17,18l-5,-2.18L7,18V5h10v13z",
)
private val BookmarkFilled = materialIcon(
    "Bookmark",
    "M17,3H7c-1.1,0 -1.99,0.9 -1.99,2L5,21l7,-3 7,3V5c0,-1.1 -0.9,-2 -2,-2z",
)
private val ChatBubble = materialIcon(
    "ChatBubbleOutline",
    "M20,2H4c-1.1,0 -2,0.9 -2,2v18l4,-4h14c1.1,0 2,-0.9 2,-2V4c0,-1.1 -0.9,-2 -2,-2zM20,16H6l-2,2V4h16v12z",
)
private val SelectionGlyph = materialIcon(
    "SelectAll",
    "M3,5h2V3C3.9,3 3,3.9 3,5zM3,13h2v-2H3v2zM7,21h2v-2H7v2zM3,9h2V7H3v2zM13,3h-2v2h2V3zM19,3v2h2" +
        "C21,3.9 20.1,3 19,3zM5,21v-2H3C3,20.1 3.9,21 5,21zM3,17h2v-2H3v2zM9,3H7v2h2V3zM11,21h2v-2h-2v2z" +
        "M19,13h2v-2h-2v2zM19,21c1.1,0 2,-0.9 2,-2h-2v2zM19,9h2V7h-2v2zM19,17h2v-2h-2v2zM15,21h2v-2h-2v2z" +
        "M15,5h2V3h-2v2zM7,17h10V7H7v10zM9,9h6v6H9V9z",
)
private val SaveOffline = materialIcon(
    "DownloadForOffline",
    "M19,9h-4V3H9v6H5l7,7 7,-7zM5,18v2h14v-2H5z",
)
