package org.foundationlibrary.reader

import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.ui.semantics.selected
import androidx.compose.material.icons.filled.Check
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.Surface
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The reader's search bar: one card-like field, the search button at its start
 * and where to search (a chip with a status dot) at its end.
 */
@Composable
internal fun ReaderSearchBar(
    query: TextFieldState,
    online: Boolean,
    ready: Boolean,
    /** The offline library is still being opened. */
    opening: Boolean,
    busy: Boolean,
    workingOffline: Boolean,
    onSearch: () -> Unit,
    onChooseSource: (online: Boolean) -> Unit,
    /** REM-021.4: why the offline library is not open yet, if it is upgrading. */
    libraryNote: String? = null,
) {
    // Large text on a phone leaves no room to type beside the source, so
    // it moves under the field (REM-016.3).
    val below = ReaderChrome.sourceBelowSearch(
        LocalConfiguration.current.screenWidthDp,
        LocalDensity.current.fontScale,
    )
    // Compact in landscape (a short window): see ReaderChrome.
    val compact = ReaderChrome.isCompact(LocalConfiguration.current.screenHeightDp)
    Column(
        modifier = Modifier.fillMaxWidth().padding(
            start = 12.dp,
            end = 12.dp,
            top = ReaderChrome.searchTopPaddingDp(compact).dp,
            bottom = ReaderChrome.searchBottomPaddingDp(compact).dp,
        ),
        horizontalAlignment = Alignment.End,
    ) {
        val interaction = remember { MutableInteractionSource() }
        val focused by interaction.collectIsFocusedAsState()
        val shape = RoundedCornerShape(14.dp)
        val colors = MaterialTheme.colorScheme
        TextField(
            state = query,
            inputTransformation = fieldRules(200),
            // Until the library is open the field is disabled; say
            // why rather than look broken (MOBPACK-002, the A54).
            placeholder = {
                Text(
                    when {
                        online -> "Search Wikipedia"
                        libraryNote != null -> libraryNote
                        opening -> "Opening your offline library…"
                        else -> "Search offline articles"
                    },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            leadingIcon = {
                // While a search runs the button turns into a
                // spinner, in the same place; TalkBack hears
                // "Searching".
                if (busy) {
                    CircularProgressIndicator(
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(22.dp).semantics {
                            contentDescription = "Searching"
                            liveRegion = LiveRegionMode.Polite
                        },
                    )
                } else {
                    IconButton(enabled = ready, onClick = { onSearch() }) {
                        Icon(Icons.Filled.Search, contentDescription = "Search")
                    }
                }
            },
            trailingIcon = if (below) {
                null
            } else {
                { SourceButton(online, workingOffline, onChooseSource) }
            },
            lineLimits = TextFieldLineLimits.SingleLine,
            enabled = ready,
            shape = shape,
            interactionSource = interaction,
            colors = TextFieldDefaults.colors(
                focusedContainerColor = colors.surfaceContainerLowest,
                unfocusedContainerColor = colors.surfaceContainerLowest,
                disabledContainerColor = colors.surfaceContainerLowest,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            onKeyboardAction = { onSearch() },
            // A card with a hairline rim, which turns to ink while it has
            // focus, in place of the keyboard outline (see typingFocus).
            modifier = Modifier.fillMaxWidth()
                .typingFocus()
                .shadow(1.dp, shape)
                .border(
                    if (focused) 2.dp else 1.dp,
                    if (focused) colors.onSurface else colors.outlineVariant,
                    shape,
                )
                .fieldName(if (online) "Search Wikipedia" else "Search offline articles"),
        )
        if (below) SourceButton(online, workingOffline, onChooseSource)
    }
}

/** Which source is searched, and the menu to change it. */
@Composable
private fun SourceButton(online: Boolean, workingOffline: Boolean, onChooseSource: (online: Boolean) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val shown = if (online) "Wikipedia" else "Packs"
    val colors = MaterialTheme.colorScheme
    Box(modifier = Modifier.padding(horizontal = 6.dp)) {
        // A compact chip; Surface still gives it a 48 dp touch target.
        Surface(
            onClick = { menu = true },
            shape = RoundedCornerShape(10.dp),
            color = colors.surfaceContainerHigh,
            contentColor = colors.onSurface,
            // The name holds the words shown, so it can be spoken to.
            modifier = Modifier.semantics {
                contentDescription = "$shown, choose where to search"
                role = Role.Button
            },
        ) {
            Row(
                modifier = Modifier.heightIn(min = 38.dp).padding(start = 12.dp, end = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                // Filled for the packs on this phone, a ring for the network;
                // the word beside it says which, so colour is not needed.
                Box(
                    Modifier.size(8.dp).then(
                        if (online) {
                            Modifier.border(1.5.dp, colors.onSurfaceVariant, CircleShape)
                        } else {
                            Modifier.background(colors.onTertiaryContainer, CircleShape)
                        },
                    ),
                )
                Text(shown, style = MaterialTheme.typography.labelLarge, maxLines = 1)
                Icon(Icons.Filled.ArrowDropDown, contentDescription = null, modifier = Modifier.size(18.dp))
            }
        }
        DropdownMenu(
            expanded = menu,
            onDismissRequest = { menu = false },
            modifier = Modifier.focusRing(),
            shape = RoundedCornerShape(14.dp),
            containerColor = colors.surfaceContainerLowest,
            border = BorderStroke(1.dp, colors.outlineVariant),
        ) {
            DropdownMenuItem(
                text = { Text("Offline packs") },
                modifier = Modifier.semantics { selected = !online },
                trailingIcon = { SelectedMark(!online) },
                onClick = {
                    menu = false
                    onChooseSource(false)
                },
            )
            DropdownMenuItem(
                text = { Text(if (workingOffline) "Wikipedia (Work offline is on)" else "Wikipedia") },
                enabled = !workingOffline,
                modifier = Modifier.semantics { selected = online },
                trailingIcon = { SelectedMark(online) },
                onClick = {
                    menu = false
                    onChooseSource(true)
                },
            )
        }
    }
}

/**
 * One search result. The rows together read as one card with hairlines between
 * them, while the list stays lazy: each row draws its own slice of the card.
 */
@Composable
internal fun SearchResultRow(result: SearchResult, first: Boolean, last: Boolean, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val radius = 20.dp
    val top = if (first) radius else 0.dp
    val bottom = if (last) radius else 0.dp
    Column(
        modifier = Modifier.fillMaxWidth()
            .padding(start = 12.dp, end = 12.dp, top = if (first) 8.dp else 0.dp, bottom = if (last) 8.dp else 0.dp)
            .clip(RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom))
            .background(colors.surfaceContainerLowest)
            .drawWithContent {
                drawContent()
                val line = 1.dp.toPx()
                // A rounded outline that runs past the edges shared with a
                // neighbour, where the clip cuts it off.
                val over = radius.toPx() * 2
                val from = if (first) line / 2 else -over
                val to = if (last) size.height - line / 2 else size.height + over
                drawRoundRect(
                    color = colors.outlineVariant,
                    topLeft = Offset(line / 2, from),
                    size = Size(size.width - line, to - from),
                    cornerRadius = CornerRadius(radius.toPx()),
                    style = Stroke(line),
                )
                if (!last) {
                    val y = size.height - line / 2
                    drawLine(colors.outlineVariant, Offset(0f, y), Offset(size.width, y), line)
                }
            }
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Text(result.entry.title, style = MaterialTheme.typography.titleMedium)
        result.source?.let { source ->
            Text(source, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant)
        }
    }
}

/** A failure above the search field: an icon and words, never colour alone. */
@Composable
internal fun ReaderErrorLine(message: String, modifier: Modifier = Modifier) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.error)
        ErrorText(message, modifier.weight(1f), color = MaterialTheme.colorScheme.error)
    }
}

/** The check beside the chosen source; its item says "selected" to TalkBack. */
@Composable
private fun SelectedMark(selected: Boolean) {
    // The space is kept, so that the two names line up with their marks.
    Box(Modifier.size(20.dp)) {
        if (selected) Icon(Icons.Filled.Check, contentDescription = null, modifier = Modifier.size(20.dp))
    }
}
