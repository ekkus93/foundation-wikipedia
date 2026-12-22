package org.foundationlibrary.reader

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * REM-014: images the shown article cannot show, and where to fix it; with
 * no [banner], what its pack deliberately left out, with no action.
 */
@Composable
internal fun ImageNotices(
    banner: ImageAvailabilityText.ArticleBanner?,
    omittedLine: String?,
    onManagePacks: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (banner == null && omittedLine != null) {
        Text(
            omittedLine,
            style = MaterialTheme.typography.bodySmall,
            modifier = modifier.fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .semantics { contentDescription = "Images left out of this pack" },
        )
    }
    if (banner != null) {
        Column(
            modifier = modifier.fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceContainerHigh)
                .padding(horizontal = 16.dp, vertical = 8.dp)
                .semantics { contentDescription = "Images not available" },
        ) {
            Text(banner.headline, style = MaterialTheme.typography.titleSmall)
            for (line in banner.volumeLines) {
                Text(line, style = MaterialTheme.typography.bodySmall)
            }
            omittedLine?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
            TextButton(onClick = onManagePacks) { Text("Manage image volumes") }
        }
    }
}
