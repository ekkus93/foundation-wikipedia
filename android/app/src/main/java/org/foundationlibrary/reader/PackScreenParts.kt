package org.foundationlibrary.reader

import androidx.compose.ui.semantics.stateDescription
import androidx.compose.runtime.derivedStateOf
import androidx.compose.material3.TextButton
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.LocalPinnableContainer
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/*
 * The pack manager's own layout pieces: a lazy list with a button docked
 * under it, one card drawn across lazy rows, the card for what needs the
 * user, and the All / Installed / Updates filter.
 */

/** Test tag of the pack manager's lazy list. */
internal const val PACK_LIST_TAG = "pack-list"

/** The space the Settings pages keep around their content. */
internal val PACK_SCREEN_PADDING = 20.dp

private val CARD_RADIUS = 20.dp

/** How far above the dock the list fades. */
private val FADE_HEIGHT = 12.dp

/** The dock's own backing above its button. */
private val DOCK_GAP = 12.dp

/** Test tag of the hairline at the list's top, shown once it is scrolled. */
internal const val PACK_EDGE_TAG = "pack-edge"

/** Test tag of the docked button's opaque backing. */
internal const val PACK_DOCK_TAG = "pack-dock"

/** Below this height (a phone on its side) the bottom button scrolls with the list. */
private val MIN_DOCK_SCREEN_HEIGHT = 480.dp

/** What the pack manager's list shows. */
internal enum class PackFilter(val label: String) { ALL("All"), INSTALLED("Installed"), UPDATES("Updates") }

/** Something in the pack manager that waits for the user or is under way, most pressing first. */
internal enum class PackAttention { VERIFYING, IMPORTING, DOWNLOADING, REBUILDING, UNFINISHED_IMPORT, SEARCH, UPDATES }

internal fun packAttention(
    verifying: Boolean,
    importing: Boolean,
    downloading: Boolean,
    rebuilding: Boolean,
    importOwed: Boolean,
    searchStale: Boolean,
    updates: Int,
): List<PackAttention> = listOfNotNull(
    PackAttention.VERIFYING.takeIf { verifying },
    PackAttention.IMPORTING.takeIf { importing },
    PackAttention.DOWNLOADING.takeIf { downloading },
    PackAttention.REBUILDING.takeIf { rebuilding },
    PackAttention.UNFINISHED_IMPORT.takeIf { importOwed && !importing },
    PackAttention.SEARCH.takeIf { searchStale && !rebuilding },
    // One download at a time: its own card says how far it is.
    PackAttention.UPDATES.takeIf { updates > 0 && !downloading },
)

/** The line under the screen's title. */
internal fun packSummary(count: Int, bytes: Long): String = when (count) {
    0 -> "No packs installed"
    1 -> "1 pack installed · ${formatStorage(bytes)}"
    else -> "$count packs installed · ${formatStorage(bytes)}"
}

/**
 * A lazy list with [dock] fixed under it on an opaque backing with a hairline
 * at its top, the list fading out above it, so no row is ever behind the
 * button or seen around it. On a short screen the dock is a row
 * of the list instead.
 */
