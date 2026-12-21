/**
 * Chat models write math as TeX (`$\pi$`, `\(x^2\)`, `$$\frac{a}{b}$$`). The
 * chat shows plain text, so simple TeX is turned into readable text here
 * (`π`, `x²`, `a/b`). Only text inside math delimiters is touched, and
 * nothing is ever interpreted as markup.
 */

const SYMBOLS: Record<string, string> = {
  alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ε", varepsilon: "ε", zeta: "ζ", eta: "η",
  theta: "θ", vartheta: "ϑ", iota: "ι", kappa: "κ", lambda: "λ", mu: "μ", nu: "ν", xi: "ξ", pi: "π",
  varpi: "ϖ", rho: "ρ", sigma: "σ", tau: "τ", upsilon: "υ", phi: "φ", varphi: "φ", chi: "χ", psi: "ψ",
  omega: "ω", Gamma: "Γ", Delta: "Δ", Theta: "Θ", Lambda: "Λ", Xi: "Ξ", Pi: "Π", Sigma: "Σ",
  Phi: "Φ", Psi: "Ψ", Omega: "Ω", infty: "∞", times: "×", cdot: "·", pm: "±", mp: "∓", div: "÷",
  approx: "≈", neq: "≠", ne: "≠", leq: "≤", le: "≤", geq: "≥", ge: "≥", equiv: "≡", sim: "∼",
  propto: "∝", to: "→", rightarrow: "→", leftarrow: "←", Rightarrow: "⇒", Leftarrow: "⇐",
  leftrightarrow: "↔", Leftrightarrow: "⇔", sum: "∑", prod: "∏", int: "∫", partial: "∂", nabla: "∇",
  in: "∈", notin: "∉", subset: "⊂", subseteq: "⊆", cup: "∪", cap: "∩", forall: "∀", exists: "∃",
  emptyset: "∅", ldots: "…", cdots: "…", dots: "…", degree: "°", circ: "°", angle: "∠", perp: "⊥",
  parallel: "∥", ell: "ℓ", hbar: "ħ", prime: "′", mathbb: "", quad: " ", qquad: " ",
};
const SPACING = new Set([",", ";", ":", "!", " ", ">"]);
const WRAPPERS = new Set(["text", "mathrm", "mathbf", "mathit", "mathcal", "mathbb", "operatorname", "textbf", "textit", "boldsymbol"]);
const DROPPED = new Set(["left", "right", "big", "Big", "bigg", "Bigg", "displaystyle", "limits"]);

const SUPERSCRIPT: Record<string, string> = {
  "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹",
  "+": "⁺", "-": "⁻", "−": "⁻", "=": "⁼", "(": "⁽", ")": "⁾", n: "ⁿ", i: "ⁱ",
};
const SUBSCRIPT: Record<string, string> = {
  "0": "₀", "1": "₁", "2": "₂", "3": "₃", "4": "₄", "5": "₅", "6": "₆", "7": "₇", "8": "₈", "9": "₉",
  "+": "₊", "-": "₋", "−": "₋", "=": "₌", "(": "₍", ")": "₎", a: "ₐ", e: "ₑ", o: "ₒ", x: "ₓ",
  i: "ᵢ", j: "ⱼ", k: "ₖ", n: "ₙ", m: "ₘ",
};

const MAX_DEPTH = 24;
const MAX_MATH_CHARS = 2000;

/** The balanced `{...}` group starting at `at` (a `{`): [inner, index after]. */
function group(tex: string, at: number): [string, number] | null {
  let depth = 0;
  for (let index = at; index < tex.length; index += 1) {
    const char = tex[index];
    if (char === "\\") { index += 1; continue; }
    if (char === "{") depth += 1;
    else if (char === "}") {
      depth -= 1;
      if (depth === 0) return [tex.slice(at + 1, index), index + 1];
    }
  }
  return null;
}

/** One argument: a `{group}`, a `\command`, or a single character. */
function argument(tex: string, at: number): [string, number] | null {
  let index = at;
  while (tex[index] === " ") index += 1;
  if (index >= tex.length) return null;
  if (tex[index] === "{") return group(tex, index);
  if (tex[index] === "\\") {
    const match = /^\\([A-Za-z]+|.)/.exec(tex.slice(index));
    return match ? [match[0], index + match[0].length] : null;
  }
  return [tex[index], index + 1];
}

