# ADR 0010 — Semantic and hybrid retrieval for article chat

**Status:** Accepted (owner decision, 2026-11-30): hybrid retrieval with all-minilm, embedded in the background on the device, llama.cpp runtime, model bundled in the apps  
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

Three open embedding models (Apache-2.0), run in Ollama on a separate machine
reached from the development computer (its hardware is not recorded; the
development computer has no GPU):

| Model | Params | File | Loaded | Dims |
|---|---|---|---|---|
| all-minilm (all-MiniLM-L6-v2) | 23M | 46 MB (F16) | 102 MB peak on the A54 | 384 |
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
- **Indexing time** on the Ollama machine: all-minilm 80 s for 2,910
  passages, nomic 109 s, qwen3 171 s (includes network round trips; not a
  phone figure). Phone figures are below.
- **Runtime:** the apps have no embedding runtime today. On a phone this
  means a new native dependency (an ONNX or llama.cpp-style runtime) plus the
  model file, memory beside any local chat model, and battery and heat. A
  0.6B model (1.2 GB loaded) is not realistic beside a local chat model; a
  23M model may be.

## Measurement on the A54 (2026-11-30)

all-minilm, the exact Ollama model file (SHA-256 `797b70c4…`), run with
llama.cpp's `llama-embedding` (commit `c8476ae`, built with NDK r28 for
arm64, static, CPU only, 4 threads) on the owner's Samsung Galaxy A54
(SM-A546E, Exynos 1380, 5.3 GB RAM). Passages were cut to the model's
512-token limit as Ollama does. Measured with `toybox time -v`:

| Input | Wall time (incl. ~0.3 s model load) | Peak memory |
|---|---|---|
| Fourier transform, 241 passages (longest in the corpus) | 10.0 s | 102 MB |
| Pi, 238 passages | 6.9 s | 102 MB |
| 20 questions | 0.46 s in total | 98 MB |

- About 30–40 ms per passage; a question embeds in about 10 ms once the
  model is loaded.
- Battery temperature stayed at 26.9 °C across the runs (phone on USB).
- The phone's vectors match Ollama's (mean cosine 0.998 over 233 passages
  given identical text), so the evaluation's scores carry over.
- Not measured: the cost inside the app process beside a loaded local chat
  model, and repeated use over time (heat, battery).

So the memory condition is met (about 100 MB), but a long article takes 7–10
seconds to embed the first time, more than "a few seconds". Typical articles
are much shorter (the corpus average is 116 passages, about 4 s).

## Runtime choice (measured 2026-11-30)

The owner first chose a pure-Rust runtime with the model bundled. The same
model and passages (Fourier transform, 241 passages) were then run in three
runtimes; all produce the same vectors (cosine 1.0000 to each other):

| Runtime | A54 (Exynos 1380) | Development computer (Ryzen 7 5825U, CPU) |
|---|---|---|
| llama.cpp `c8476ae` (C++) | 10.0 s, 102 MB | 6.1 s (4 threads) |
| candle 0.9.1 (pure Rust, F32 safetensors) | 70.0 s, 187 MB | 37 s (used about 2 threads) |
| tract-onnx 0.21 (pure Rust, ONNX export) | not run | 111 s (single thread) |

candle would keep the phone's CPU busy for about a minute per long article.
The owner therefore chose **llama.cpp**, accepting a C++ build in the Android,
desktop and CI builds. candle 0.9.2 also fails to build on the pinned Rust
1.85.1 (uses `is_multiple_of`); 0.9.1 builds.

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

Option 2 with all-minilm, with the first-ask delay hidden: start embedding
the article's passages in the background when the reader opens it (or when
the chat sheet opens), cache the vectors as derived data, and until they are
ready answer with lexical ranking alone. Memory (about 100 MB) fits the A54.
The 7–10 s for a long article is acceptable only because it is off the
question path; if background work is not wanted, defer instead. Keep lexical
abstention (off-topic behaviour is unchanged) and keep vectors derived and
rebuildable, never part of a pack's signed content.

## Hands-on check on the A54 (2026-11-30)

