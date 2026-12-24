package org.foundationlibrary.reader

import android.content.res.Configuration
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp

@Composable
private fun Buttons(enabled: Boolean) {
    Column(Modifier.padding(20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        InkButton({}, Modifier.fillMaxWidth(), enabled, Icons.Filled.Add) { Text("Add packs") }
        AccentButton({}, Modifier.fillMaxWidth(), enabled, Icons.Filled.Refresh) { Text("Update all") }
        PaperButton({}, enabled = enabled) { Text("Choose a folder") }
        TintButton({}, enabled = enabled) { Text("Update") }
        DangerButton({}, enabled = enabled) { Text("Remove pack") }
        LinkButton({}, enabled = enabled) { Text("Manage packs") }
        Column(
            Modifier.background(MaterialTheme.colorScheme.primaryContainer, RoundedCornerShape(24.dp))
                .padding(20.dp),
        ) {
            HeroButton({}, enabled = enabled) { Text("Choose") }
        }
    }
}

@Preview(name = "light")
@Preview(name = "dark", uiMode = Configuration.UI_MODE_NIGHT_YES)
@Preview(name = "large text", fontScale = 2f, widthDp = 320)
@Composable
private fun EnabledButtonsPreview() = Preview { Buttons(enabled = true) }

@Preview(name = "light, disabled")
@Preview(name = "dark, disabled", uiMode = Configuration.UI_MODE_NIGHT_YES)
@Composable
private fun DisabledButtonsPreview() = Preview { Buttons(enabled = false) }

@Composable
private fun Preview(content: @Composable () -> Unit) {
    val scheme = if (isSystemInDarkTheme()) InkAndPaperDark else InkAndPaperLight
    MaterialTheme(colorScheme = scheme, typography = ReaderTypography) { Surface(content = content) }
}
