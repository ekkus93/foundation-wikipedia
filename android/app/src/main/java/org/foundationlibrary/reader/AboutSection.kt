package org.foundationlibrary.reader

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext

/** The statement that the app is independent of the Wikimedia Foundation. */
const val NON_AFFILIATION =
    "An independent app for reading Wikipedia articles; it is not made by or affiliated " +
        "with the Wikimedia Foundation. Wikipedia is a trademark of the Wikimedia Foundation."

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
    Text("About", style = MaterialTheme.typography.titleLarge)
    Text("Foundation Library ${version?.let { "version $it " } ?: ""}— development preview.")
    Text(NON_AFFILIATION)
    Text(
        "Article text is available under the Creative Commons Attribution-ShareAlike licence " +
            "(CC BY-SA 4.0) from its authors; each article shows the exact revision it came from. " +
            "Images have their own licences, shown at the end of each article and under " +
            "Wikipedia & Offline Data › Licence and credits.",
    )
    Text(ON_DEVICE_SEARCH_CREDITS)
    Text(FONT_CREDITS)
    OpenSourceLicences()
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