const isSimple = (text: string) => /^[\p{L}\p{N}.·°′]+$/u.test(text);
const isSelfContained = (text: string) => isSimple(text) || /^[√∛∜]\(?[^()]*\)?$/u.test(text) && (text.length === 2 || text.endsWith(")"));
const paren = (text: string) => (isSelfContained(text) ? text : `(${text})`);
const rootBody = (text: string) => (/^(\p{L}|\d+)$/u.test(text) ? text : `(${text})`);

function script(text: string, table: Record<string, string>, mark: string): string {
  const chars = [...text];
  if (chars.length > 0 && chars.every((char) => table[char] !== undefined)) {
    return chars.map((char) => table[char]).join("");
  }
  return /^(\p{L}|\d+|∞)$/u.test(text) ? `${mark}${text}` : `${mark}(${text})`;
}

function convert(tex: string, depth: number): string {
  if (depth > MAX_DEPTH) return tex;
  let out = "";
  let index = 0;
  while (index < tex.length) {
    const char = tex[index];
    if (char === "\\") {
      const match = /^\\([A-Za-z]+)/.exec(tex.slice(index));
      if (!match) {
        const next = tex[index + 1] ?? "";
        index += 2;
        if (next === "\\") out += " ";
        else if (!SPACING.has(next)) out += next;
        else out += next === "," || next === ";" || next === ":" || next === " " ? " " : "";
        continue;
      }
      const name = match[1];
      index += match[0].length;
      if (name === "frac" || name === "dfrac" || name === "tfrac") {
        const top = argument(tex, index);
        const bottom = top && argument(tex, top[1]);
        if (top && bottom) {
          out += `${paren(convert(top[0], depth + 1))}/${paren(convert(bottom[0], depth + 1))}`;
          index = bottom[1];
          continue;
        }
      } else if (name === "sqrt") {
        let root: string | null = null;
        if (tex[index] === "[") {
          const close = tex.indexOf("]", index);
          if (close > 0) { root = tex.slice(index + 1, close); index = close + 1; }
        }
        const body = argument(tex, index);
        if (body) {
          const inner = convert(body[0], depth + 1);
          const prefix = root === null ? "√" : root === "3" ? "∛" : root === "4" ? "∜" : `${script(root, SUPERSCRIPT, "^")}√`;
          out += `${prefix}${rootBody(inner)}`;
          index = body[1];
          continue;
        }
      } else if (WRAPPERS.has(name)) {
        const body = argument(tex, index);
        if (body) { out += convert(body[0], depth + 1); index = body[1]; continue; }
      } else if (DROPPED.has(name)) {
        if (tex[index] === "." ) index += 1;
        continue;
      } else if (name in SYMBOLS) {
        out += SYMBOLS[name];
        continue;
      }
      // An unknown command (`\sin`, `\log`): its name, as text.
      out += name;
      continue;
    }
    if (char === "^" || char === "_") {
      const body = argument(tex, index + 1);
      if (body) {
        const inner = convert(body[0], depth + 1);
        out += char === "^" ? script(inner, SUPERSCRIPT, "^") : script(inner, SUBSCRIPT, "_");
        index = body[1];
        continue;
      }
    }
    if (char === "{" || char === "}") { index += 1; continue; }
    if (char === "~") { out += " "; index += 1; continue; }
    out += char;
    index += 1;
  }
  return out;
}

/** Readable text for one TeX math expression. */
export function texToText(tex: string): string {
  if (tex.length > MAX_MATH_CHARS) return tex;
  return convert(tex, 0).replace(/[ \t]+/g, " ").trim();
}

// `$$…$$`, `\[…\]`, `\(…\)` and `$…$`. A single `$` only opens math when the
// next character is not a space and its closing `$` is not followed by a
// digit, so "costs $5 or $6" stays as written.
const MATH = /\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\\\(([\s\S]+?)\\\)|(?<![\\$])\$(?![\s$])((?:\\.|[^$\\\n])+?)(?<![\s\\])\$(?![\d$])/g;

/** Chat text with its TeX math spans written as plain text. */
export function chatTextWithMath(text: string): string {
  if (!text.includes("$") && !text.includes("\\")) return text;
  return text.replace(MATH, (whole, display, bracket, paren, inline) => {
    const tex = display ?? bracket ?? paren ?? inline;
    if (typeof tex !== "string" || tex.trim() === "") return whole;
    const readable = texToText(tex);
    return display !== undefined || bracket !== undefined ? ` ${readable} ` : readable;
  });
}
