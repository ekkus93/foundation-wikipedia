package org.foundationlibrary.reader

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Arrangement
import android.content.Context
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/**
 * Where this app's network traffic goes, in the order a user meets it, for
 * the Work offline setting in force. Each line must stay true for the Android
 * app as built (STATE-003). Work offline covers every request, AI servers
 * included ([WorkOfflineSwitch]).
 */
internal fun androidNetworkDisclosures(workOffline: Boolean): List<Int> = listOf(
    if (workOffline) R.string.privacy_articles_offline else R.string.privacy_articles_online,
    if (workOffline) R.string.privacy_media_offline else R.string.privacy_media_online,
    if (workOffline) R.string.privacy_links_offline else R.string.privacy_links_online,
    if (workOffline) R.string.privacy_packs_offline else R.string.privacy_packs_online,
    if (workOffline) R.string.privacy_models_offline else R.string.privacy_models_online,
    if (workOffline) R.string.privacy_ai_offline else R.string.privacy_ai_online,
    if (workOffline) R.string.privacy_certificates_offline else R.string.privacy_certificates_online,
    R.string.privacy_keys,
    R.string.privacy_backups,
    R.string.privacy_analytics,
)

/** STATE-003 Android Privacy & Network page. */
@Composable
fun PrivacyNetworkSection(workOffline: Boolean) {
    val context = LocalContext.current
    val prefs = remember {
        context.getSharedPreferences(ReaderOfflinePreference.FILE, Context.MODE_PRIVATE)
    }
    var allowMobileData by remember {
        mutableStateOf(
            OfficialPackPreference.mobileDataAllowed(
                prefs.getString(OfficialPackPreference.MOBILE_DATA_KEY, null),
            ),
        )
    }
    var saveFailed by remember { mutableStateOf(false) }
    // Large text needs the card's width to keep words whole (REM-016.3).
    val largeText = LocalDensity.current.fontScale > 1.3f
    val inset = if (largeText) 8.dp else CARD_INSET
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        AppCard(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = MIN_TOUCH_ROW)
                    .toggleable(
                        value = allowMobileData,
                        role = Role.Switch,
                        onValueChange = { allowed ->
                            val saved = prefs.edit()
                                .putString(
                                    OfficialPackPreference.MOBILE_DATA_KEY,
                                    OfficialPackPreference.encodeMobileData(allowed),
                                )
                                .commit()
                            if (saved) allowMobileData = allowed
                            saveFailed = !saved
                        },
                    )
                    .padding(horizontal = CARD_INSET, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(stringResource(R.string.privacy_mobile_switch), modifier = Modifier.weight(1f))
                Switch(checked = allowMobileData, onCheckedChange = null, colors = appSwitchColors())
            }
        }
        Note(
            stringResource(
                if (allowMobileData) R.string.privacy_mobile_on else R.string.privacy_mobile_off,
            ),
        )
        if (saveFailed) ErrorLine(stringResource(R.string.privacy_save_failed))
        GroupHeading(stringResource(R.string.privacy_heading))
        AppCard(modifier = Modifier.fillMaxWidth()) {
            androidNetworkDisclosures(workOffline).forEachIndexed { index, line ->
                if (index > 0) HairlineDivider()
                val place = Modifier.padding(horizontal = inset, vertical = 12.dp)
                if (largeText) {
                    // No width to spare for a column of bullets: long
                    // addresses would break mid-word (REM-016.3).
                    Text(stringResource(R.string.privacy_item, stringResource(line)), modifier = place)
                } else {
                    BulletItem(stringResource(line), place)
                }
            }
        }
    }
}

/** A list item with its bullet in its own column, so that lines hang. */
@Composable
private fun BulletItem(text: String, modifier: Modifier = Modifier) {
    val style = MaterialTheme.typography.bodyMedium
    Row(
        // Read as one item.
        modifier = modifier.semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("•", style = style)
        Text(text, style = style)
    }
}
