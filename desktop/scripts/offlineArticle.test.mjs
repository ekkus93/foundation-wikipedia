import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  formatBytes,
  offlineActions,
  parseOfflineStatus,
  parseSaveOutcome,
  parseSavedArticles,
  savedMessage,
  savedSummary,
} from "../src/offlineArticle.ts";

const saved = (over = {}) => ({
  project: "enwiki",
  pageId: 251366,
  revisionId: 1383416967,
  title: "Hypotenuse",
  savedAt: 1764633600,
  images: 3,
  totalBytes: 48_200,
  ...over,
});
const status = (over = {}) => ({
  availability: "online",
  label: "Online only",
  description: "This article needs a connection. Save it to read it offline.",
  packRevision: null,
  saved: null,
  packAddsImages: false,
  ...over,
});

test("statuses are read strictly", () => {
  assert.equal(parseOfflineStatus(status()).availability, "online");
  const withCopy = parseOfflineStatus(status({ availability: "saved", label: "Saved offline", saved: saved() }));
  assert.equal(withCopy.saved.title, "Hypotenuse");
  assert.equal(parseOfflineStatus(status({ availability: "pack", packRevision: 7001 })).packRevision, 7001);
  for (const bad of [
    null,
    [],
    status({ availability: "maybe" }),
    status({ label: "" }),
    status({ label: "x".repeat(2000) }),
    status({ saved: saved({ totalBytes: -1 }) }),
    status({ saved: saved({ pageId: 1.5 }) }),
    status({ packRevision: "7001" }),
    status({ packAddsImages: undefined }),
  ]) {
    assert.throws(() => parseOfflineStatus(bad));
  }
  assert.deepEqual(parseSavedArticles([saved()]).map((a) => a.pageId), [251366]);
  assert.throws(() => parseSavedArticles({}));
});

test("sizes read naturally", () => {
  assert.equal(formatBytes(0), "0 bytes");
  assert.equal(formatBytes(1), "1 byte");
  assert.equal(formatBytes(999), "999 bytes");
  assert.equal(formatBytes(4_200), "4.2 KB");
  assert.equal(formatBytes(48_200), "48 KB");
  assert.equal(formatBytes(1_500_000), "1.5 MB");
  assert.equal(formatBytes(3_200_000_000), "3.2 GB");
  assert.equal(savedSummary(parseSavedArticles([saved()])[0]), "48 KB with 3 images · revision 1383416967");
  assert.equal(savedSummary(parseSavedArticles([saved({ images: 1 })])[0]).includes("1 image "), true);
});

test("the panel offers what fits the status", () => {
  const offers = (value, workOffline, source = "online") => offlineActions(parseOfflineStatus(value), workOffline, source);
  const nothingSaved = { save: "Save offline", from: "online", done: false, remove: false, saveBlockedReason: null };
  assert.deepEqual(offers(status(), false), nothingSaved);
  assert.equal(offers(status(), true).saveBlockedReason, "Turn off Work offline to download it.");
  assert.equal(offers(status({ availability: "cached", label: "Cached only" }), false).save, "Save offline");
  const savedCopy = status({ availability: "saved", label: "Saved offline", saved: saved() });
  // A saved copy being read, with no pack: it is updated from Wikipedia.
  assert.deepEqual(offers(savedCopy, false, "pack"),
    { save: "Update saved copy", from: "online", done: false, remove: true, saveBlockedReason: null });
});

test("an article read from an installed pack offers Save, with no connection", () => {
  const pack = (over = {}) => parseOfflineStatus(status({ availability: "pack", label: "In an installed pack", packRevision: 7001, ...over }));
  // Work offline does not block it: the pack's copy is saved.
  for (const workOffline of [false, true]) {
    assert.deepEqual(offlineActions(pack(), workOffline, "pack"),
      { save: "Save offline", from: "pack", done: false, remove: false, saveBlockedReason: null });
    assert.deepEqual(offlineActions(pack({ saved: saved({ revisionId: 7001 }) }), workOffline, "pack"),
      { save: "Saved", from: "pack", done: true, remove: true, saveBlockedReason: null });
    assert.deepEqual(offlineActions(pack({ saved: saved({ revisionId: 6000 }) }), workOffline, "pack"),
      { save: "Update saved copy", from: "pack", done: false, remove: true, saveBlockedReason: null });
    // Images the saved copy lacks have been installed since.
    assert.deepEqual(offlineActions(pack({ saved: saved({ revisionId: 7001 }), packAddsImages: true }), workOffline, "pack"),
      { save: "Update saved copy", from: "pack", done: false, remove: true, saveBlockedReason: null });
  }
  // The same page read online keeps the online save.
  assert.equal(offlineActions(pack(), false, "online").from, "online");
  assert.equal(offlineActions(pack(), false, "online").save, "Save offline");
});

test("the panel saves a pack article through the command that needs no network", () => {
  const source = (name) => readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8");
  const panel = source("OfflineArticlePanel.tsx");
  assert.match(panel, /offlineActions\(status, workOffline, article\.source\)/);
  assert.match(panel, /actions\.from === "pack" \? saveFromPack\(\) : save\(\)/);
  assert.match(panel, /invokeChanging<unknown>\("save_pack_offline_article"/);
  assert.match(source("libraryChanges.ts"), /"save_pack_offline_article"/);
});

test("the save message reports the measured size and shared images", () => {
  const first = parseSaveOutcome({ saved: saved(), downloadedBytes: 50_000, sharedImageBytes: 0, replacedRevision: null, missingImages: 0 });
  assert.equal(savedMessage(first), "Saved offline: 48 KB with 3 images · revision 1383416967.");
  const again = parseSaveOutcome({ saved: saved(), downloadedBytes: 50_000, sharedImageBytes: 40_000, replacedRevision: 1383416967, missingImages: 0 });
  assert.equal(
    savedMessage(again),
    "Updated offline: 48 KB with 3 images · revision 1383416967. 40 KB of images were already stored and not saved twice.",
  );
  const partial = parseSaveOutcome({ saved: saved(), downloadedBytes: 0, sharedImageBytes: 0, replacedRevision: 1, missingImages: 2 });
  assert.equal(
    savedMessage(partial),
    "Updated offline: 48 KB with 3 images · revision 1383416967. It replaced revision 1. 2 images are not on this device and were not saved.",
  );
  assert.throws(() => parseSaveOutcome({ saved: saved(), downloadedBytes: -5, sharedImageBytes: 0, replacedRevision: null }));
});
