import test from "node:test";
import assert from "node:assert/strict";
import { readWithLegacy } from "../src/legacyStorage.ts";
import { AV_DISCLOSURE_KEY, loadDisclosureAccepted } from "../src/avStream.ts";

function memory(initial = {}, { failSet = false, failGet = false } = {}) {
  const map = new Map(Object.entries(initial));
  return {
    map,
    getItem(k) {
      if (failGet) throw new Error("denied");
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      if (failSet) throw new Error("denied");
      map.set(k, v);
    },
    removeItem(k) {
      map.delete(k);
    },
  };
}

test("the new key wins and the legacy key is left alone", () => {
  const s = memory({ "n": "dark", "o": "light" });
  assert.equal(readWithLegacy(s, "n", "o"), "dark");
  assert.equal(s.map.get("o"), "light");
});

test("a legacy value moves to the new key once", () => {
  const s = memory({ "o": "light" });
  assert.equal(readWithLegacy(s, "n", "o"), "light");
  assert.equal(s.map.get("n"), "light");
  assert.equal(s.map.has("o"), false);
  assert.equal(readWithLegacy(s, "n", "o"), "light");
});

test("an unacceptable legacy value is ignored", () => {
  const s = memory({ "o": "junk" });
  assert.equal(readWithLegacy(s, "n", "o", (v) => v === "light"), null);
  assert.equal(s.map.has("n"), false);
});

test("nothing stored yields null", () => {
  assert.equal(readWithLegacy(memory(), "n", "o"), null);
});

test("storage failures never throw and keep the legacy key", () => {
  assert.equal(readWithLegacy(memory({}, { failGet: true }), "n", "o"), null);
  const s = memory({ "o": "light" }, { failSet: true });
  assert.equal(readWithLegacy(s, "n", "o"), "light");
  assert.equal(s.map.get("o"), "light");
});

test("the av disclosure acceptance carries over from the old key", () => {
  assert.equal(AV_DISCLOSURE_KEY, "foundation-library.avStreamDisclosure");
  const s = memory({ "foundation-wikipedia.avStreamDisclosure": "v1:accepted" });
  globalThis.localStorage = s;
  try {
    assert.equal(loadDisclosureAccepted(), true);
    assert.equal(s.map.get("foundation-library.avStreamDisclosure"), "v1:accepted");
    assert.equal(s.map.has("foundation-wikipedia.avStreamDisclosure"), false);
  } finally {
    delete globalThis.localStorage;
  }
});
