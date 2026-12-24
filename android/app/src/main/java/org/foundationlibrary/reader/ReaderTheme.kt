package org.foundationlibrary.reader

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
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
    outlineVariant = Color(0xFF36363D),
    scrim = Color(0xFF000000),
    surfaceBright = Color(0xFF2C2C32),
    surfaceDim = Color(0xFF0B0B0D),
    surfaceContainerLowest = Color(0xFF141417),
    surfaceContainerLow = Color(0xFF111114),
    surfaceContainer = Color(0xFF141417),
    surfaceContainerHigh = Color(0xFF18181C),
    surfaceContainerHighest = Color(0xFF1F1F24),
)

/**
 * The colours of one kind of button's "machined" face (see AppButtons.kt):
 * a fill shaded from [top] through [middle] to [bottom], a 1 dp [rim], a
 * [highlight] along the top inner edge and a [shade] along the bottom one,
 * and a soft shadow of [elevation] tinted [shadow]. [well] is the inset
 * square behind a leading icon.
 */
class ButtonFace(
    val top: Color,
    val middle: Color,
    val bottom: Color,
    val content: Color,
    val rim: Color,
    val highlight: Color,
    val shade: Color,
    val well: Color,
    val shadow: Color,
    val elevation: Dp,
    val disabledFill: Color,
    val disabledContent: Color,
    val disabledOutline: Color,
)

private fun ColorScheme.isDark() = background.luminance() < 0.5f

private fun ColorScheme.face(
    top: Color,
    bottom: Color,
    content: Color,
    rim: Color,
    highlight: Color,
    elevation: Dp,
    middle: Color = lerp(top, bottom, 0.5f),
    shade: Color = Color.Transparent,
    well: Color = onSurface.copy(alpha = 0.06f),
    shadow: Color = Color.Black,
) = ButtonFace(
    top, middle, bottom, content, rim, highlight, shade, well, shadow, elevation,
    disabledFill = surfaceContainerHigh,
    disabledContent = onSurfaceVariant,
    disabledOutline = outline,
)

/** The near-black (dark theme: white) main button. */
internal fun ColorScheme.primaryFace(): ButtonFace = if (isDark()) {
    face(
        top = Color(0xFFFFFFFF), bottom = Color(0xFFD9D9D4), content = onPrimary,
        rim = Color(0xFFFFFFFF), highlight = Color(0xFFFFFFFF), elevation = 8.dp,
        shade = Color.Black.copy(alpha = 0.35f), well = Color.Black.copy(alpha = 0.09f),
    )
} else {
    face(
        top = Color(0xFF34343A), bottom = Color(0xFF0F0F11), content = onPrimary,
        rim = Color.Black, highlight = Color.White.copy(alpha = 0.24f), elevation = 8.dp,
        shade = Color.Black.copy(alpha = 0.35f), well = Color.White.copy(alpha = 0.13f),
    )
}

/** The crimson key action, the same in both themes. */
internal fun ColorScheme.accentFace(): ButtonFace = face(
    top = lerp(tertiary, Color.White, 0.12f),
    middle = tertiary,
    bottom = lerp(tertiary, Color.Black, 0.14f),
    content = onTertiary,
    rim = lerp(tertiary, Color.Black, 0.38f),
    highlight = Color.White.copy(alpha = 0.42f),
    shade = Color.Black.copy(alpha = 0.3f),
    well = Color.White.copy(alpha = 0.18f),
    shadow = tertiary,
    elevation = 8.dp,
)

/** The neutral second button. */
internal fun ColorScheme.secondaryFace(content: Color = onSurface): ButtonFace = face(
    top = surfaceContainerLowest,
    bottom = if (isDark()) Color(0xFF101013) else surfaceContainer,
    content = content,
    rim = if (isDark()) Color(0xFF3A3A42) else Color(0xFFD6D6D1),
    highlight = if (isDark()) Color.White.copy(alpha = 0.09f) else Color.White,
    elevation = 2.dp,
)

/** The small accent-tinted button of list rows. */
internal fun ColorScheme.tintFace(): ButtonFace = face(
    top = tertiaryContainer,
    bottom = tertiaryContainer,
    content = onTertiaryContainer,
    rim = lerp(surfaceContainerLowest, tertiary, 0.38f),
    highlight = if (isDark()) Color.White.copy(alpha = 0.09f) else Color.White,
    elevation = 1.dp,
)

/** The second button on the dark hero card (`primaryContainer`), in both themes. */
internal fun ColorScheme.heroFace(): ButtonFace = ButtonFace(
    top = onPrimaryContainer.copy(alpha = 0.13f),
    middle = onPrimaryContainer.copy(alpha = 0.09f),
    bottom = onPrimaryContainer.copy(alpha = 0.05f),
    content = onPrimaryContainer,
    rim = onPrimaryContainer.copy(alpha = 0.16f),
    highlight = onPrimaryContainer.copy(alpha = 0.2f),
    shade = Color.Transparent,
    well = onPrimaryContainer.copy(alpha = 0.18f),
    shadow = Color.Black,
    // A see-through face would show its own shadow through itself.
    elevation = 0.dp,
    disabledFill = onPrimaryContainer.copy(alpha = 0.05f),
    disabledContent = onPrimaryContainer.copy(alpha = 0.55f),
    disabledOutline = onPrimaryContainer.copy(alpha = 0.35f),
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