@Composable
internal fun DockedList(
    modifier: Modifier = Modifier,
    state: LazyListState = rememberLazyListState(),
    dock: @Composable () -> Unit,
    footer: @Composable () -> Unit = {},
    /** Said over the bottom of the list, wherever it is scrolled to. */
    notice: @Composable () -> Unit = {},
    content: LazyListScope.() -> Unit,
) {
    val background = MaterialTheme.colorScheme.background
    BoxWithConstraints(modifier) {
        val docked = maxHeight >= MIN_DOCK_SCREEN_HEIGHT
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f)) {
                LazyColumn(
                    state = state,
                    modifier = Modifier.fillMaxSize().testTag(PACK_LIST_TAG),
                    contentPadding = PaddingValues(
                        start = PACK_SCREEN_PADDING,
                        top = PACK_SCREEN_PADDING,
                        end = PACK_SCREEN_PADDING,
                        bottom = FADE_HEIGHT,
                    ),
                ) {
                    content()
                    if (!docked) item(key = "dock") { Box(Modifier.padding(top = 16.dp)) { dock() } }
                    item(key = "footer") { Column(Modifier.padding(top = 16.dp)) { footer() } }
                }
                // Once rows pass under the page's title, an edge says so.
                val scrolled by remember(state) { derivedStateOf { state.canScrollBackward } }
                // The same edge as the settings pages' pinned header.
                HeaderEdge(
                    scrolled,
                    Modifier.align(Alignment.TopCenter)
                        .then(if (scrolled) Modifier.testTag(PACK_EDGE_TAG) else Modifier),
                )
                if (docked) {
                    Box(
                        Modifier
                            .align(Alignment.BottomCenter)
                            .fillMaxWidth()
                            .height(FADE_HEIGHT)
                            .background(Brush.verticalGradient(listOf(Color.Transparent, background))),
                    )
                }
                Box(
                    Modifier.align(Alignment.BottomCenter)
                        .padding(horizontal = PACK_SCREEN_PADDING, vertical = DOCK_GAP),
                ) { notice() }
            }
            if (docked) {
                Column(Modifier.fillMaxWidth().background(background).testTag(PACK_DOCK_TAG)) {
                    HairlineDivider()
                    Box(
                        Modifier.padding(
                            start = PACK_SCREEN_PADDING,
                            end = PACK_SCREEN_PADDING,
                            top = DOCK_GAP,
                            bottom = 16.dp,
                        ),
                    ) {
                        dock()
                    }
                }
            }
        }
    }
}

/**
 * One card drawn across the rows of a lazy list: the first row has the top
 * corners, the last the bottom ones, and a hairline parts each from the next.
 */
@Composable
internal fun CardRow(
    first: Boolean,
    last: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val fill = MaterialTheme.colorScheme.surfaceContainerLowest
    val line = MaterialTheme.colorScheme.outlineVariant
    val top = if (first) CARD_RADIUS else 0.dp
    val bottom = if (last) CARD_RADIUS else 0.dp
    Column(
        modifier
            .fillMaxWidth()
            .background(fill, RoundedCornerShape(top, top, bottom, bottom))
            .drawBehind {
                val width = 1.dp.toPx()
                val radius = CARD_RADIUS.toPx()
                // The rim of the whole card, cut to this row.
                val above = if (first) 0f else radius * 2
                val below = if (last) 0f else radius * 2
                clipRect {
                    drawRoundRect(
                        color = line,
                        topLeft = Offset(width / 2, width / 2 - above),
                        size = Size(size.width - width, size.height - width + above + below),
                        cornerRadius = CornerRadius(radius),
                        style = Stroke(width),
                    )
                }
                if (!first) drawLine(line, Offset(0f, width / 2), Offset(size.width, width / 2), width)
            }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

/**
 * What needs the user. The [hero] is the dark card with the crimson glow;
 * any further card is a plain one. Inside the hero the dark colours apply,
 * so buttons and progress bars read on it.
 */
@Composable
internal fun AttentionCard(
    hero: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val scheme = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(24.dp)
    val inner: @Composable () -> Unit = {
        Column(
            Modifier.fillMaxWidth().padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            content = content,
        )
    }
    if (!hero) {
        AppCard(modifier.fillMaxWidth()) { inner() }
        return
    }
    val container = scheme.primaryContainer
    val content0 = scheme.onPrimaryContainer
    val accent = scheme.tertiary
    MaterialTheme(colorScheme = InkAndPaperDark, typography = MaterialTheme.typography) {
        Surface(
            modifier = modifier.fillMaxWidth().testTag(PACK_HERO_TAG),
            shape = shape,
            color = container,
            contentColor = content0,
        ) {
            Box(
                Modifier
                    .drawBehind {
                        drawRect(
                            Brush.radialGradient(
                                colors = listOf(accent.copy(alpha = 0.55f), Color.Transparent),
                                center = Offset(size.width, 0f),
                                radius = size.width * 0.75f,
                            ),
                        )
                    }
                    .border(1.dp, content0.copy(alpha = 0.08f), shape),
            ) { inner() }
        }
    }
}

/** A card's other action: the hero card has its own quiet button. */
@Composable
internal fun SecondaryAction(
    hero: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    icon: ImageVector? = null,
    content: @Composable RowScope.() -> Unit,
) {
    if (hero) {
        HeroButton(onClick, modifier, enabled, icon, content)
    } else {
        PaperButton(onClick, modifier, enabled, icon, content)
    }
}

/** A card's key action: filled crimson on the hero card, the near-black button on a plain one. */
@Composable
internal fun AttentionAction(
    hero: Boolean,
    onClick: () -> Unit,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    val modifier = Modifier.fillMaxWidth()
    if (hero) {
        AccentButton(onClick, modifier, enabled, content = content)
    } else {
        InkButton(onClick, modifier, enabled, content = content)
    }
}

internal const val PACK_HERO_TAG = "pack-hero"

/**
 * A text button that opens and closes what is under it: the chevron points
 * down while closed and up while open, and TalkBack says which it is.
 */
@Composable
internal fun DisclosureButton(
    open: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    content: @Composable RowScope.() -> Unit,
) {
    TextButton(
        onClick = onClick,
        modifier = modifier.heightIn(min = 48.dp)
            .semantics { stateDescription = if (open) "Expanded" else "Collapsed" },
        enabled = enabled,
        colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
        contentPadding = PaddingValues(start = 0.dp, end = 2.dp),
    ) {
        content()
        Icon(
            if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
            contentDescription = null,
            modifier = Modifier.padding(start = 4.dp).size(18.dp),
        )
    }
}

/** A card's headline. */
@Composable
internal fun AttentionTitle(text: String, modifier: Modifier = Modifier) {
    Text(
        text,
        style = MaterialTheme.typography.titleLarge,
        modifier = modifier.semantics { heading() },
    )
}

/** The screen's title, with the line under it. */
@Composable
internal fun ScreenTitle(title: String, summary: String?, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            title,
            style = MaterialTheme.typography.headlineMedium.copy(
                fontFamily = Inter,
                fontWeight = FontWeight.SemiBold,
                fontSize = 30.sp,
                lineHeight = 36.sp,
                letterSpacing = (-0.03).em,
            ),
            modifier = Modifier.semantics { heading() },
        )
        summary?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** A quiet status with an accent check. */
@Composable
internal fun CheckStatus(text: String, modifier: Modifier = Modifier) {
    val color = MaterialTheme.colorScheme.onTertiaryContainer
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Filled.Check, contentDescription = null, tint = color, modifier = Modifier.size(18.dp))
        Text(
            text,
            style = MaterialTheme.typography.labelMedium,
            color = color,
            modifier = Modifier.padding(start = 6.dp),
        )
    }
}

