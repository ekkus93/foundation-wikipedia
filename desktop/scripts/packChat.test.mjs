import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { shortened, numberCitations, parseChatAnswer, parseChatPreview, parseChatProgress, parseChatReply } from "../src/packChat.ts";

const noHistory = { prior_turns: [], summary: null, turns_to_summarise: [] };
const passage = (n) => ({ block_id: `wkb:enwiki:2:7002:b${n}`, heading_path: [], excerpt: `Passage ${n}` });

test("previews are validated before they are shown", () => {
  const preview = parseChatPreview({
    id: 1, destination: "http://127.0.0.1:11434", locality: "this device", model: "m", profile: "Default",
    article_title: "Tide", revision_id: 7002, passages: [passage(0)], selected_passage: null, ...noHistory,
  });
  assert.equal(preview.passages[0].blockId, "wkb:enwiki:2:7002:b0");
  for (const bad of [
    { locality: "cloudish" }, { passages: "x" }, { id: -1 },
    { passages: [{ block_id: "javascript:x", heading_path: [], excerpt: "" }] },
  ]) {
    assert.throws(() => parseChatPreview({
      id: 1, destination: "d", locality: "this device", model: "m", profile: "p",
      article_title: "t", revision_id: 1, passages: [], selected_passage: null, ...noHistory, ...bad,
    }));
  }
});

test("answers keep citations as validated passages, numbered by first appearance", () => {
  const answer = parseChatAnswer({ kind: "supported", parts: [
    { kind: "text", text: "Tides follow the Moon" }, { kind: "citation", passage: passage(0) },
    { kind: "text", text: " and the Sun" }, { kind: "citation", passage: passage(1) },
    { kind: "citation", passage: passage(0) },
  ] });
  const { segments, citations } = numberCitations(answer.parts);
  assert.deepEqual(citations.map((c) => [c.number, c.passage.blockId]),
    [[1, "wkb:enwiki:2:7002:b0"], [2, "wkb:enwiki:2:7002:b1"]]);
  assert.deepEqual(segments.filter((s) => s.kind === "citation").map((s) => s.number), [1, 2, 1]);
  assert.deepEqual(parseChatAnswer({ kind: "insufficient_evidence" }), { kind: "insufficient_evidence" });
  assert.throws(() => parseChatAnswer({ kind: "supported", parts: [{ kind: "html", text: "<b>" }] }));
  assert.throws(() => parseChatAnswer(null));
});

test("malformed progress events are ignored", () => {
  assert.equal(parseChatProgress({ id: 1 }), null);
  assert.deepEqual(parseChatProgress({ id: 2, elapsed_ms: 10, first_output_ms: null, finished: false, draft: "Tides […]" }),
    { id: 2, elapsedMs: 10, firstOutputMs: null, finished: false, draft: "Tides […]" });
});

test("replies carry the saved conversation, if any", () => {
  assert.deepEqual(parseChatReply({ answer: { kind: "insufficient_evidence" }, thread_id: null }),
    { answer: { kind: "insufficient_evidence" }, threadId: null });
  assert.equal(parseChatReply({ answer: { kind: "insufficient_evidence" }, thread_id: 7 }).threadId, 7);
  assert.throws(() => parseChatReply({ answer: { kind: "insufficient_evidence" }, thread_id: -1 }));
  assert.throws(() => parseChatReply({ thread_id: 1 }));
});

test("passages from sections, as real articles have, are accepted (REL-001)", () => {
  // Block IDs carry the section path: wkb:<project>:<page>:<revision>[:<section>...]:b<n>.
  const nested = { block_id: "wkb:simplewiki:56178:10845589:2:3:b0", heading_path: ["Causes", "Moon"], excerpt: "The Moon pulls." };
  const preview = parseChatPreview({
    id: 1, destination: "http://127.0.0.1:11434", locality: "this device", model: "m", profile: "Default",
    article_title: "Tide", revision_id: 10845589, passages: [passage(0), nested], selected_passage: nested, ...noHistory,
  });
  assert.equal(preview.passages[1].blockId, "wkb:simplewiki:56178:10845589:2:3:b0");
  assert.equal(preview.selectedPassage.blockId, "wkb:simplewiki:56178:10845589:2:3:b0");
  const deepest = `wkb:enwiki:2:7002${":1".repeat(64)}:b0`;
  assert.equal(parseChatPreview({
    id: 1, destination: "d", locality: "this device", model: "m", profile: "p", article_title: "t", revision_id: 1,
    passages: [{ block_id: deepest, heading_path: Array(64).fill("h"), excerpt: "" }], selected_passage: null, ...noHistory,
  }).passages[0].blockId, deepest);
  for (const bad of ["wkb:enwiki:2:7002:2:", "wkb:enwiki:2:7002::b0", "wkb:enwiki:2:7002:x:b0",
    `wkb:enwiki:2:7002${":1".repeat(65)}:b0`]) {
    assert.throws(() => parseChatPreview({
      id: 1, destination: "d", locality: "this device", model: "m", profile: "p", article_title: "t",
      revision_id: 1, passages: [{ block_id: bad, heading_path: [], excerpt: "" }], selected_passage: null, ...noHistory,
    }), bad);
  }
});

