package org.foundationlibrary.reader

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/*
 * Icons the app needs that Material's core icon set lacks, drawn on a
 * 24-unit grid like Material's own. Kept here rather than adding the large
 * extended icon library.
 */
object AppIcons {
    private fun icon(name: String, path: String): ImageVector =
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
            .addPath(addPathNodes(path), fill = SolidColor(Color.Black))
            .build()

    val FileAdd = icon(
        "FileAdd",
        "M6 2h8l6 6v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zm7 1.5V9h5.5L13 3.5zM11 12v3H8v2h3v3h2v-3h3v-2h-3v-3h-2z",
    )
    val Folder = icon("Folder", "M10 4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h6z")
    val Eye = icon(
        "Eye",
        "M12 5c5 0 9 4.5 10 7-1 2.5-5 7-10 7S3 14.5 2 12c1-2.5 5-7 10-7zm0 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8zm0 2a2 2 0 1 1 0 4 2 2 0 0 1 0-4z",
    )
    val Tune = icon(
        "Tune",
        "M3 5h10v2H3V5zm14 0h4v2h-4V5zm-2-2h2v6h-2V3zM3 11h4v2H3v-2zm8 0h10v2H11v-2zM7 9h2v6H7V9zm-4 8h10v2H3v-2zm14 0h4v2h-4v-2zm-2-2h2v6h-2v-6z",
    )
    val Book = icon(
        "Book",
        "M4 4.5C4 3.7 4.7 3 5.5 3H11v16H5.5c-.8 0-1.5.4-1.5 1V4.5zM13 3h5.5c.8 0 1.5.7 1.5 1.5V20c0-.6-.7-1-1.5-1H13V3z",
    )
    val Sparkle = icon(
        "Sparkle",
        "M12 2l2.2 5.8L20 10l-5.8 2.2L12 18l-2.2-5.8L4 10l5.8-2.2L12 2zm7 13l1 2.5 2.5 1-2.5 1-1 2.5-1-2.5-2.5-1 2.5-1 1-2.5z",
    )
    val Globe = icon(
        "Globe",
        "M12 2a10 10 0 1 1 0 20 10 10 0 0 1 0-20zm-1.9 2.2A8 8 0 0 0 4.1 11h3.9c.1-2.5.8-4.9 2.1-6.8zm3.8 0c1.3 1.9 2 4.3 2.1 6.8h3.9a8 8 0 0 0-6-6.8zM10 11h4c-.1-2.4-.8-4.6-2-6.3-1.2 1.7-1.9 3.9-2 6.3zm-5.9 2a8 8 0 0 0 6 6.8c-1.3-1.9-2-4.3-2.1-6.8H4.1zm5.9 0c.1 2.4.8 4.6 2 6.3 1.2-1.7 1.9-3.9 2-6.3h-4zm5.9 0c-.1 2.5-.8 4.9-2.1 6.8a8 8 0 0 0 6-6.8h-3.9z",
    )
    val Storage = icon(
        "Storage",
        "M4 5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V5zm2 9v5h12v-5H6zm9 1.5a1 1 0 1 1 0 2 1 1 0 0 1 0-2z",
    )
    val History = icon(
        "History",
        "M13 3a9 9 0 1 1-8.5 12h2.1A7 7 0 1 0 6 9.3L8.5 12H2V5.5l2.6 2.6A9 9 0 0 1 13 3zm-1 5h2v4.6l3.2 1.9-1 1.7L12 13.7V8z",
    )
    val Wrench = icon(
        "Wrench",
        "M21.7 6.3l-3.2 3.2-2.8-.7-.7-2.8 3.2-3.2a6 6 0 0 0-7.6 7.6L3.3 17.7a1.9 1.9 0 0 0 2.7 2.7l7.3-7.3a6 6 0 0 0 7.6-7.6z",
    )
    val Download = icon("Download", "M11 3h2v9.2l3.3-3.3 1.4 1.4L12 16l-5.7-5.7 1.4-1.4 3.3 3.3V3zM5 18h14v2H5v-2z")
    val Stop = icon("Stop", "M7 7h10v10H7V7z")
}

/** What each Settings category holds, shown under its title in the Settings menu. */
val ReaderSettingsCategory.description: String
    get() = when (this) {
        ReaderSettingsCategory.GENERAL -> "Nothing to set here yet"
        ReaderSettingsCategory.APPEARANCE_READING -> "Colour theme: light, dark or the phone's"
        ReaderSettingsCategory.AI_ASSISTANT -> "On-device, local or hosted model"
        ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA -> "Work offline, import and manage packs"
        ReaderSettingsCategory.STORAGE -> "Where packs are kept, space used"
        ReaderSettingsCategory.HISTORY_SAVED_CONTENT -> "Saved articles, reading history"
        ReaderSettingsCategory.PRIVACY_NETWORK -> "What leaves this phone"
        ReaderSettingsCategory.ADVANCED -> "Nothing to set here yet"
        ReaderSettingsCategory.ABOUT -> "Version, licences, credits"
    }

val ReaderSettingsCategory.icon: ImageVector
    get() = when (this) {
        ReaderSettingsCategory.GENERAL -> AppIcons.Tune
        ReaderSettingsCategory.APPEARANCE_READING -> AppIcons.Book
        ReaderSettingsCategory.AI_ASSISTANT -> AppIcons.Sparkle
        ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA -> AppIcons.Globe
        ReaderSettingsCategory.STORAGE -> AppIcons.Storage
        ReaderSettingsCategory.HISTORY_SAVED_CONTENT -> AppIcons.History
        ReaderSettingsCategory.PRIVACY_NETWORK -> Icons.Filled.Lock
        ReaderSettingsCategory.ADVANCED -> AppIcons.Wrench
        ReaderSettingsCategory.ABOUT -> Icons.Filled.Info
    }
