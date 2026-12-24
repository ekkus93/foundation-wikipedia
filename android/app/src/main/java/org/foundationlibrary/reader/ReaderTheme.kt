package org.foundationlibrary.reader

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.em

/*
 * The app's own look (2026-12-24, chosen by the owner from mockups), instead
 * of colours taken from the wallpaper: the chrome is near-black and white,
 * with one accent, crimson, for a screen's single key action and for status
 * marks. Inter for the interface, Literata for article text. Both fonts are
 * bundled (SIL Open Font License), so they need no connection. The article
 * page keeps its own paper colours (ArticleReader, ReaderBackground).
 *
 * The accent has two roles. `tertiary` is a fill, with `onTertiary` on it.
 * Accent-coloured text and icons use `onTertiaryContainer`, because crimson
 * itself is too dim to read on the dark theme's surfaces.
 *
 * The names InkAndPaperLight/Dark predate this look.
 */

/** Literata: headings and article titles. */
val Literata = FontFamily(
    Font(R.font.literata_regular, FontWeight.Normal),
    Font(R.font.literata_italic, FontWeight.Normal, FontStyle.Italic),
    Font(R.font.literata_bold, FontWeight.Bold),
    Font(R.font.literata_bold_italic, FontWeight.Bold, FontStyle.Italic),
)

/** Inter: menus, buttons, labels and body text. */
val Inter = FontFamily(
    Font(R.font.inter_regular, FontWeight.Normal),
    Font(R.font.inter_medium, FontWeight.Medium),
    Font(R.font.inter_semibold, FontWeight.SemiBold),
)

/** Light: off-white chrome, near-black actions, white cards. */
val InkAndPaperLight: ColorScheme = lightColorScheme(
    primary = Color(0xFF111113),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFF141417),
    onPrimaryContainer = Color(0xFFFFFFFF),
    inversePrimary = Color(0xFFF5F5F3),
    secondary = Color(0xFF55555C),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFE8E8E4),
    onSecondaryContainer = Color(0xFF111113),
    tertiary = Color(0xFFB4233C),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFF6E4E7),
    onTertiaryContainer = Color(0xFF8E1B2F),
    background = Color(0xFFFAFAF8),
    onBackground = Color(0xFF111113),
    surface = Color(0xFFFAFAF8),
    onSurface = Color(0xFF111113),
    surfaceVariant = Color(0xFFEEEEEA),
    onSurfaceVariant = Color(0xFF5F5F66),
    surfaceTint = Color(0xFFFAFAF8),
    inverseSurface = Color(0xFF1F1F24),
    inverseOnSurface = Color(0xFFF5F5F3),
    error = Color(0xFFB3261E),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFF9DEDC),
    onErrorContainer = Color(0xFF410E0B),
    outline = Color(0xFF87878D),
    outlineVariant = Color(0xFFE4E4E0),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFFFFFFFF),
    surfaceDim = Color(0xFFDEDEDA),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFF5F5F2),
    surfaceContainer = Color(0xFFF1F1EE),
    surfaceContainerHigh = Color(0xFFEEEEEA),
    surfaceContainerHighest = Color(0xFFE8E8E4),
)

/** Dark: near-black chrome, white actions, raised dark cards. */
val InkAndPaperDark: ColorScheme = darkColorScheme(
    primary = Color(0xFFF5F5F3),
    onPrimary = Color(0xFF111113),
    primaryContainer = Color(0xFF141417),
    onPrimaryContainer = Color(0xFFFFFFFF),
    inversePrimary = Color(0xFF111113),
    secondary = Color(0xFFB8B8C0),
    onSecondary = Color(0xFF18181C),
    secondaryContainer = Color(0xFF27272C),
    onSecondaryContainer = Color(0xFFF5F5F3),
    tertiary = Color(0xFFB4233C),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFF2A1519),
    onTertiaryContainer = Color(0xFFE6A3AE),
    background = Color(0xFF0B0B0D),
    onBackground = Color(0xFFF5F5F3),
    surface = Color(0xFF0B0B0D),
    onSurface = Color(0xFFF5F5F3),
    surfaceVariant = Color(0xFF27272C),
    onSurfaceVariant = Color(0xFFA3A3AB),
    surfaceTint = Color(0xFF0B0B0D),
    inverseSurface = Color(0xFFEEEEEA),
    inverseOnSurface = Color(0xFF111113),
    error = Color(0xFFF2B8B5),
    onError = Color(0xFF601410),
    errorContainer = Color(0xFF8C1D18),
    onErrorContainer = Color(0xFFF9DEDC),
    outline = Color(0xFF6C6C74),
    outlineVariant = Color(0xFF27272C),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFF2C2C32),
    surfaceDim = Color(0xFF0B0B0D),
    surfaceContainerLowest = Color(0xFF141417),
    surfaceContainerLow = Color(0xFF111114),
    surfaceContainer = Color(0xFF141417),
    surfaceContainerHigh = Color(0xFF18181C),
    surfaceContainerHighest = Color(0xFF1F1F24),
)

private val base = Typography()

private fun TextStyle.inter() = copy(fontFamily = Inter)

/** Inter headings: semibold, with tight tracking. */
private fun TextStyle.heading() =
    copy(fontFamily = Inter, fontWeight = FontWeight.SemiBold, letterSpacing = (-0.02).em)

/**
 * Material 3 sizes. Headlines and titles are interface headings, so they are
 * Inter; article text is Literata in the page's own stylesheet. Display
 * styles (unused by the app's screens) stay Literata.
 */
val ReaderTypography = Typography(
    displayLarge = base.displayLarge.copy(fontFamily = Literata),
    displayMedium = base.displayMedium.copy(fontFamily = Literata),
    displaySmall = base.displaySmall.copy(fontFamily = Literata),
    headlineLarge = base.headlineLarge.heading(),
    headlineMedium = base.headlineMedium.heading(),
    headlineSmall = base.headlineSmall.heading(),
    titleLarge = base.titleLarge.heading(),
    titleMedium = base.titleMedium.heading(),
    titleSmall = base.titleSmall.inter(),
    bodyLarge = base.bodyLarge.inter(),
    bodyMedium = base.bodyMedium.inter(),
    bodySmall = base.bodySmall.inter(),
    labelLarge = base.labelLarge.inter(),
    labelMedium = base.labelMedium.inter(),
    labelSmall = base.labelSmall.inter(),
)