test("a preview carries the earlier conversation that is sent with the question", () => {
  const base = {
    id: 1, destination: "api.anthropic.com", locality: "internet", model: "m", profile: "Anthropic",
    article_title: "Tide", revision_id: 7002, passages: [passage(0)], selected_passage: null,
  };
  const turn = { question: "Why?", answer: "Because." };
  const preview = parseChatPreview({ ...base, prior_turns: [turn], summary: "Earlier.", turns_to_summarise: [turn, turn] });
  assert.deepEqual(preview.priorTurns, [turn]);
  assert.equal(preview.summary, "Earlier.");
  assert.equal(preview.turnsToSummarise.length, 2);
  // A reply that omits them is refused rather than shown as "nothing else is sent".
  assert.throws(() => parseChatPreview(base));
});

test("a shortened passage is marked, and the review offers the full text", () => {
  assert.equal(shortened("abc", 3), "abc");
  assert.equal(shortened("abcd", 3), "abc…");
  const chat = readFileSync(new URL("../src/ArticleChat.tsx", import.meta.url), "utf8");
  assert.match(chat, /<summary>Show the full text that is sent<\/summary>/);
  assert.match(chat, /Introduction"\}: \{passage\.excerpt\}<\/p>/);
  assert.match(chat, /turns=\{preview\.turnsToSummarise\}/);
  assert.match(chat, /turns=\{preview\.priorTurns\}/);
});

test("a failed or rejected request leaves no draft and no answer in the conversation", () => {
  // The component needs a DOM to mount, so this reads its source.
  const chat = readFileSync(new URL("../src/ArticleChat.tsx", import.meta.url), "utf8");
  assert.equal(chat.match(/\bonExchange\(/g).length, 1);
  assert.match(chat, /parseChatReply\(await invoke<unknown>\("send_pack_chat"[^\n]*\n\s*onExchange\(\{ question: asked, answer: reply\.answer \}/);
  assert.match(chat, /\} finally \{\s*setSending\(null\);\s*setDraft\(null\);/);
});

test("the full-text toggle holds everything a cut review leaves out, closed until asked", () => {
  // The component needs a DOM to mount, so this reads its source. The toggle
  // is a native <details>: closed at first, and closed again on a second click.
  const chat = readFileSync(new URL("../src/ArticleChat.tsx", import.meta.url), "utf8");
  const review = chat.slice(chat.indexOf('aria-label="Request review"'), chat.indexOf(">Send</button>"));
  assert.equal(review.match(/<details/g)?.length, 1);
  assert.doesNotMatch(review, /<details[^>]*\sopen\b/);
  const [before, rest] = review.split("<details");
  const [full] = rest.split("</details>");
  // Outside the toggle passages are cut and earlier text is only counted.
  assert.match(before, /\{shortened\(passage\.excerpt\)\}/);
  assert.doesNotMatch(before, /\{preview\.summary\}|<SentTurns/);
  // Inside it every part is whole.
  assert.match(full, /preview\.passages\.map\([\s\S]*?\{passage\.excerpt\}/);
  assert.match(full, /Summary of earlier conversation: \{preview\.summary\}/);
  assert.match(full, /<SentTurns label="Summarised first" turns=\{preview\.turnsToSummarise\} \/>/);
  assert.match(full, /<SentTurns label="Sent with the question" turns=\{preview\.priorTurns\} \/>/);
  assert.doesNotMatch(full, /shortened|slice\(/);
  assert.match(chat, /function SentTurns[\s\S]*?\{label\}: “\{turn\.question\}” — \{turn\.answer\}/);
});
