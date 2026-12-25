import assert from "node:assert/strict";
import test from "node:test";
import { splitErrorDetail } from "../src/errorDetail.ts";

test("a storage error keeps its sentence and its detail apart", () => {
  assert.deepEqual(
    splitErrorDetail("Storage error. Check free space and try again.\nDetails: removing a pack: SQLITE_FULL (13)"),
    {
      sentence: "Storage error. Check free space and try again.",
      detail: "Details: removing a pack: SQLITE_FULL (13)",
    },
  );
});

test("a pack's name before the sentence stays with the sentence", () => {
  const { sentence, detail } = splitErrorDetail("a.wpack: Storage error.\nDetails: x");
  assert.equal(sentence, "a.wpack: Storage error.");
  assert.equal(detail, "Details: x");
});

test("a message without a detail is unchanged", () => {
  assert.deepEqual(splitErrorDetail("This pack is already installed."), {
    sentence: "This pack is already installed.",
    detail: null,
  });
});
