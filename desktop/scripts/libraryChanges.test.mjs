import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { LibraryChanges, LIBRARY_CHANGING_COMMANDS, invokeChanging } from "../src/libraryChanges.ts";
import { emptyReaderNavigation, openReaderArticle, refreshCurrentReaderArticle } from "../src/readerHistory.ts";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const sources = Object.fromEntries(readdirSync(new URL("../src/", import.meta.url))
  .filter((file) => /\.tsx?$/.test(file)).map((file) => [file, read(`src/${file}`)]));

test("a library-changing call signals a change even when it fails", async () => {
  const signal = new LibraryChanges();
  let heard = 0;
  const stop = signal.subscribe(() => { heard += 1; });
  // Outside the app there is no native side: the call fails, and still counts.
  await assert.rejects(invokeChanging("remove_offline_pack", { digest: "x" }, signal));
  assert.equal(signal.getSnapshot(), 1);
  assert.equal(heard, 1);
  stop();
  signal.changed();
  assert.equal(heard, 1, "an unsubscribed listener hears nothing");
});

test("every library-changing command goes through invokeChanging, never plain invoke", () => {
  for (const command of LIBRARY_CHANGING_COMMANDS) {
    const plain = new RegExp(`\\binvoke(<[^>]*>)?\\(\\s*"${command}"`);
    const changing = new RegExp(`\\binvokeChanging(<[^>]*>)?\\(\\s*"${command}"`);
    const users = Object.entries(sources).filter(([, text]) => changing.test(text)).map(([file]) => file);
    assert.ok(users.length > 0, `${command} is not called through invokeChanging`);
    for (const [file, text] of Object.entries(sources)) {
      assert.doesNotMatch(text, plain, `${file} calls ${command} with plain invoke`);
    }
  }
});

test("the reader reopens its shown offline article in place when the library changes", () => {
  const reader = sources["OnlineReader.tsx"];
  assert.match(reader, /useSyncExternalStore\(libraryChanges\.subscribe, libraryChanges\.getSnapshot/);
  assert.match(reader, /if \(!shown \|\| shown\.source !== "pack"\) return;/);
  assert.match(reader, /invoke<unknown>\("open_offline_page", \{ project: shown\.project, pageId: shown\.pageId \}\)/);
  assert.match(reader, /refreshCurrentReaderArticle\(state, shown\.frameId,/);
});

test("a refresh replaces only the article still shown, and keeps history", () => {
  const page = (frameId, pageId, html) => ({ project: "enwiki", frameId, pageId, html });
  let state = openReaderArticle(emptyReaderNavigation(), page(1, 10, "first"));
  state = openReaderArticle(state, page(2, 20, "stale"));
  const fresh = page(3, 20, "with figures");
  const refreshed = refreshCurrentReaderArticle(state, 2, fresh);
  assert.deepEqual(refreshed.current, fresh);
  assert.deepEqual(refreshed.back, state.back);
  assert.deepEqual(refreshed.forward, state.forward);
  // Another page was opened meanwhile: nothing changes.
  assert.equal(refreshCurrentReaderArticle(state, 1, fresh), state);
  assert.equal(refreshCurrentReaderArticle(emptyReaderNavigation(), 2, fresh).current, null);
});
