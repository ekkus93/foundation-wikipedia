// QA-001: accessibility checks of the desktop stylesheet, in both themes.
//
// - WCAG 2.2 contrast: text 4.5:1 against the backgrounds it is drawn on;
//   focus rings 3:1 against the page (non-text contrast, 1.4.11).
// - Every rule that recolours something for the Dark theme also applies to
//   the System theme on a dark desktop (the two must not drift apart).
// - Motion: every animation runs only without `prefers-reduced-motion`,
//   and a reduced-motion rule turns transitions and smooth scrolling off.
//
// `node scripts/check-accessibility.mjs [styles.css]` exits non-zero with
// one line per problem.

import { readFileSync } from "node:fs";

/** Top-level rules as { media, selector, body }, comments removed. */
export function parseRules(css) {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const rules = [];
  const read = (source, media) => {
    let i = 0;
    while (i < source.length) {
      const open = source.indexOf("{", i);
      if (open < 0) break;
      const head = source.slice(i, open).trim();
      let depth = 1;
      let j = open + 1;
      while (j < source.length && depth > 0) {
        if (source[j] === "{") depth += 1;
        if (source[j] === "}") depth -= 1;
        j += 1;
      }
      const body = source.slice(open + 1, j - 1);
      if (head.startsWith("@media")) read(body, head);
      else if (!head.startsWith("@keyframes")) rules.push({ media: media ?? "", selector: head, body: body.trim() });
      i = j;
    }
  };
  read(text, null);
  return rules;
}

function declarations(body) {
  const out = {};
  for (const part of body.split(";")) {
    const colon = part.indexOf(":");
    if (colon > 0) out[part.slice(0, colon).trim()] = part.slice(colon + 1).trim();
  }
  return out;
}

