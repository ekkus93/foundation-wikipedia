# RAG-003 — the owner's answer-support review sheet (2026-12-05)

RAG-003 still lacks **answer support** and **citation precision** of real model answers. On 2026-11-30 the owner decided to be the single reviewer of these, on a smaller sample ([evaluation](RAG_003_ARTICLE_CHAT_EVALUATION_2026-11-30.md)). This prepares that review. **No judgement has been made yet**; the scores come from the owner's marks.

## The answers

The apps' default on-device model answered all 100 RAG-003 questions through the apps' own pipeline (`local_answer_eval`):
- **Model:** Qwen3.5 0.8B Q4_0, the catalog file the phone downloads. SHA-256 `57d19977…f8cf` matched the catalog.
- **Runtime:** the apps' on-device llama.cpp runtime, with hybrid retrieval and the bundled embedding model, as on the phone. The model server used before (Ollama) had no models loaded.
- **Code:** current `master`.

| Outcome | Questions |
|---|---|
| Cited answer, every citation valid (`supported`) | 61 |
| The model abstained | 27 |
| No passages sent (off-topic questions, by design) | 9 |
| Rejected by the citation check | 3 |

36 of the 61 cited answers cite a passage labelled relevant. The answers file is model text and stays out of git (`tmp/rag003-review/answers-0.8b.json`, SHA-256 `e9847d10…42b3`).

## The tool: `crates/wiki-ai/examples/answer_review_sheet.rs`

**`sheet`** chooses a sample and writes two files:
- **The sample:** 30 of the cited answers, chosen deterministically. Answers are ordered by SHA-256 of suite and case ID and taken in turn from each question kind. Result: 7 explanation, 6 factual, 6 multi-section, 6 selection and 5 ambiguity questions.
- **`review.md`:** each answer split into sentences. Each sentence is shown with the full text of every passage it cites.
- **`marks.json`:** one field per judgement, all empty:
  - `supports` for each citation: does this passage back this sentence?
  - `needs_source` for each uncited sentence: does it state something that needs a source, or is it only framing ("Based on the provided passages…")?

**`score`** reads the marks and reports:
- **answer support:** counted sentences backed by at least one passage they cite;
- **citation precision:** citations whose passage backs their sentence.

Both come per question kind too, with the list of unbacked sentences.
- An uncited sentence that needs a source counts as unbacked; framing is not counted.
- A judgement left empty is refused.
- With `--answers`, marks made for a different answers file are refused.

**Sentence splitting:**
- The first version split at citation markers. On real answers that paired passages with the wrong text, because the 0.8B model often writes "Passage [1] says that …", with the marker *before* its statement.
- Each sentence now keeps the markers inside it. A marker between sentences belongs to the sentence before it.
- Decimals do not end a sentence, and bare list bullets are dropped.

**This sample:** 278 sentences, of which 107 cite 133 passages, and 171 are uncited. Many of the uncited ones are headings or framing.

**Tests** (run in the Rust workspace CI):
- sentence splitting, including markers before and after a statement, decimals and bullets;
- the sample is the same for any input order and does not crowd out a small question kind;
- scoring counts, including framing that is not counted;
- an empty judgement or a wrong schema is refused.

## CI

**`6a1f4b28`** (exact head), all four workflows passed:
- [Rust workspace 47503863131](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47503863131), which ran the new example's tests (`an_answer_splits_into_sentences_with_the_markers_they_hold` and the others);
- [Platform shells 47503863125](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47503863125);
- [Android FFI bridge 47503863142](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47503863142), `OK (72 tests)`;
- [Android Rust ABI qualification 47503863129](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47503863129).

## For the owner

1. Read `tmp/rag003-review/sheet/review.md`.
2. Fill in `tmp/rag003-review/sheet/marks.json`.
3. Then score it:

```
cargo run -p wiki-ai --example answer_review_sheet --locked -- score \
  --marks tmp/rag003-review/sheet/marks.json --answers tmp/rag003-review/answers-0.8b.json
```

If 30 answers (about 300 marks) is too many, a smaller sample is one command: `sheet --sample 15`.
