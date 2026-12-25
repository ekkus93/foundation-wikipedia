@file:OptIn(ExperimentalMaterial3Api::class)

package org.foundationlibrary.reader

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * The bar over Settings: the way back on its own row, then the page's one
 * title below it. Unlike Material's fixed-height bar it grows, so a long name
 * wraps and is never cut short with large text (REM-016.3).
 */
@Composable
internal fun SettingsTopBar(
    title: String,
    backLabel: String,
    /** Page content has scrolled up under the bar. */
    scrolled: Boolean = false,
    onBack: () -> Unit,
) {
    Surface(color = MaterialTheme.colorScheme.background) {
        Column(
            modifier = Modifier.fillMaxWidth()
                .windowInsetsPadding(TopAppBarDefaults.windowInsets)
                .padding(top = 4.dp),
        ) {
            TextButton(
                onClick = onBack,
                // The button's own 12 dp puts its word at the page's inset.
                modifier = Modifier.padding(horizontal = 8.dp).heightIn(min = 48.dp),
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
            ) { Text(backLabel, fontWeight = FontWeight.SemiBold) }
            Text(
                title,
                style = MaterialTheme.typography.titleLarge,
                modifier = Modifier.padding(horizontal = 20.dp).semantics { heading() },
            )
            HeaderEdge(scrolled, Modifier.padding(top = 4.dp))
        }
    }
}
