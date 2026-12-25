package org.foundationlibrary.reader

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import kotlin.math.pow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * REM-016.3: the app's own colour schemes meet WCAG 2.x contrast, computed from
 * the real [InkAndPaperLight] and [InkAndPaperDark] values. Text pairs need 4.5:1; outlines of
 * controls need 3:1.
 */
class ThemeContrastTest {
    private fun channel(v: Int): Double {
        val c = v / 255.0
        return if (c <= 0.03928) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)
    }

    private fun luminance(color: Color): Double {
        val argb = color.toArgb()
        return 0.2126 * channel((argb shr 16) and 0xFF) +
            0.7152 * channel((argb shr 8) and 0xFF) +
            0.0722 * channel(argb and 0xFF)
    }

    private fun ratio(a: Color, b: Color): Double {
        val x = luminance(a)
        val y = luminance(b)
        return (maxOf(x, y) + 0.05) / (minOf(x, y) + 0.05)
    }

    /** Foreground, background and a name for each text pair in a scheme. */
    private fun textPairs(s: ColorScheme): List<Triple<String, Color, Color>> {
        val pairs = mutableListOf(
            Triple("onPrimary/primary", s.onPrimary, s.primary),
            Triple("onPrimaryContainer/primaryContainer", s.onPrimaryContainer, s.primaryContainer),
            Triple("onSecondary/secondary", s.onSecondary, s.secondary),
            Triple("onSecondaryContainer/secondaryContainer", s.onSecondaryContainer, s.secondaryContainer),
            Triple("onTertiary/tertiary", s.onTertiary, s.tertiary),
            Triple("onTertiaryContainer/tertiaryContainer", s.onTertiaryContainer, s.tertiaryContainer),
            Triple("onError/error", s.onError, s.error),
            Triple("onErrorContainer/errorContainer", s.onErrorContainer, s.errorContainer),
            Triple("onBackground/background", s.onBackground, s.background),
            Triple("inverseOnSurface/inverseSurface", s.inverseOnSurface, s.inverseSurface),
            Triple("inversePrimary/inverseSurface", s.inversePrimary, s.inverseSurface),
        )
        val surfaces = listOf(
            "background" to s.background,
            "surface" to s.surface,
            "surfaceVariant" to s.surfaceVariant,
            "surfaceDim" to s.surfaceDim,
            "surfaceBright" to s.surfaceBright,
            "surfaceContainerLowest" to s.surfaceContainerLowest,
            "surfaceContainerLow" to s.surfaceContainerLow,
            "surfaceContainer" to s.surfaceContainer,
            "surfaceContainerHigh" to s.surfaceContainerHigh,
            "surfaceContainerHighest" to s.surfaceContainerHighest,
        )
        for ((name, bg) in surfaces) {
            pairs += Triple("onSurface/$name", s.onSurface, bg)
            pairs += Triple("onSurfaceVariant/$name", s.onSurfaceVariant, bg)
            pairs += Triple("primary/$name", s.primary, bg)
            pairs += Triple("secondary/$name", s.secondary, bg)
            // Accent-coloured text and icons; `tertiary` itself is a fill only.
            pairs += Triple("onTertiaryContainer/$name", s.onTertiaryContainer, bg)
            pairs += Triple("error/$name", s.error, bg)
        }
        return pairs
    }

    private fun failures(label: String, s: ColorScheme): List<String> {
        val text = textPairs(s).filter { ratio(it.second, it.third) < 4.5 }
            .map { "$label text ${it.first}: ${"%.2f".format(ratio(it.second, it.third))} < 4.5" }
        // Fields are outlined on pages, sheets and dialogs.
        val outlines = listOf(
            "background" to s.background,
            "surface" to s.surface,
            "surfaceContainerLow" to s.surfaceContainerLow,
            "surfaceContainer" to s.surfaceContainer,
            "surfaceContainerHigh" to s.surfaceContainerHigh,
        )
            .filter { ratio(s.outline, it.second) < 3.0 }
            .map { "$label outline/${it.first}: ${"%.2f".format(ratio(s.outline, it.second))} < 3" }
        return text + outlines
    }

    @Test
    fun lightSchemeMeetsWcagContrast() {
        val bad = failures("light", InkAndPaperLight)
        assertTrue(bad.joinToString("\n"), bad.isEmpty())
    }

    @Test
    fun darkSchemeMeetsWcagContrast() {
        val bad = failures("dark", InkAndPaperDark)
        assertTrue(bad.joinToString("\n"), bad.isEmpty())
    }

    /** A card's hairline edge shows against the page, a sheet and the card itself. */
    @Test
    fun cardEdgesCanBeSeen() {
        for ((scheme, need) in listOf(InkAndPaperLight to 1.15, InkAndPaperDark to 1.4)) {
            val around = listOf(scheme.surface, scheme.surfaceContainerLow, scheme.surfaceContainerLowest)
            for (under in around) {
                val seen = ratio(scheme.outlineVariant, under)
                assertTrue("$under: ${"%.2f".format(seen)} < $need", seen >= need)
            }
        }
    }

    /** A switch that is on differs from one that is off by more than the thumb's place. */
    @Test
    fun theSwitchTracksOnAndOffCanBeToldApart() {
        for (scheme in listOf(InkAndPaperLight, InkAndPaperDark)) {
            val seen = ratio(scheme.primary, scheme.outlineVariant)
            assertTrue("${"%.2f".format(seen)}", seen >= 3.0)
        }
    }

    /** One accent, the same crimson in both themes, and the same dark hero card. */
    @Test
    fun theAccentAndHeroCardAreTheSameInBothThemes() {
        for (scheme in listOf(InkAndPaperLight, InkAndPaperDark)) {
            assertEquals(Color(0xFFB4233C), scheme.tertiary)
            assertEquals(Color(0xFFFFFFFF), scheme.onTertiary)
            assertEquals(Color(0xFF141417), scheme.primaryContainer)
        }
    }

    @Test
    fun contrastMathMatchesKnownValues() {
        val black = Color(0xFF000000)
        val white = Color(0xFFFFFFFF)
        assertTrue(kotlin.math.abs(ratio(black, white) - 21.0) < 1e-9)
        assertTrue(kotlin.math.abs(ratio(white, white) - 1.0) < 1e-9)
    }
}
