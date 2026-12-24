import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { upgradeState } from "../src/libraryUpgrade.ts";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

test("nothing is shown unless an upgrade runs or was refused", () => {
  assert.deepEqual(upgradeState({ opened: false, progress: null, no_room: null }), { view: null, opened: false });
  assert.deepEqual(upgradeState({ opened: true, progress: null, no_room: null }), { view: null, opened: true });
  assert.deepEqual(upgradeState(undefined), { view: null, opened: false });
});

test("a running upgrade has no percentage until the rows are counted", () => {
  const view = (progress) => upgradeState({ opened: false, progress, no_room: null }).view;
  assert.deepEqual(view([0, 0]), { kind: "running", percent: null });
  assert.deepEqual(view([1, 3]), { kind: "running", percent: 33 });
  assert.deepEqual(view([3, 3]), { kind: "running", percent: 100 });
});

test("no room is shown in the words the native side chose", () => {
  assert.deepEqual(
    upgradeState({ opened: false, progress: null, no_room: "Not enough." }).view,
    { kind: "noRoom", message: "Not enough." },
  );
});

test("the app shows the upgrade above every screen", () => {
  assert.match(read("src/App.tsx"), /<\/header>\s*<LibraryUpgradeBanner \/>/);
  assert.match(read("src/LibraryUpgradeBanner.tsx"), /invoke<unknown>\("offline_library_upgrade"\)/);
  assert.match(read("src-tauri/src/lib.rs"), /offline_packs::offline_library_upgrade,/);
});
