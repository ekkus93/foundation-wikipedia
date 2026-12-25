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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp

/**
 * Where this app's network traffic goes, in the order a user meets it. Each
 * line must stay true for the Android app as built (STATE-003); controls for
 * features Android does not have (online articles, audio/video) are not shown.
 */
internal val ANDROID_NETWORK_DISCLOSURES = listOf(
    "Articles: the reader shows articles only from installed packs and makes no network " +
        "requests while you read.",
    "Audio and video: not stored in packs. They play only when you tap Play online, and " +
        "then stream from Wikimedia's media servers (upload.wikimedia.org), which see your " +
        "IP address and the file played, after you agree to a notice the first time. Over " +
        "mobile data only if you turned that on with the switch above. Nothing is saved.",
    "Official packs: the list and downloads come from GitHub, only after you agree to the " +
        "notice in Wikipedia & Offline Data. Over mobile data only if you turned that on " +
        "with the switch above. The " +
        "pack list is checked for updates by itself only if you choose Daily or Weekly " +
        "there (Off by default); updates are installed only when you choose Update.",
    "AI chat: nothing is sent until you review a request and choose Send. A model server " +
        "on your local network receives the question and the listed passages (so the phone " +
        "is not offline); a hosted provider (Anthropic or OpenAI) receives them over the " +
        "internet. There is no fallback to another model.",
    "API keys are kept in Android's secure Keystore, never shown again and not backed up.",
    "Nothing the app keeps (library, saved articles, bookmarks, history, chats, settings) " +
        "is included in Android backups or in transfers to a new phone.",
    "The app sends no analytics or usage data.",
)

/** STATE-003 Android Privacy & Network page. */
@Composable
fun PrivacyNetworkSection() {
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
    val inset = if (LocalDensity.current.fontScale > 1.3f) 8.dp else CARD_INSET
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
                Text("Download packs over mobile data", modifier = Modifier.weight(1f))
                Switch(checked = allowMobileData, onCheckedChange = null, colors = appSwitchColors())
            }
        }
        Note(
            if (allowMobileData) {
                "Pack downloads and audio or video may use mobile data and count toward your data plan."
            } else {
                "Pack downloads and audio or video wait for Wi-Fi or another unmetered connection."
            },
        )
        if (saveFailed) ErrorLine("This choice could not be saved; the previous setting stays.")
        GroupHeading("What goes over the network")
        AppCard(modifier = Modifier.fillMaxWidth()) {
            ANDROID_NETWORK_DISCLOSURES.forEachIndexed { index, line ->
                if (index > 0) HairlineDivider()
                Text("• $line", modifier = Modifier.padding(horizontal = inset, vertical = 12.dp))
            }
        }
    }
}
