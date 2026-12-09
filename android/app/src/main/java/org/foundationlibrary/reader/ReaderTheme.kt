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

/*
 * The app's own look (2026-12-09, chosen by the owner): "ink and paper"
 * colours, the same as the article pages' stylesheet (wiki-source
 * reader_document), instead of colours taken from the wallpaper. Literata,
 * a serif made for reading on screens, for headings and article titles;
 * Inter for everything else. Both are bundled (SIL Open Font License), so
 * they need no connection.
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

/** Light: warm paper, deep ink blue, a brass accent. */
val InkAndPaperLight: ColorScheme = lightColorScheme(
    primary = Color(0xFF2F5A8A),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFD6E3F3),
    onPrimaryContainer = Color(0xFF0F2A47),
    inversePrimary = Color(0xFF9DBBE0),
    secondary = Color(0xFF7A5C1E),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFF1E3C2),
    onSecondaryContainer = Color(0xFF2B1F05),
    tertiary = Color(0xFF4E6355),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFD5E8D9),
    onTertiaryContainer = Color(0xFF0C1F14),
    background = Color(0xFFFBF8F1),
    onBackground = Color(0xFF1F2430),
    surface = Color(0xFFFBF8F1),
    onSurface = Color(0xFF1F2430),
    surfaceVariant = Color(0xFFECE6DA),
    onSurfaceVariant = Color(0xFF4A4F5A),
    surfaceTint = Color(0xFF2F5A8A),
    inverseSurface = Color(0xFF2F3238),
    inverseOnSurface = Color(0xFFF2EEE5),
    error = Color(0xFFB3261E),
    onError = Color(0xFFFFFFFF),
    errorContainer = Color(0xFFF9DEDC),
    onErrorContainer = Color(0xFF410E0B),
    outline = Color(0xFF7C7F87),
    outlineVariant = Color(0xFFD5CFC3),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFFFBF8F1),
    surfaceDim = Color(0xFFE2DCCF),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFF6F2E9),
    surfaceContainer = Color(0xFFF1ECE1),
    surfaceContainerHigh = Color(0xFFECE6DA),
    surfaceContainerHighest = Color(0xFFE6E0D3),
)

/** Dark: soft charcoal (not pure black), warm off-white text. */
val InkAndPaperDark: ColorScheme = darkColorScheme(
    primary = Color(0xFF9DBBE0),
    onPrimary = Color(0xFF0E2A47),
    primaryContainer = Color(0xFF2B4566),
    onPrimaryContainer = Color(0xFFD6E3F3),
    inversePrimary = Color(0xFF2F5A8A),
    secondary = Color(0xFFD6B26A),
    onSecondary = Color(0xFF3D2E0A),
    secondaryContainer = Color(0xFF5A4518),
    onSecondaryContainer = Color(0xFFF1E3C2),
    tertiary = Color(0xFFB4CCB9),
    onTertiary = Color(0xFF203528),
    tertiaryContainer = Color(0xFF364B3E),
    onTertiaryContainer = Color(0xFFD5E8D9),
    background = Color(0xFF1B1D21),
    onBackground = Color(0xFFE8E4DA),
    surface = Color(0xFF1B1D21),
    onSurface = Color(0xFFE8E4DA),
    surfaceVariant = Color(0xFF3A3D43),
    onSurfaceVariant = Color(0xFFC2BDB2),
    surfaceTint = Color(0xFF9DBBE0),
    inverseSurface = Color(0xFFE8E4DA),
    inverseOnSurface = Color(0xFF2F3238),
    error = Color(0xFFF2B8B5),
    onError = Color(0xFF601410),
    errorContainer = Color(0xFF8C1D18),
    onErrorContainer = Color(0xFFF9DEDC),
    outline = Color(0xFF8D8A84),
    outlineVariant = Color(0xFF45474C),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFF3A3C41),
    surfaceDim = Color(0xFF1B1D21),
    surfaceContainerLowest = Color(0xFF16181B),
    surfaceContainerLow = Color(0xFF1F2125),
    surfaceContainer = Color(0xFF24272C),
    surfaceContainerHigh = Color(0xFF2B2E33),
    surfaceContainerHighest = Color(0xFF33363C),
)

private val base = Typography()

private fun TextStyle.inter() = copy(fontFamily = Inter)

/** Material 3 sizes; Literata for display, headline and the larger titles. */
val ReaderTypography = Typography(
    displayLarge = base.displayLarge.copy(fontFamily = Literata),
    displayMedium = base.displayMedium.copy(fontFamily = Literata),
    displaySmall = base.displaySmall.copy(fontFamily = Literata),
    headlineLarge = base.headlineLarge.copy(fontFamily = Literata),
    headlineMedium = base.headlineMedium.copy(fontFamily = Literata),
    headlineSmall = base.headlineSmall.copy(fontFamily = Literata),
    titleLarge = base.titleLarge.copy(fontFamily = Literata),
    titleMedium = base.titleMedium.copy(fontFamily = Literata, fontWeight = FontWeight.Normal),
    titleSmall = base.titleSmall.inter(),
    bodyLarge = base.bodyLarge.inter(),
    bodyMedium = base.bodyMedium.inter(),
    bodySmall = base.bodySmall.inter(),
    labelLarge = base.labelLarge.inter(),
    labelMedium = base.labelMedium.inter(),
    labelSmall = base.labelSmall.inter(),
)
