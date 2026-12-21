// QA-001: the stylesheet checker finds what it is meant to find.
import { test } from "node:test";
import assert from "node:assert/strict";
import { check, contrast } from "./check-accessibility.mjs";

const BASE = `
:root { --reader-text: #202122; --reader-bg: #fff; --reader-surface: #f8f9fa; --reader-border: #eaecf0; --reader-muted: #54595d; --reader-link: #36c; }
:root[data-theme="dark"] { --reader-text: #f8f9fa; --reader-bg: #202122; --reader-surface: #2d3035; --reader-border: #54595d; --reader-muted: #c8ccd1; --reader-link: #9dbbff; }
@media (prefers-color-scheme: dark) { :root[data-theme="system"] { --reader-text: #f8f9fa; --reader-bg: #202122; --reader-surface: #2d3035; --reader-border: #54595d; --reader-muted: #c8ccd1; --reader-link: #9dbbff; } }
@media (prefers-reduced-motion: reduce) { * { scroll-behavior: auto !important; transition: none !important; } }
`;

test("contrast ratios match WCAG's formula", () => {
  assert.equal(contrast("#000", "#fff").toFixed(1), "21.0");
  assert.equal(contrast("#fff", "#fff"), 1);
  assert.equal(contrast("#767676", "#fff").toFixed(2), "4.54");
});

test("a sound stylesheet passes", () => {
  assert.deepEqual(check(BASE + ".a:focus-visible { outline: 3px solid var(--reader-text); }"), []);
});

test("a focus ring the dark page hides is found", () => {
  const problems = check(BASE + ".a:focus-visible { outline: 3px solid #202122; }");
  assert.equal(problems.length, 1);
  assert.match(problems[0], /^dark: focus ring of \.a:focus-visible/);
});

test("a removed focus outline is found", () => {
  assert.match(check(BASE + ".a:focus { outline: none; }")[0], /focus outline removed/);
});

test("a Dark-only recolouring and drifted theme tokens are found", () => {
  const css = BASE.replace("--reader-muted: #c8ccd1; --reader-link: #9dbbff; } }", "--reader-muted: #c8ccd1; --reader-link: #8ab; } }")
    + ':root[data-theme="dark"] .warn { color: #fd7865; }';
  const problems = check(css);
  assert.ok(problems.some((p) => p.includes("--reader-link")), problems.join("\n"));
  assert.ok(problems.some((p) => p.startsWith(".warn: recoloured for Dark")), problems.join("\n"));
});

test("low-contrast theme text and unguarded animation are found", () => {
  const css = BASE.replace(":root { --reader-text: #202122; --reader-bg: #fff; --reader-surface: #f8f9fa; --reader-border: #eaecf0; --reader-muted: #54595d;",
    ":root { --reader-text: #202122; --reader-bg: #fff; --reader-surface: #f8f9fa; --reader-border: #eaecf0; --reader-muted: #999;")
    + ".pop { animation: pop 1s; }";
  const problems = check(css);
  assert.ok(problems.some((p) => p.startsWith("light: muted text on page")), problems.join("\n"));
  assert.ok(problems.some((p) => p.startsWith(".pop: animation")), problems.join("\n"));
  assert.ok(check(BASE.replace(/@media \(prefers-reduced-motion[^\n]*\n/, "")).some((p) => p.includes("reduced-motion")));
});

test("a field border too faint to see and an uncoloured transparent button are found", () => {
  const css = BASE + ".form input, .form textarea { border: 1px solid var(--reader-border); }"
    + ".notice button { border: 0; background: transparent; }";
  const problems = check(css);
  assert.ok(problems.some((p) => p.startsWith("light: field border")), problems.join("\n"));
  assert.ok(problems.some((p) => p.startsWith(".notice button: transparent button")), problems.join("\n"));
});
