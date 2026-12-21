package org.foundationlibrary.reader

import org.junit.Assert.assertEquals
import org.junit.Test

/** Mirrors desktop/scripts/chatMath.test.mjs. */
class ChatMathTest {
    private fun same(expected: String, input: String) = assertEquals(expected, chatTextWithMath(input))

    @Test
    fun inlineTexBecomesReadableText() {
        same("The ratio is π, about 3.14.", "The ratio is \$\\pi\$, about 3.14.")
        same("Area is A = π r².", "Area is \$A = \\pi r^2\$.")
        same("Use C = 2π r here.", "Use \\(C = 2\\pi r\\) here.")
        same("C/d is constant", "\$\\frac{C}{d}\$ is constant")
        same("x⁵/120 - x³/6 + x = 0", "\$\\frac{x^5}{120} - \\frac{x^3}{6} + x = 0\$")
        same("√2 ≈ 1.414", "\$\\sqrt{2} \\approx 1.414\$")
        same("1/√(2π)", "\$\\frac{1}{\\sqrt{2\\pi}}\$")
        same("mₑ and xᵢ₊₁ and e^(iπ)", "\$m_e\$ and \$x_{i+1}\$ and \$e^{i\\pi}\$")
        same("∑ₙ₌₁^∞ 1/n² = π²/6", "\$\\sum_{n=1}^{\\infty} \\frac{1}{n^2} = \\frac{\\pi^2}{6}\$")
        same("circumference × 2", "\$\\text{circumference} \\times 2\$")
    }

    @Test
    fun displayMathIsSetOffAndTextWithoutMathIsUntouched() {
        same("So:\n π = C/d \nDone.", "So:\n\$\$\\pi = \\frac{C}{d}\$\$\nDone.")
        same(" x² ", "\\[ x^2 \\]")
        val plain = "It costs \$5 or \$6, and a path C:\\temp is not math. 2 * 3 ^ 4"
        same(plain, plain)
        same("Escaped \\\$100 and \\\$200 stay.", "Escaped \\\$100 and \\\$200 stay.")
        same("empty \$\$ and \$ \$ stay", "empty \$\$ and \$ \$ stay")
    }

    @Test
    fun oddOrHostileTexNeverThrowsAndNeverProducesMarkup() {
        val hostile = listOf(
            "\\frac{1", "{{{{", "\\sqrt", "^", "x^", "\\\\", "\\unknown{a}", "a".repeat(5000),
            "{".repeat(100) + "}".repeat(100), "\\frac".repeat(50),
        )
        for (tex in hostile) {
            texToText(tex)
            chatTextWithMath("\$$tex\$")
        }
        assertEquals("<img src=x onerror=alert(1)>", texToText("<img src=x onerror=alert(1)>"))
        assertEquals("sin x + log y", texToText("\\sin x + \\log y"))
    }

    @Test
    fun chatMarkdownShowsMathAsTextAndKeepsCitationMarkers() {
        val shown = chatMarkdown("Circles use \$\\pi\$ [1], and **area** is \\(\\pi r^2\\) [2].")
        assertEquals("Circles use π [1], and area is π r² [2].", shown.text)
    }
}
