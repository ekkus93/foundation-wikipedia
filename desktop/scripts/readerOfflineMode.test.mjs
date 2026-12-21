import test from "node:test";
import assert from "node:assert/strict";
import { ReaderOfflineMode } from "../src/readerOfflineMode.ts";
import { RequestEpoch } from "../src/requestEpoch.ts";

test("offline mode is shared by existing and newly mounted tabs", () => {
  const mode = new ReaderOfflineMode();
  const states = [];
  const unsubA = mode.subscribe(() => states.push(["A", mode.getSnapshot()]));
  const unsubB = mode.subscribe(() => states.push(["B", mode.getSnapshot()]));
  assert.equal(mode.getSnapshot(), false);
  mode.setOffline(true);
  assert.deepEqual(states, [["A", true], ["B", true]]);
  assert.equal(mode.getSnapshot(), true, "new tabs inherit the current mode");
  mode.setOffline(true);
  assert.equal(states.length, 2, "identical changes do not dispatch again");
  unsubA();
  mode.setOffline(false);
  assert.deepEqual(states.at(-1), ["B", false]);
  unsubB();
});

test("global offline transition invalidates hidden-tab request epochs", () => {
  const mode = new ReaderOfflineMode();
  const first = new RequestEpoch();
  const hidden = new RequestEpoch();
  mode.subscribe(() => { if (mode.getSnapshot()) first.invalidate(); });
  mode.subscribe(() => { if (mode.getSnapshot()) hidden.invalidate(); });
  const a = first.begin();
  const b = hidden.begin();
  mode.setOffline(true);
  assert.equal(first.matches(a), false);
  assert.equal(hidden.matches(b), false);
  assert.equal(mode.getSnapshot(), true);
  mode.setOffline(false);
  assert.equal(first.matches(a), false, "reconnect never revives a stale result");
  assert.equal(hidden.matches(b), false);
});

function memoryStorage(initial = {}) {
  const items = new Map(Object.entries(initial));
  return {
    getItem: (key) => (items.has(key) ? items.get(key) : null),
    setItem: (key, value) => { items.set(key, String(value)); },
    items,
  };
}

test("work offline is remembered across restarts, as on Android", () => {
  const storage = memoryStorage();
  const first = new ReaderOfflineMode(storage);
  assert.equal(first.getSnapshot(), false, "off until the reader turns it on");
  first.setOffline(true);
  const restarted = new ReaderOfflineMode(storage);
  assert.equal(restarted.getSnapshot(), true, "a restart must not quietly go back online");
  restarted.setOffline(false);
  assert.equal(new ReaderOfflineMode(storage).getSnapshot(), false);
});

test("an unreadable or unknown saved value starts with work offline off", () => {
  assert.equal(new ReaderOfflineMode(memoryStorage({ "foundation-library.workOffline": "maybe" })).getSnapshot(), false);
  const throwing = { getItem: () => { throw new Error("denied"); }, setItem: () => { throw new Error("denied"); } };
  const mode = new ReaderOfflineMode(throwing);
  assert.equal(mode.getSnapshot(), false);
  mode.setOffline(true);
  assert.equal(mode.getSnapshot(), true, "a storage failure never blocks the switch");
});

test("under Work offline Settings may reach only a model server on this computer", async () => {
  const { localServerAllowed } = await import("../src/readerOfflineMode.ts");
  assert.equal(localServerAllowed(false, "http://192.168.1.20:11434"), true);
  assert.equal(localServerAllowed(true, "http://127.0.0.1:11434"), true);
  assert.equal(localServerAllowed(true, "http://localhost:8080"), true);
  assert.equal(localServerAllowed(true, "http://[::1]:8080"), true);
  assert.equal(localServerAllowed(true, "http://192.168.1.20:11434"), false);
  assert.equal(localServerAllowed(true, "http://10.0.0.5:11434"), false);
  assert.equal(localServerAllowed(true, "not a url"), false);
});
