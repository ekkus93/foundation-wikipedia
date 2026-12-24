package org.foundationlibrary.reader

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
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
        NoticeCard(modifier) {
            Text(omittedLine, style = MaterialTheme.typography.bodySmall)
        }
    }
    if (banner != null) {
        NoticeCard(modifier.semantics { contentDescription = "Images not available" }) {
            Text(banner.headline, style = MaterialTheme.typography.titleSmall)
            for (line in banner.volumeLines) {
                Text(line, style = MaterialTheme.typography.bodySmall)
            }
            omittedLine?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
            LinkButton(onClick = onManagePacks) { Text("Manage image volumes") }
        }
    }
}

/** An opaque card over the foot of the article. */
@Composable
private fun NoticeCard(modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = MaterialTheme.colorScheme
    val shape = RoundedCornerShape(20.dp)
    Column(
        modifier = modifier.padding(horizontal = 12.dp, vertical = 8.dp)
            .fillMaxWidth()
            .shadow(6.dp, shape)
            .background(colors.surfaceContainerLowest, shape)
            .border(1.dp, colors.outlineVariant, shape)
            .padding(horizontal = 16.dp, vertical = 10.dp),
    ) {
        CompositionLocalProvider(LocalContentColor provides colors.onSurface) { content() }
    }
}
