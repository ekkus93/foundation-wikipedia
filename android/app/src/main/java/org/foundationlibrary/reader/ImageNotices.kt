package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ButtonDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp

/**
 * REM-014: images the shown article cannot show, and where to fix it; with
 * no [banner], what its pack deliberately left out, with no action. One short
 * card over the foot of the article, which [onDismiss] closes; the volumes'
 * names are behind "Show volumes".
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ImageNotices(
    banner: ImageAvailabilityText.ArticleBanner?,
    omittedLine: String?,
    onManagePacks: () -> Unit,
    modifier: Modifier = Modifier,
    onDismiss: () -> Unit = {},
) {
    if (banner == null && omittedLine == null) return
    var showVolumes by rememberSaveable(banner) { mutableStateOf(false) }
    AppCard(
        modifier = modifier.padding(horizontal = 12.dp, vertical = 4.dp)
            .fillMaxWidth()
            .shadow(6.dp, RoundedCornerShape(20.dp))
            .then(
                if (banner == null) Modifier
                else Modifier.semantics { contentDescription = "Images not available" },
            ),
    ) {
        Row(verticalAlignment = Alignment.Top) {
            Column(modifier = Modifier.weight(1f).padding(start = 16.dp, top = 12.dp, bottom = 4.dp)) {
                if (banner != null) Text(banner.headline, style = MaterialTheme.typography.bodyMedium)
                omittedLine?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            IconButton(onClick = onDismiss, modifier = Modifier.padding(4.dp).size(48.dp)) {
                Icon(Icons.Filled.Close, contentDescription = "Dismiss image notice", modifier = Modifier.size(20.dp))
            }
        }
        if (banner == null) return@AppCard
        if (showVolumes) {
            // Scrolls within itself, so that many volumes do not cover the page.
            Column(
                modifier = Modifier.heightIn(max = 144.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp),
            ) {
                for (line in banner.volumeLines) {
                    Text(line, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
        FlowRow(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            LinkButton(onClick = onManagePacks) { Text("Manage image volumes") }
            if (banner.volumeLines.isNotEmpty()) {
                TextButton(
                    onClick = { showVolumes = !showVolumes },
                    modifier = Modifier.heightIn(min = 48.dp).semantics {
                        stateDescription = if (showVolumes) "Expanded" else "Collapsed"
                    },
                    contentPadding = PaddingValues(horizontal = 4.dp),
                    colors = ButtonDefaults.textButtonColors(
                        contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                    ),
                ) { Text(if (showVolumes) "Hide volumes" else "Show volumes") }
            }
        }
    }
}
