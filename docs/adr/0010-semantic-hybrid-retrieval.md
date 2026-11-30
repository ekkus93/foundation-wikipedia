# ADR 0010 — Semantic and hybrid retrieval for article chat

**Status:** Proposed (awaiting the owner's decision)  
**Date:** 2026-11-30  
**Requirements:** RAG-004, RAG-003, LOCAL-001, SPEC §16 (no mandatory vector database)

## Context

Article chat picks passages from the open article only, with the structural
BM25 retriever (`wiki-search::ArticleLexicalIndex`) under the apps' limits
(6 passages, 900 words). The RAG-003 evaluation (100 questions on 25 real
enwiki revisions; [record](../RAG_003_ARTICLE_CHAT_EVALUATION_2026-11-30.md))
shows its main weakness: readers' words differ from the article's ("heavy"
vs. "mass", "biggest" vs. "largest"), and multi-section and ambiguous
questions rarely get all their passages.

## What was measured

`scripts/rag004_semantic_eval.py` scores other rankers under exactly the
apps' selection rules (selected passage first, then ranked passages within
6 passages and 900 words). It reproduces the Rust evaluator's lexical result
on all 100 questions before scoring anything else. Rankers:

- **lexical**: today's retriever.
- **semantic**: cosine similarity between the question and every passage of
  the article (heading path + text), with an abstention threshold.
- **hybrid**: reciprocal-rank fusion (k = 60) of the lexical and semantic
  rankings; it abstains only when the lexical retriever abstains, so it needs
  no tuned threshold and keeps today's off-topic behaviour.

Three open embedding models (Apache-2.0), run in Ollama on the development
laptop (AMD Ryzen 7 5825U, integrated Radeon GPU):

| Model | Params | File | Loaded | Dims |
|---|---|---|---|---|
| all-minilm (all-MiniLM-L6-v2) | 23M | 46 MB (F16) | not measured | 384 |
| nomic-embed-text | 137M | 274 MB | 336 MB | 768 |
| qwen3-embedding:0.6b | 596M | 639 MB (Q8) | 1,229 MB | 1024 |

## Results (RAG-003 suite v1, 91 answerable + 9 off-topic questions)

| Ranker | Recall | All relevant sent | Precision | Off-topic answered |
|---|---|---|---|---|
| lexical (today) | 0.545 | 0.483 | 0.110 | 1 |
| hybrid, all-minilm | **0.673** | **0.604** | 0.142 | 1 |
| hybrid, nomic-embed-text | 0.686 | 0.582 | 0.145 | 1 |
| hybrid, qwen3-embedding | **0.703** | **0.604** | 0.149 | 1 |
| semantic, all-minilm @0.3 | 0.633 | 0.538 | 0.143 | 0 |
| semantic, nomic @0.6 | 0.694 | 0.593 | 0.153 | 0 |
| semantic, qwen3 @0.3 | 0.695 | 0.615 | 0.152 | 0 |

Recall by kind (lexical → hybrid all-minilm → hybrid qwen3): factual
0.75 → 0.89 → 0.96; explanation 0.70 → 0.80 → 0.88; multi-section
0.26 → 0.49 → 0.50; ambiguity 0.13 → 0.38 → 0.33; selection
0.60 → 0.53 → 0.53.

- Hybrid improves 21–23 questions and worsens 2–6; semantic alone improves
  more (28–30) but worsens more (9–13). Hybrid keeps the lexical retriever's
  strengths (exact names, numbers, selections) and adds paraphrase matching.
- Selection questions get slightly worse with hybrid (0.60 → 0.53): fusion
  pushes down passages next to the selection that only lexical ranking found.
- The semantic thresholds were chosen on this same suite, so their off-topic
  results are optimistic. The hybrid needs no threshold.
- The questions were written by model subagents "in their own words", which
  may favour paraphrase matching; the owner's review of the suite applies.

## Costs

- **Index size** (2,910 passages): all-minilm 1.1 MB as int8 (4.5 MB
  float32), about 384 bytes per passage; qwen3 3.0 MB int8 (11.9 MB
  float32). These 25 long articles average 116 passages; a typical article
  is much shorter.
- **Indexing time** on the laptop GPU: all-minilm 80 s for 2,910 passages
  (about 28 ms per passage, about 3 s for a long article); nomic 109 s;
  qwen3 171 s. Phone CPU time is not measured.
- **Runtime:** the apps have no embedding runtime today. On a phone this
  means a new native dependency (an ONNX or llama.cpp-style runtime) plus the
  model file, memory beside any local chat model, and battery and heat. A
  0.6B model (1.2 GB loaded) is not realistic beside a local chat model; a
  23M model may be.

## Options

1. **Defer (keep lexical only).** No new dependency. Recall stays at 0.545.
2. **Hybrid with a small model, vectors derived per article on the device.**
   Embed the open article's passages when the reader first asks about it,
   cache them as derived, rebuildable data, and fuse with lexical ranking.
   No pack format change and no corpus-wide vector database (SPEC §16).
   Needs the embedding runtime and a phone measurement first.
3. **Hybrid with vectors shipped in packs.** No embedding of passages on the
   phone (questions still need the model), but adds about 384 bytes per
   passage per pack, ties packs to one model, and must stay outside the
   signed content as a derived index.

## Recommendation

Option 2 with all-minilm, **gated on an A54 measurement**: embedding time
for a long article's passages, peak memory, and model and runtime size.
Adopt it only if a long article embeds in a few seconds and memory fits
beside the local chat model; otherwise defer and keep lexical. Keep lexical
abstention (off-topic behaviour is unchanged) and keep vectors derived and
rebuildable, never part of a pack's signed content.

## Validation

- Simulation matches the Rust evaluator on all 100 questions (lexical).
- `scripts/test_rag004_semantic_eval.py` covers selection rules, scoring,
  fusion, caching, abstention, and a regression where every model was
  scored with the last model's vectors.
- Raw per-question results: `tmp/rag004/rag004-report.json` (not committed;
  regenerate with the commands in the RAG-003 record).
