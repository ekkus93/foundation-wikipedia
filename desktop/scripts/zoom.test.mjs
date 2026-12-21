// REM-016.3: the window's text can be enlarged (WCAG 1.4.4). The app's sizes
// are in pixels and a Tauri window ignores Ctrl +/− unless it is enabled.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const json = (path) => JSON.parse(readFileSync(new URL(`../src-tauri/${path}`, import.meta.url), "utf8"));

test("zoom hotkeys are on, with the one permission they need", () => {
  for (const window of json("tauri.conf.json").app.windows) assert.equal(window.zoomHotkeysEnabled, true);
  assert.ok(json("capabilities/default.json").permissions.includes("core:webview:allow-set-webview-zoom"));
});
