package org.foundationlibrary.reader

import androidx.compose.ui.unit.dp
import androidx.compose.ui.Modifier
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext

/** The statement that the app is independent of the Wikimedia Foundation. */
const val NON_AFFILIATION =
    "An independent app for reading Wikipedia articles; it is not made by or affiliated " +
        "with the Wikimedia Foundation. Wikipedia is a trademark of the Wikimedia Foundation."

/** The licence of the app's own code (owner decision, 2026-12-27). */
const val APP_LICENCE =
    "The app's own code is open source under the Apache License 2.0. The full text is in " +
        "Open-source licences below."

/**
 * Settings › About (SEC-002): what the app is, that it is independent of the
 * Wikimedia Foundation, and how article text and images are licensed. Static
 * text, so it shows with no connection. Same wording as the desktop.
 */
@Composable
fun AboutSection() {
    val context = LocalContext.current
    val version = try {
        context.packageManager.getPackageInfo(context.packageName, 0).versionName
    } catch (ignored: Exception) {
        ignored.rethrowIfCancelled()
        null
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        AppCard(modifier = Modifier.fillMaxWidth()) {
            val row = Modifier.padding(CARD_INSET)
            Text("Foundation Library ${version?.let { "version $it " } ?: ""}— development preview.", row)
            HairlineDivider()
            Text(NON_AFFILIATION, row)
            HairlineDivider()
            Text(APP_LICENCE, row)
            HairlineDivider()
            Text(
                "Article text is available under the Creative Commons Attribution-ShareAlike licence " +
                    "(CC BY-SA 4.0) from its authors; each article shows the exact revision it came from. " +
                    "Images have their own licences, shown at the end of each article and under " +
                    "Wikipedia & Offline Data › Licence and credits.",
                row,
            )
            HairlineDivider()
            Text(ON_DEVICE_SEARCH_CREDITS, row)
            HairlineDivider()
            Text(FONT_CREDITS, row)
        }
        OpenSourceLicences()
    }
}

/** ADR 0010: the on-device passage search model and runtime the app ships. */
const val ON_DEVICE_SEARCH_CREDITS =
    "Chat finds passages on this device with the all-MiniLM-L6-v2 model " +
        "(sentence-transformers, Apache License 2.0) run by llama.cpp " +
        "(MIT License, copyright the ggml authors)."

/** The bundled fonts; their licence texts ship in the app (res/raw). */
const val FONT_CREDITS =
    "Fonts: Literata (copyright the Literata Project Authors), Inter (copyright the " +
        "Inter Project Authors) and STIX Two Math (copyright the STIX Fonts Project " +
        "Authors), all under the SIL Open Font License 1.1."
