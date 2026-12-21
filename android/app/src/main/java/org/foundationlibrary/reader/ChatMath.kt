package org.foundationlibrary.reader

/**
 * Chat models write math as TeX (`$\pi$`, `\(x^2\)`, `$$\frac{a}{b}$$`). The
 * chat shows plain text, so simple TeX is turned into readable text here
 * (`π`, `x²`, `a/b`). Only text inside math delimiters is touched, and
 * nothing is ever interpreted as markup. Mirrors desktop/src/chatMath.ts.
 */

private val SYMBOLS: Map<String, String> = mapOf(
    "alpha" to "α", "beta" to "β", "gamma" to "γ", "delta" to "δ", "epsilon" to "ε", "varepsilon" to "ε",
    "zeta" to "ζ", "eta" to "η", "theta" to "θ", "vartheta" to "ϑ", "iota" to "ι", "kappa" to "κ",
    "lambda" to "λ", "mu" to "μ", "nu" to "ν", "xi" to "ξ", "pi" to "π", "varpi" to "ϖ", "rho" to "ρ",
    "sigma" to "σ", "tau" to "τ", "upsilon" to "υ", "phi" to "φ", "varphi" to "φ", "chi" to "χ",
    "psi" to "ψ", "omega" to "ω", "Gamma" to "Γ", "Delta" to "Δ", "Theta" to "Θ", "Lambda" to "Λ",
    "Xi" to "Ξ", "Pi" to "Π", "Sigma" to "Σ", "Phi" to "Φ", "Psi" to "Ψ", "Omega" to "Ω",
    "infty" to "∞", "times" to "×", "cdot" to "·", "pm" to "±", "mp" to "∓", "div" to "÷",
    "approx" to "≈", "neq" to "≠", "ne" to "≠", "leq" to "≤", "le" to "≤", "geq" to "≥", "ge" to "≥",
    "equiv" to "≡", "sim" to "∼", "propto" to "∝", "to" to "→", "rightarrow" to "→", "leftarrow" to "←",
    "Rightarrow" to "⇒", "Leftarrow" to "⇐", "leftrightarrow" to "↔", "Leftrightarrow" to "⇔",
    "sum" to "∑", "prod" to "∏", "int" to "∫", "partial" to "∂", "nabla" to "∇", "in" to "∈",
    "notin" to "∉", "subset" to "⊂", "subseteq" to "⊆", "cup" to "∪", "cap" to "∩", "forall" to "∀",
    "exists" to "∃", "emptyset" to "∅", "ldots" to "…", "cdots" to "…", "dots" to "…", "degree" to "°",
    "circ" to "°", "angle" to "∠", "perp" to "⊥", "parallel" to "∥", "ell" to "ℓ", "hbar" to "ħ",
    "prime" to "′", "mathbb" to "", "quad" to " ", "qquad" to " ",
)
private val SPACING = setOf(',', ';', ':', '!', ' ', '>')
private val WRAPPERS = setOf(
    "text", "mathrm", "mathbf", "mathit", "mathcal", "mathbb", "operatorname", "textbf", "textit", "boldsymbol",
)
private val DROPPED = setOf("left", "right", "big", "Big", "bigg", "Bigg", "displaystyle", "limits")

private val SUPERSCRIPT: Map<Char, Char> = mapOf(
    '0' to '⁰', '1' to '¹', '2' to '²', '3' to '³', '4' to '⁴', '5' to '⁵', '6' to '⁶', '7' to '⁷',
    '8' to '⁸', '9' to '⁹', '+' to '⁺', '-' to '⁻', '−' to '⁻', '=' to '⁼', '(' to '⁽', ')' to '⁾',
    'n' to 'ⁿ', 'i' to 'ⁱ',
)
private val SUBSCRIPT: Map<Char, Char> = mapOf(
    '0' to '₀', '1' to '₁', '2' to '₂', '3' to '₃', '4' to '₄', '5' to '₅', '6' to '₆', '7' to '₇',
    '8' to '₈', '9' to '₉', '+' to '₊', '-' to '₋', '−' to '₋', '=' to '₌', '(' to '₍', ')' to '₎',
    'a' to 'ₐ', 'e' to 'ₑ', 'o' to 'ₒ', 'x' to 'ₓ', 'i' to 'ᵢ', 'j' to 'ⱼ', 'k' to 'ₖ', 'n' to 'ₙ', 'm' to 'ₘ',
)

private const val MAX_DEPTH = 24
private const val MAX_MATH_CHARS = 2000

/** The balanced `{...}` group starting at [at] (a `{`): inner text and the index after it. */
private fun group(tex: String, at: Int): Pair<String, Int>? {
    var depth = 0
    var index = at
    while (index < tex.length) {
        val char = tex[index]
        if (char == '\\') {
            index += 2
            continue
        }
        if (char == '{') {
            depth += 1
        } else if (char == '}') {
            depth -= 1
            if (depth == 0) return tex.substring(at + 1, index) to index + 1
        }
        index += 1
    }
    return null
}

private val COMMAND_ARG = Regex("""^\\([A-Za-z]+|.)""")
private val COMMAND_NAME = Regex("""^\\([A-Za-z]+)""")

/** One argument: a `{group}`, a `\command`, or a single character. */
private fun argument(tex: String, at: Int): Pair<String, Int>? {
    var index = at
    while (index < tex.length && tex[index] == ' ') index += 1
    if (index >= tex.length) return null
    if (tex[index] == '{') return group(tex, index)
    if (tex[index] == '\\') {
        val match = COMMAND_ARG.find(tex.substring(index)) ?: return null
        return match.value to index + match.value.length
    }
    return tex[index].toString() to index + 1
}

