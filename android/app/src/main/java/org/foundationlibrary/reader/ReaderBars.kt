package org.foundationlibrary.reader

import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.HorizontalDivider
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
 * The reader's bottom bar (2026-12-09 redesign): Back, Forward, Bookmark and
 * the menu, where a thumb reaches them. Replaces the floating "Actions"
 * button. The bar's colour reaches under the phone's navigation bar.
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

    fun bottomBarMinHeightDp(compact: Boolean): Int = if (compact) MIN_TARGET_DP else 56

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
) {
    val menuFocus = remember { FocusRequester() }
    LaunchedEffect(takeFocus) {
        if (takeFocus) {
            menuFocus.requestFocus()
            onFocusTaken()
        }
    }
    val compact = ReaderChrome.isCompact(LocalConfiguration.current.screenHeightDp)
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Column {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            Row(
                modifier = Modifier.fillMaxWidth()
                    .windowInsetsPadding(WindowInsets.navigationBars)
                    .heightIn(min = ReaderChrome.bottomBarMinHeightDp(compact).dp)
                    .padding(horizontal = 8.dp),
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
                        tint = if (bookmarked) MaterialTheme.colorScheme.secondary else LocalIconTint(),
                    )
                }
                IconButton(onClick = onActions, modifier = Modifier.focusRequester(menuFocus)) {
                    Icon(
                        Icons.Filled.MoreVert,
                        contentDescription = if (actionsOpen) "Close reader actions" else "Open reader actions",
                    )
                }
            }
        }
    }
}

/**
 * The reader's own "Ask about this", shown while text is selected, so asking
 * does not depend on the phone's selection menu.
 */
@Composable
fun AskAboutThisButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    Surface(
        onClick = onClick,
        modifier = modifier.heightIn(min = ReaderChrome.MIN_TARGET_DP.dp)
            .semantics { contentDescription = "Ask about this" },
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.primary,
        contentColor = MaterialTheme.colorScheme.onPrimary,
        shadowElevation = 6.dp,
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(ChatBubble, contentDescription = null)
            Text("Ask about this", style = MaterialTheme.typography.labelLarge)
        }
    }
}

/** The menu opened from the bar's ⋮: Chat, Offline and Settings. */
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
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shadowElevation = 6.dp,
        tonalElevation = 2.dp,
    ) {
        Column(modifier = Modifier.width(IntrinsicSize.Max).padding(vertical = 8.dp)) {
            MenuRow(ChatBubble, "Chat", onChat, Modifier.focusRequester(chatFocus))
            MenuRow(SaveOffline, "Offline", onOffline)
            MenuRow(Icons.Filled.Settings, "Settings", onSettings)
        }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier = modifier.fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(start = 16.dp, end = 28.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(label, style = MaterialTheme.typography.bodyLarge)
    }
}

@Composable
private fun LocalIconTint(): Color = androidx.compose.material3.LocalContentColor.current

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
private val SaveOffline = materialIcon(
    "DownloadForOffline",
    "M19,9h-4V3H9v6H5l7,7 7,-7zM5,18v2h14v-2H5z",
)