The owner asked for the check to be driven on the phone. The Simple English
sample pack (`simplewiki-sample-images`, 10 articles, custom, integrity
verified) was imported through the app's picker and activated. Tide was
opened and given a few seconds; the question "Why does the sea go up and
down?" was put to the chat. **Review request** listed **6 passages** from
Tide (revision 10845589), led by the article's definition ("A tide is the
periodic rising and falling of Earth's ocean surface…"); lexical retrieval
alone gives 1 passage for this question. This matches the hybrid result
computed for the same pack on the development computer. Nothing was sent.

Found on the way (not caused by this change):

- The app process was killed by Android's low-memory killer while the
  file picker was open (about 80 MB resident; the phone's swap was low),
  and the chosen pack was then not imported; a second attempt worked. An
  import should survive the app being killed during the picker.
- With the local model server unreachable (the USB port forward had
  dropped), **Review request** did nothing visible. It should say why.

Both were fixed the same day. The chat sheet's progress bar and error
message now sit under the question and its buttons, which always stay in
view, and the error is announced to screen readers
(`anUnreachableModelServerIsReportedBesideTheQuestion` failed before the
change: the message was drawn off screen, bounds zero). The import keeps the
chosen document in saved state and starts once the library is loaded;
checked on the A54 by killing the app with `am kill` while the picker was
open: before the fix the restored app did nothing, after it the pack was
verified and reported as already installed. Exact-head CI on `f3e3e1ba` passed (emulator `OK (62 tests)`); the owner's A54, locked to portrait for the run and restored afterwards: `OK (62 tests)`.

## Implementation (2026-11-30)

- `third_party/llama-cpp-sys-2`: the binding crate 0.1.161 with one line
  removed so llama.cpp keeps its llamafile kernels on Android (37 s → 11.5 s
  for 241 passages on the A54, identical vectors); see
  `third_party/README.md`. Used through `[patch.crates-io]`.
- `crates/wiki-embed`: loads only the bundled model (SHA-256 checked),
  packs passages into 512-token batches, cuts inputs at 512 tokens,
  mean-pooled unit vectors; `ArticleVectors` ranks an article's passages for
  a question. Tests use the real model and llama.cpp's own reference vector.
- `wiki-search::retrieval::fuse_rankings` (reciprocal-rank fusion, k = 60)
  and `wiki_ai::rag::ArticleQuestion::semantic_ranking`: fused only when the
  lexical retriever found evidence, so off-topic behaviour is unchanged.
- `wiki-ffi`: `set_embedding_model` and `prepare_article_vectors` (blocking,
  for a background thread). Vectors are kept **in memory only** for the
  last 8 articles, so no record of reading is written to disk; a question
  about a prepared article is embedded at preview time and the same
  ranking is reused at send, so the passages sent are those disclosed.
- Android: the model is an uncompressed APK asset (the build fails if it is
  missing or different), copied once to app storage and loaded in the
  background; an opened offline article is prepared in the background.
- Desktop: the model is a Tauri resource, loaded on first use; opening a
  pack article (by page, title or citation) prepares it in the background.
- Both About screens credit all-MiniLM-L6-v2 (Apache-2.0) and llama.cpp
  (MIT).
- CI fetches the model by digest (`scripts/fetch_embedding_model.py`,
  cached) wherever the apps or tests build, and gates hybrid retrieval on
  the RAG-003 suite: recall 0.677, all relevant 0.604, precision 0.144, at
  most 1 off-topic answer (lexical alone: 0.545, 0.483, 0.110, 1).

## Validation

- Exact-head CI on `3189e48f`: Rust workspace (hybrid gate), Android FFI
  bridge on the API 35 emulator (`OK (61 tests)`, after one emulator
  download failure and one scroll-restore timeout on re-runs), Android
  install smoke, Platform shells, Desktop launch smoke, and Desktop Windows
  and macOS (llama.cpp builds and the app launches on all three).
- Owner's Galaxy A54, same build: `OK (61 tests)`, including
  `EmbeddingModelTest` (bundled model installed and loaded, an article's
  vectors prepared with the arm64 llama.cpp runtime).

- Simulation matches the Rust evaluator on all 100 questions (lexical).
- `scripts/test_rag004_semantic_eval.py` covers selection rules, scoring,
  fusion, caching, abstention, and a regression where every model was
  scored with the last model's vectors.
- Raw per-question results: `tmp/rag004/rag004-report.json` (not committed;
  regenerate with the commands in the RAG-003 record).
