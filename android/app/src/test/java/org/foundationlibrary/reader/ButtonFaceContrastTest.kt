package org.foundationlibrary.reader

import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import org.foundationlibrary.reader.a11y.contrast
import org.junit.Assert.assertTrue
import org.junit.Test

/** Button labels against every shade of the face they are drawn on. */
class ButtonFaceContrastTest {
    private fun faces(s: ColorScheme): List<Triple<String, ButtonFace, Color>> = listOf(
        Triple("primary", s.primaryFace(), s.background),
        Triple("accent", s.accentFace(), s.background),
        Triple("secondary", s.secondaryFace(), s.background),
        Triple("danger", s.secondaryFace(content = s.error), s.background),
        Triple("tint", s.tintFace(), s.surfaceContainerLowest),
        Triple("hero", s.heroFace(), s.primaryContainer),
    )

    private fun check(label: String, s: ColorScheme) {
        val bad = mutableListOf<String>()
        for ((name, face, under) in faces(s)) {
            for (shade in listOf(face.top, face.middle, face.bottom)) {
                val ratio = contrast(face.content, shade.compositeOver(under))
                if (ratio < 4.5) bad += "$label $name: ${"%.2f".format(ratio)} < 4.5"
            }
            val fill = face.disabledFill.compositeOver(under)
            val ratio = contrast(face.disabledContent.compositeOver(fill), fill)
            if (ratio < 3.0) bad += "$label $name disabled: ${"%.2f".format(ratio)} < 3"
        }
        assertTrue(bad.joinToString("\n"), bad.isEmpty())
    }

    @Test
    fun lightButtonLabelsAreReadable() = check("light", InkAndPaperLight)

    @Test
    fun darkButtonLabelsAreReadable() = check("dark", InkAndPaperDark)
}
