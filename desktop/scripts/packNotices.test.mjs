import test from "node:test";
import assert from "node:assert/strict";
import { creditLine, MAX_NOTICE_PAGE, parsePackNotices } from "../src/packNotices.ts";

const credit = (over = {}) => ({
  file: "Right_triangle.svg",
  creator: "Gustavb",
  license: "CC BY-SA 3.0",
  source_link: "https://commons.wikimedia.org/wiki/File:Right_triangle.svg",
  note: "Vector image with scripts and editor data removed; the drawing is unchanged.",
  ...over,
});
const notices = (over = {}) => ({
  license_name: "CC BY-SA 4.0",
  license_link: "https://creativecommons.org/licenses/by-sa/4.0/",
  total_credits: 1,
  truncated: false,
  offset: 0,
  credits: [credit()],
  ...over,
});

test("a valid response is read into plain fields", () => {
  const parsed = parsePackNotices(notices());
  assert.equal(parsed.licenseName, "CC BY-SA 4.0");
  assert.equal(parsed.licenseLink, "https://creativecommons.org/licenses/by-sa/4.0/");
  assert.equal(parsed.credits[0].file, "Right_triangle.svg");
  assert.equal(creditLine(parsed.credits[0]), "Gustavb · CC BY-SA 3.0");
  assert.equal(parsed.totalCredits, 1);
});

test("a pack with no images and no links or notes is accepted", () => {
  const parsed = parsePackNotices(notices({ license_link: null, total_credits: 0, credits: [] }));
  assert.equal(parsed.licenseLink, null);
  assert.deepEqual(parsed.credits, []);
  const bare = parsePackNotices(notices({ credits: [credit({ source_link: null, note: null })] }));
  assert.equal(bare.credits[0].sourceLink, null);
  assert.equal(bare.credits[0].note, null);
});

test("markup in a credit stays plain text and is not rewritten", () => {
  const parsed = parsePackNotices(notices({ credits: [credit({ creator: "<img src=x onerror=alert(1)>" })] }));
  assert.equal(parsed.credits[0].creator, "<img src=x onerror=alert(1)>");
});

test("only plain https links are accepted", () => {
  for (const bad of [
    "javascript:alert(1)",
    "http://commons.wikimedia.org/wiki/File:A.png",
    "file:///etc/passwd",
    "https://user:pw@example.org/",
    "https://example.org/a b",
    "https://example.org/\u0000",
    "not a url",
    "",
    "https://example.org/" + "a".repeat(2100),
  ]) {
    assert.throws(() => parsePackNotices(notices({ credits: [credit({ source_link: bad })] })), /Invalid pack notices/, bad);
    assert.throws(() => parsePackNotices(notices({ license_link: bad })), /Invalid pack notices/, bad);
  }
});

test("wrong shapes and oversized values are refused", () => {
  const bad = [
    null,
    "text",
    [],
    notices({ truncated: "no" }),
    notices({ credits: "none" }),
    notices({ total_credits: -1 }),
    notices({ total_credits: 1.5 }),
    notices({ offset: Number.MAX_SAFE_INTEGER + 1 }),
    notices({ license_name: 3 }),
    notices({ license_name: "x".repeat(257) }),
    notices({ credits: [credit({ creator: "x".repeat(1025) })] }),
    notices({ credits: [credit({ file: "x".repeat(513) })] }),
    notices({ credits: [credit({ note: 5 })] }),
    notices({ credits: [null] }),
    notices({ credits: [credit({ license: undefined })] }),
    // More entries than the total says exist.
    notices({ total_credits: 0 }),
    notices({ offset: 1 }),
  ];
  for (const value of bad) {
    assert.throws(() => parsePackNotices(value), /Invalid pack notices/);
  }
});

test("a page is bounded", () => {
  const many = (n) => Array.from({ length: n }, (_, i) => credit({ file: `F${i}.png` }));
  const ok = parsePackNotices(notices({ total_credits: 5000, credits: many(MAX_NOTICE_PAGE), truncated: true }));
  assert.equal(ok.credits.length, MAX_NOTICE_PAGE);
  assert.equal(ok.truncated, true);
  assert.throws(() => parsePackNotices(notices({ total_credits: 5000, credits: many(MAX_NOTICE_PAGE + 1) })), /Invalid pack notices/);
});