function luminance(hex) {
  let h = hex.replace("#", "");
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  const [r, g, b] = [0, 2, 4].map((n) => parseInt(h.slice(n, n + 2), 16) / 255)
    .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

const NAMED = { white: "#ffffff", black: "#000000" };

/** The theme tokens: light from `:root`, dark from the Dark theme rule. */
export function themes(rules) {
  const tokens = (rule) => Object.fromEntries(
    Object.entries(declarations(rule.body)).filter(([k]) => k.startsWith("--")),
  );
  const light = Object.assign({}, ...rules.filter((r) => r.selector === ":root" && !r.media).map(tokens));
  const darkRule = rules.find((r) => r.selector === ':root[data-theme="dark"]' && !r.media);
  const systemRule = rules.find((r) => r.selector === ':root[data-theme="system"]'
    && r.media.includes("prefers-color-scheme: dark"));
  return { light, dark: { ...light, ...tokens(darkRule) }, systemDark: systemRule ? tokens(systemRule) : {} };
}

function resolve(value, theme) {
  const v = value.trim();
  const named = NAMED[v];
  if (named) return named;
  const variable = v.match(/^var\((--[\w-]+)\)$/);
  if (variable) return theme[variable[1]];
  return /^#[0-9a-f]{3}([0-9a-f]{3})?$/i.test(v) ? v : undefined;
}

/** Text drawn on a background: [what, text, background, minimum]. */
function pairs(t) {
  const surfaces = [["page", t["--reader-bg"]], ["surface", t["--reader-surface"]]];
  const out = [];
  for (const [where, bg] of surfaces) {
    out.push([`text on ${where}`, t["--reader-text"], bg, 4.5]);
    out.push([`muted text on ${where}`, t["--reader-muted"], bg, 4.5]);
    out.push([`link on ${where}`, t["--reader-link"], bg, 4.5]);
  }
  // The selected Settings page in the rail: page colour on the link colour.
  out.push(["selected rail page", t["--reader-bg"], t["--reader-link"], 4.5]);
  return out;
}

/** Fixed colours that do not change with the theme. */
const FIXED = [
  ["action button label", "#ffffff", "#4b3a8b", 4.5],
  ["action menu item", "#2a2156", "#ede6ff", 4.5],
  ["action menu item, hovered", "#2a2156", "#dcd0ff", 4.5],
  ["notice", "#202122", "#f1ebff", 4.5],
];

/** Error and warning text colours, by theme. */
const ERRORS = { light: "#b32424", dark: "#fd7865" };

export function check(css) {
  const rules = parseRules(css);
  const problems = [];
  const { light, dark, systemDark } = themes(rules);

  for (const [name, value] of Object.entries(dark)) {
    if (name in systemDark && systemDark[name] !== value) {
      problems.push(`System dark sets ${name} to ${systemDark[name]}, Dark sets ${value}`);
    }
  }
  for (const name of Object.keys(dark)) {
    if (!(name in systemDark) && dark[name] !== light[name]) {
      problems.push(`System dark does not set ${name}`);
    }
  }

  for (const [themeName, theme] of [["light", light], ["dark", dark]]) {
    for (const [what, fg, bg, min] of pairs(theme)) {
      const ratio = contrast(fg, bg);
      if (ratio < min) problems.push(`${themeName}: ${what} ${fg} on ${bg} is ${ratio.toFixed(2)}:1, under ${min}:1`);
    }
    for (const bg of [theme["--reader-bg"], theme["--reader-surface"]]) {
      const ratio = contrast(ERRORS[themeName], bg);
      if (ratio < 4.5) problems.push(`${themeName}: error text ${ERRORS[themeName]} on ${bg} is ${ratio.toFixed(2)}:1`);
    }
  }
  for (const [what, fg, bg, min] of FIXED) {
    const ratio = contrast(fg, bg);
    if (ratio < min) problems.push(`${what} ${fg} on ${bg} is ${ratio.toFixed(2)}:1, under ${min}:1`);
  }

  // Focus rings: visible against the page in both themes.
  for (const rule of rules) {
    if (!rule.selector.includes(":focus")) continue;
    const outline = declarations(rule.body).outline;
    if (!outline) continue;
    if (/\bnone\b|\b0\b/.test(outline) && !/solid/.test(outline)) {
      problems.push(`${rule.selector}: focus outline removed`);
      continue;
    }
    const color = outline.split(/\s+(?![^(]*\))/).find((part) => resolve(part, light));
    if (!color) {
      problems.push(`${rule.selector}: focus outline colour not understood (${outline})`);
      continue;
    }
    for (const [themeName, theme] of [["light", light], ["dark", dark]]) {
      const ring = resolve(color, theme);
      const ratio = contrast(ring, theme["--reader-bg"]);
      if (ratio < 3) {
        problems.push(`${themeName}: focus ring of ${rule.selector} (${ring}) on the page is ${ratio.toFixed(2)}:1, under 3:1`);
      }
    }
  }

  // A colour set for the Dark theme also applies to System on a dark desktop.
  const darkOnly = rules.filter((r) => !r.media && r.selector.startsWith(':root[data-theme="dark"] '));
  for (const rule of darkOnly) {
    const target = rule.selector.slice(':root[data-theme="dark"] '.length);
    const twin = rules.find((r) => r.media.includes("prefers-color-scheme: dark")
      && r.selector === `:root[data-theme="system"] ${target}`);
    if (!twin) problems.push(`${target}: recoloured for Dark but not for System on a dark desktop`);
    else if (twin.body !== rule.body) problems.push(`${target}: Dark and System-dark rules differ`);
  }

  // Text fields: their edge is what shows where to type (1.4.11, 3:1).
  for (const rule of rules) {
    if (!/\b(input|textarea|select)\b/.test(rule.selector) || rule.selector.includes(":")) continue;
    const decl = declarations(rule.body);
    const edge = decl["border-color"] ?? decl.border;
    const color = edge?.split(/\s+(?![^(]*\))/).find((part) => resolve(part, light));
    if (!color) continue;
    for (const [themeName, theme] of [["light", light], ["dark", dark]]) {
      const ratio = contrast(resolve(color, theme), theme["--reader-bg"]);
      if (ratio < 3) problems.push(`${themeName}: field border of ${rule.selector} is ${ratio.toFixed(2)}:1, under 3:1`);
    }
  }

  // A button without its own background sits on whatever holds it, which may
  // not follow the theme: it has to say what colour its label is.
  const selectors = (rule) => rule.selector.split(",").map((part) => part.trim());
  for (const rule of rules) {
    if (!/^(transparent|none)$/.test(declarations(rule.body).background ?? "")) continue;
    for (const selector of selectors(rule)) {
      if (!/(button|-back)\b[^ ]*$/.test(selector)) continue;
      const coloured = rules.some((other) => selectors(other).includes(selector) && declarations(other.body).color);
      if (!coloured) problems.push(`${selector}: transparent button without a text colour`);
    }
  }

  // Motion.
  for (const rule of rules) {
    const decl = declarations(rule.body);
    if ((decl.animation || decl["animation-name"]) && !rule.media.includes("prefers-reduced-motion: no-preference")) {
      problems.push(`${rule.selector}: animation not limited to prefers-reduced-motion: no-preference`);
    }
  }
  const reduce = rules.find((r) => r.media.includes("prefers-reduced-motion: reduce"));
  if (!reduce || !/transition:\s*none/.test(reduce.body) || !/scroll-behavior:\s*auto/.test(reduce.body)) {
    problems.push("no prefers-reduced-motion: reduce rule turning transitions and smooth scrolling off");
  }
  return problems;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const path = process.argv[2] ?? new URL("../src/styles.css", import.meta.url);
  const problems = check(readFileSync(path, "utf8"));
  for (const problem of problems) console.error(problem);
  if (problems.length) process.exit(1);
  console.log("Stylesheet accessibility checks passed (contrast, focus rings, dark parity, motion)");
}