private val SIMPLE = Regex("""^[\p{L}\p{N}.·°′]+$""")
private val ROOTED = Regex("""^[√∛∜]\(?[^()]*\)?$""")
private val LETTER_OR_DIGITS = Regex("""^(\p{L}|\d+)$""")
private val SCRIPT_ATOM = Regex("""^(\p{L}|\d+|∞)$""")

private fun isSelfContained(text: String) =
    SIMPLE.matches(text) || (ROOTED.matches(text) && (text.length == 2 || text.endsWith(")")))

private fun paren(text: String) = if (isSelfContained(text)) text else "($text)"
private fun rootBody(text: String) = if (LETTER_OR_DIGITS.matches(text)) text else "($text)"

private fun script(text: String, table: Map<Char, Char>, mark: String): String {
    if (text.isNotEmpty() && text.all { table.containsKey(it) }) {
        return text.map { table.getValue(it) }.joinToString("")
    }
    return if (SCRIPT_ATOM.matches(text)) "$mark$text" else "$mark($text)"
}

private fun convert(tex: String, depth: Int): String {
    if (depth > MAX_DEPTH) return tex
    val out = StringBuilder()
    var index = 0
    while (index < tex.length) {
        val char = tex[index]
        if (char == '\\') {
            val match = COMMAND_NAME.find(tex.substring(index))
            if (match == null) {
                val next = if (index + 1 < tex.length) tex[index + 1] else null
                index += 2
                when {
                    next == null -> Unit
                    next == '\\' -> out.append(' ')
                    next !in SPACING -> out.append(next)
                    next == ',' || next == ';' || next == ':' || next == ' ' -> out.append(' ')
                }
                continue
            }
            val name = match.groupValues[1]
            index += match.value.length
            if (name == "frac" || name == "dfrac" || name == "tfrac") {
                val top = argument(tex, index)
                val bottom = top?.let { argument(tex, it.second) }
                if (top != null && bottom != null) {
                    out.append(paren(convert(top.first, depth + 1))).append('/')
                        .append(paren(convert(bottom.first, depth + 1)))
                    index = bottom.second
                    continue
                }
            } else if (name == "sqrt") {
                var root: String? = null
                if (index < tex.length && tex[index] == '[') {
                    val close = tex.indexOf(']', index)
                    if (close > 0) {
                        root = tex.substring(index + 1, close)
                        index = close + 1
                    }
                }
                val body = argument(tex, index)
                if (body != null) {
                    val inner = convert(body.first, depth + 1)
                    val prefix = when (root) {
                        null -> "√"
                        "3" -> "∛"
                        "4" -> "∜"
                        else -> script(root, SUPERSCRIPT, "^") + "√"
                    }
                    out.append(prefix).append(rootBody(inner))
                    index = body.second
                    continue
                }
            } else if (name in WRAPPERS) {
                val body = argument(tex, index)
                if (body != null) {
                    out.append(convert(body.first, depth + 1))
                    index = body.second
                    continue
                }
            } else if (name in DROPPED) {
                if (index < tex.length && tex[index] == '.') index += 1
                continue
            } else if (name in SYMBOLS) {
                out.append(SYMBOLS.getValue(name))
                continue
            }
            // An unknown command (`\sin`, `\log`): its name, as text.
            out.append(name)
            continue
        }
        if (char == '^' || char == '_') {
            val body = argument(tex, index + 1)
            if (body != null) {
                val inner = convert(body.first, depth + 1)
                out.append(if (char == '^') script(inner, SUPERSCRIPT, "^") else script(inner, SUBSCRIPT, "_"))
                index = body.second
                continue
            }
        }
        if (char == '{' || char == '}') {
            index += 1
            continue
        }
        if (char == '~') {
            out.append(' ')
            index += 1
            continue
        }
        out.append(char)
        index += 1
    }
    return out.toString()
}

private val BLANKS = Regex("""[ \t]+""")

/** Readable text for one TeX math expression. */
fun texToText(tex: String): String {
    if (tex.length > MAX_MATH_CHARS) return tex
    return convert(tex, 0).replace(BLANKS, " ").trim()
}

// `$$…$$`, `\[…\]`, `\(…\)` and `$…$`. A single `$` only opens math when the
// next character is not a space and its closing `$` is not followed by a
// digit, so "costs $5 or $6" stays as written. The inline body is bounded and
// takes runs possessively: java.util.regex recurses once per loop iteration.
private val MATH = Regex(
    """\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\\\(([\s\S]+?)\\\)|""" +
        """(?<![\\$])\$(?![\s$])((?:[^$\\\n]++|\\.){1,1000}?)(?<![\s\\])\$(?![\d$])""",
)

/** Chat text with its TeX math spans written as plain text. */
fun chatTextWithMath(text: String): String {
    if (!text.contains('$') && !text.contains('\\')) return text
    return MATH.replace(text) { result ->
        val groups = result.groups
        val display = groups[1]?.value
        val bracket = groups[2]?.value
        val tex = display ?: bracket ?: groups[3]?.value ?: groups[4]?.value
        if (tex == null || tex.isBlank()) return@replace result.value
        val readable = texToText(tex)
        if (display != null || bracket != null) " $readable " else readable
    }
}
