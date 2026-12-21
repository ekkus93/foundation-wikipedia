// REM-016.3: keyboard focus is never dropped to the page when the focused
// control is removed or disabled, and confirmations take and give it back.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { rescueTarget } from "../src/focus.ts";

const src = (name) => readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
const el = (extra = {}) => ({ isConnected: true, disabled: false, ...extra });
const body = el();
const home = el();

test("focus lost with its control goes to the surrounding view", () => {
  for (const last of [el({ isConnected: false }), el({ disabled: true })]) {
    assert.equal(rescueTarget({ last, active: body, body, home, parked: false }), home);
  }
  // WebKit may leave a disabled control as the active element.
  const disabled = el({ disabled: true });
  assert.equal(rescueTarget({ last: disabled, active: disabled, body, home, parked: false }), home);
});

test("focus returns to a control once it is enabled again", () => {
  const last = el();
  assert.equal(rescueTarget({ last, active: home, body, home, parked: true }), last);
});

test("focus the user moved or a live control holds is left alone", () => {
  const last = el();
  assert.equal(rescueTarget({ last, active: last, body, home, parked: false }), null);
  assert.equal(rescueTarget({ last, active: body, body, home, parked: false }), null);
  assert.equal(rescueTarget({ last, active: home, body, home, parked: false }), null);
  assert.equal(rescueTarget({ last: null, active: body, body, home, parked: false }), null);
});

test("the views that replace or disable controls keep focus", () => {
  const app = src("App.tsx");
  assert.match(app, /className="settings-view"[^>]*ref=\{keepFocus\}/);
  assert.match(app, /className="builder-view"[^>]*ref=\{keepFocus\}/);
  assert.match(app, /role="tabpanel"[^>]*ref=\{keepFocus\}/);
  for (const name of ["ImageViewer.tsx", "OfflineArticlePanel.tsx", "ReaderChatHistory.tsx"]) {
    assert.match(src(name), /keepFocus\(/, name);
  }
});

test("a confirmation focuses its safe choice and Cancel gives focus back", () => {
  const packs = src("OfflinePacksSettings.tsx");
  assert.match(packs, /autoFocus onClick=\{\(\) => \{ setConfirmRemove\(null\); setReturnTo\(pack\.digest\)/);
  assert.match(packs, /autoFocus=\{returnTo === pack\.digest\}/);
  assert.match(packs, /autoFocus onClick=\{\(\) => \{ setConfirmLegacy\(false\)/);
  assert.match(src("App.tsx"), /autoFocus onClick=\{\(\) => setConfirmClearHistory\(false\)\}/);
  assert.match(src("App.tsx"), /autoFocus onClick=\{\(\) => setConfirmClearReading\(false\)\}/);
  assert.match(src("HostedAiSettings.tsx"), /autoFocus onClick=\{\(\) => setConfirmDelete\(null\)\}/);
  assert.match(src("ReaderChatHistory.tsx"), /autoFocus[^>]*onClick=\{\(\) => setConfirmDelete\(null\)\}/);
  // An import, download or chat review that appears is announced by focusing it.
  assert.equal(packs.match(/role="dialog"[^>]*ref=\{focusOnMount\}/g)?.length, 2);
  assert.match(src("ArticleChat.tsx"), /aria-label="Request review"[^>]*ref=\{focusOnMount\}/);
});

test("the chat takes focus when opened and closes with Escape", () => {
  const app = src("App.tsx");
  assert.match(app, /querySelector<HTMLElement>\("\.reader-chat-history"\)\?\.focus\(\)/);
  const chat = src("ReaderChatHistory.tsx");
  assert.match(chat, /tabIndex=\{-1\}/);
  assert.match(chat, /event\.key === "Escape"[^\n]*onClose\(\)/);
});

test("the player keeps Tab inside and gives focus back", () => {
  const player = src("AvPlayer.tsx");
  assert.match(player, /trapTab\(/);
  assert.match(player, /opener\.focus\(\)/);
});

test("Escape cancels the link and playback confirmations", () => {
  const reader = src("OnlineReader.tsx");
  assert.match(reader, /role="alertdialog" aria-label="Open link in your browser"\s+onKeyDown=\{\(event\) => \{ if \(event\.key === "Escape"\) setExternalLink\(null\)/);
  assert.match(reader, /role="alertdialog" aria-label="Connect to Wikimedia to play this"\s+onKeyDown=\{\(event\) => \{ if \(event\.key === "Escape"\) setAv\(null\)/);
});
