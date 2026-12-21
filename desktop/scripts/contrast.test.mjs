// REM-016.3: WCAG 2.x contrast of the desktop colours, read from the real
// styles.css (so a changed colour is re-checked), plus reduced motion.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");

function rgb(hex) {
  let h = hex.replace("#", "");
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
}
function luminance(hex) {
  const [r, g, b] = rgb(hex).map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

/** The --reader-* variables declared in the first rule whose selector contains `selector`. */
function vars(selector) {
  const at = css.indexOf(selector);
  assert.notEqual(at, -1, `no rule ${selector}`);
  const rule = css.slice(at, css.indexOf("}", at));
  return Object.fromEntries([...rule.matchAll(/--reader-([a-z]+):\s*(#[0-9a-fA-F]{3,6})/g)].map((m) => [m[1], m[2]]));
}
/** The colour of `property` in the first rule for exactly `selector` that sets it. */
function declared(selector, property) {
  let from = 0;
  for (;;) {
    const at = css.indexOf(`\n${selector} {`, from);
    assert.notEqual(at, -1, `no ${property} in ${selector}`);
    const rule = css.slice(at, css.indexOf("}", at));
    const m = rule.match(new RegExp(`(?:^|[ ;{])${property}:\\s*(#[0-9a-fA-F]{3,6})`));
    if (m) return m[1];
    from = at + 1;
  }
}

const themes = {
  light: vars(":root { --reader-text"),
  dark: vars(':root[data-theme="dark"]'),
};

test("system dark theme repeats the explicit dark palette", () => {
  const at = css.indexOf('@media (prefers-color-scheme: dark) { :root[data-theme="system"] {');
  const rule = css.slice(at, css.indexOf("} }", at));
  const system = Object.fromEntries([...rule.matchAll(/--reader-([a-z]+):\s*(#[0-9a-fA-F]{3,6})/g)].map((m) => [m[1], m[2]]));
  assert.deepEqual(system, themes.dark);
});

for (const [name, t] of Object.entries(themes)) {
  test(`${name} theme text meets 4.5:1`, () => {
    for (const fg of ["text", "muted", "link"]) {
      for (const bg of ["bg", "surface"]) {
        const r = contrast(t[fg], t[bg]);
        assert.ok(r >= 4.5, `${name} ${fg} on ${bg} is ${r.toFixed(2)}`);
      }
    }
    // Hovered settings buttons use the border colour as their background.
    const hover = contrast(t.text, t.border);
    assert.ok(hover >= 4.5, `${name} text on hover ${hover.toFixed(2)}`);
  });
  test(`${name} control borders (search box, settings buttons) meet 3:1`, () => {
    // These borders use --reader-muted.
    assert.ok(contrast(t.muted, t.bg) >= 3);
    assert.ok(contrast(t.muted, t.surface) >= 3);
  });
}

test("fixed-colour components meet their contrast", () => {
  const pairs = [
    ["floating button icon", "", "#fff", declared(".fab", "background"), 4.5],
    ["speed dial", "", declared(".speed-dial button", "color"), declared(".speed-dial button", "background"), 4.5],
    ["speed dial hover", "", declared(".speed-dial button", "color"), declared(".speed-dial button:hover", "background"), 4.5],
    ["notice", "", declared(".notice", "color"), declared(".notice", "background"), 4.5],
    ["AI settings button text", "", "#fff", declared(".ai-local-settings button", "background"), 4.5],
  ];
  for (const [what, , fg, bg, min] of pairs) {
    const r = contrast(fg, bg);
    assert.ok(r >= min, `${what} is ${r.toFixed(2)}`);
  }
});

test("internet-use warning text meets 4.5:1 in light and dark", () => {
  const light = declared(".article-chat-internet", "color");
  const dark = declared(':root[data-theme="dark"] .article-chat-internet', "color");
  const offlineLight = declared(".offline-article .offline-error", "color");
  const offlineDark = declared(':root[data-theme="dark"] .offline-article .offline-error', "color");
  for (const [fg, t] of [[light, themes.light], [offlineLight, themes.light], [dark, themes.dark], [offlineDark, themes.dark]]) {
    for (const bg of ["bg", "surface"]) {
      const r = contrast(fg, t[bg]);
      assert.ok(r >= 4.5, `${fg} on ${t[bg]} is ${r.toFixed(2)}`);
    }
  }
});

test("animations and smooth scrolling honour reduced motion", () => {
  assert.match(css, /@media \(prefers-reduced-motion: reduce\) \{[^}]*scroll-behavior: auto !important[^}]*transition: none !important/);
  // Every keyframe animation is declared only for "no-preference".
  for (const m of css.matchAll(/^.*\banimation:.*$/gm)) {
    assert.match(m[0], /prefers-reduced-motion: no-preference/, `unguarded animation: ${m[0]}`);
  }
});
