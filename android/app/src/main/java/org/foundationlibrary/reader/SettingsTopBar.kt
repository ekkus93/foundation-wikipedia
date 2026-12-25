@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.material3.ButtonDefaults
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.union
import androidx.compose.ui.Alignment
import androidx.compose.ui.platform.LocalConfiguration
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
    // A short window (a phone on its side) has no height for two rows: the
    // title follows the way back, and wraps below it if it must.
    val compact = ReaderChrome.isCompact(LocalConfiguration.current.screenHeightDp)
    Surface(color = MaterialTheme.colorScheme.background) {
        Column(
            modifier = Modifier.fillMaxWidth()
                .windowInsetsPadding(
                    TopAppBarDefaults.windowInsets.union(
                        WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Top),
                    ),
                )
                .padding(top = 4.dp),
        ) {
            val back = @Composable {
                TextButton(
                    onClick = onBack,
                    // The button's own 12 dp puts its word at the page's inset.
                    modifier = Modifier.padding(horizontal = 8.dp).heightIn(min = 48.dp),
                    colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
                ) { Text(backLabel, fontWeight = FontWeight.SemiBold) }
            }
            val heading = @Composable {
                Text(
                    title,
                    style = MaterialTheme.typography.titleLarge,
                    modifier = Modifier.padding(horizontal = 20.dp).semantics { heading() },
                )
            }
            if (compact) {
                FlowRow(itemVerticalAlignment = Alignment.CenterVertically) {
                    back()
                    heading()
                }
            } else {
                back()
                heading()
            }
            HeaderEdge(scrolled, Modifier.padding(top = 4.dp))
        }
    }
}
