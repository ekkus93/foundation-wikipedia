import test from "node:test";
import assert from "node:assert/strict";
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
  const online = parseOfflineStatus(status());
  assert.deepEqual(offlineActions(online, false), { save: "Save offline", remove: false, saveBlockedReason: null });
  assert.equal(offlineActions(online, true).saveBlockedReason, "Turn off Work offline to download it.");
  const cached = parseOfflineStatus(status({ availability: "cached", label: "Cached only" }));
  assert.equal(offlineActions(cached, false).save, "Save offline");
  const savedCopy = parseOfflineStatus(status({ availability: "saved", label: "Saved offline", saved: saved() }));
  assert.deepEqual(offlineActions(savedCopy, false), { save: "Update saved copy", remove: true, saveBlockedReason: null });
  // A pack article is managed with its pack: nothing to save or remove here.
  const pack = parseOfflineStatus(status({ availability: "pack", label: "In an installed pack", packRevision: 7001 }));
  assert.deepEqual(offlineActions(pack, false), { save: null, remove: false, saveBlockedReason: null });
  // Also saved on its own: only that copy can be removed; the pack is untouched.
  const both = parseOfflineStatus(status({ availability: "pack", label: "In an installed pack", packRevision: 7001, saved: saved() }));
  assert.equal(offlineActions(both, false).remove, true);
});

test("the save message reports the measured size and shared images", () => {
  const first = parseSaveOutcome({ saved: saved(), downloadedBytes: 50_000, sharedImageBytes: 0, replacedRevision: null });
  assert.equal(savedMessage(first), "Saved offline: 48 KB with 3 images · revision 1383416967.");
  const again = parseSaveOutcome({ saved: saved(), downloadedBytes: 50_000, sharedImageBytes: 40_000, replacedRevision: 1383416967 });
  assert.equal(
    savedMessage(again),
    "Updated offline: 48 KB with 3 images · revision 1383416967. 40 KB of images were already stored and not saved twice.",
  );
  assert.throws(() => parseSaveOutcome({ saved: saved(), downloadedBytes: -5, sharedImageBytes: 0, replacedRevision: null }));
});
