// REM-016.3: the Pack Builder tab lists work from the keyboard as tabs do:
// one tab stop, arrows and Home/End choose, and each tab names its panel.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { tabKeyTarget } from "../src/tabKeys.ts";

const NAMES = ["Basics", "Content", "Advanced"];

test("arrows wrap around and Home and End jump", () => {
  assert.equal(tabKeyTarget(NAMES, "Basics", "ArrowRight"), "Content");
  assert.equal(tabKeyTarget(NAMES, "Advanced", "ArrowRight"), "Basics");
  assert.equal(tabKeyTarget(NAMES, "Basics", "ArrowLeft"), "Advanced");
  assert.equal(tabKeyTarget(NAMES, "Content", "Home"), "Basics");
  assert.equal(tabKeyTarget(NAMES, "Content", "End"), "Advanced");
  assert.equal(tabKeyTarget(NAMES, "Content", "Enter"), null);
});

test("both Pack Builder tab lists use one tab stop and point at their panel", () => {
  const builder = readFileSync(new URL("../src/PackBuilder.tsx", import.meta.url), "utf8");
  assert.equal(builder.match(/<TabList\b/g)?.length, 2);
  assert.doesNotMatch(builder, /role="tab"[\s>]/);
  assert.equal(builder.match(/role="tabpanel"[^>]*aria-labelledby=/g)?.length, 4);
  const list = readFileSync(new URL("../src/TabList.tsx", import.meta.url), "utf8");
  for (const part of [/role="tab"/, /tabIndex=\{selected === name \? 0 : -1\}/, /aria-controls=/, /tabKeyTarget\(/]) {
    assert.match(list, part);
  }
});