/** The small dot that marks the card with something to do. */
@Composable
internal fun NoticeDot(modifier: Modifier = Modifier) {
    Box(modifier.size(8.dp).background(MaterialTheme.colorScheme.onTertiaryContainer, CircleShape))
}

/** A segmented filter with a thumb that slides to the chosen part. */
@Composable
internal fun PackFilterBar(selected: PackFilter, onSelect: (PackFilter) -> Unit, modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    BoxWithConstraints(
        modifier
            .fillMaxWidth()
            .background(scheme.surfaceContainerHigh, RoundedCornerShape(14.dp))
            .padding(4.dp),
    ) {
        val segment: Dp = maxWidth / PackFilter.entries.size
        // The system's "remove animations" setting shortens this to nothing.
        val x by animateDpAsState(segment * selected.ordinal, tween(200), label = "filter thumb")
        var rowHeight by remember { mutableIntStateOf(0) }
        val height = with(LocalDensity.current) { rowHeight.toDp() }
        Box(
            Modifier
                .offset(x = x)
                .width(segment)
                .height(height)
                .background(scheme.surfaceContainerLowest, RoundedCornerShape(10.dp))
                .border(1.dp, scheme.outlineVariant, RoundedCornerShape(10.dp)),
        )
        Row(Modifier.fillMaxWidth().onSizeChanged { rowHeight = it.height }.selectableGroup()) {
            for (filter in PackFilter.entries) {
                Box(
                    Modifier
                        .weight(1f)
                        .heightIn(min = 48.dp)
                        .selectable(
                            selected = filter == selected,
                            role = Role.Tab,
                            onClick = { onSelect(filter) },
                        )
                        .padding(vertical = 8.dp, horizontal = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        filter.label,
                        style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                        color = if (filter == selected) scheme.onSurface else scheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }
        }
    }
}

/** Keeps the lazy item this is in composed while it is scrolled out of sight. */
@Composable
internal fun KeepComposed() {
    val container = LocalPinnableContainer.current
    DisposableEffect(container) {
        val pinned = container?.pin()
        onDispose { pinned?.release() }
    }
}
