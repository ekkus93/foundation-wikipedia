package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/**
 * The reader's search bar: one rounded field, the search button at its start
 * and where to search at its end.
 */
@Composable
internal fun ReaderSearchBar(
    query: String,
    onQueryChange: (String) -> Unit,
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
        TextField(
            value = query,
            onValueChange = onQueryChange,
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
            singleLine = true,
            enabled = ready,
            shape = RoundedCornerShape(28.dp),
            colors = TextFieldDefaults.colors(
                focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { onSearch() }),
            modifier = Modifier.fillMaxWidth()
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
    Box {
        TextButton(
            onClick = { menu = true },
            // The name holds the words shown, so it can be spoken to.
            modifier = Modifier.semantics { contentDescription = "$shown, choose where to search" },
        ) {
            Text(shown, style = MaterialTheme.typography.labelLarge)
            Icon(Icons.Filled.ArrowDropDown, contentDescription = null)
        }
        DropdownMenu(
            expanded = menu,
            onDismissRequest = { menu = false },
            modifier = Modifier.focusRing(),
        ) {
            DropdownMenuItem(
                text = { Text("Offline packs") },
                onClick = {
                    menu = false
                    onChooseSource(false)
                },
            )
            DropdownMenuItem(
                text = { Text(if (workingOffline) "Wikipedia (Work offline is on)" else "Wikipedia") },
                enabled = !workingOffline,
                onClick = {
                    menu = false
                    onChooseSource(true)
                },
            )
        }
    }
}
