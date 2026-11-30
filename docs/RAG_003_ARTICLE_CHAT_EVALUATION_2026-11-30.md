# RAG-003: article-chat retrieval evaluation on real Wikipedia text (2026-11-30)

## Owner decisions (2026-11-30)

- **Retrieval first; the owner reviews answers.** Retrieval is scored now, in
  CI on every commit. Answer support (is each claim backed by the passage it
  cites?) will be reviewed later by the owner as the single reviewer, on a
  smaller sample. This replaces the two-independent-reviewer requirement of
  [the earlier protocol](RAG_003_INDEPENDENT_QUALIFICATION_PROTOCOL_2026-11-03.md)
  for this project.
- **Corpus:** about 25 English Wikipedia science articles and about 100
  questions.

## What is measured

The apps answer "Ask about this article" from passages of the open article
only. The earlier RAG-003 runners score a corpus-wide search and cannot
express a selection, so they do not measure what the apps do. The new
evaluator, `crates/wiki-ai/examples/article_chat_eval.rs`, puts each question
to the apps' own evidence step:

- `wiki_ai::rag::prepare_article_context` with `APP_PASSAGE_LIMIT` (6) and
  `APP_CONTEXT_WORDS` (900), the constants the Android and desktop chat now
  use (moved from `wiki-ffi` so the evaluation cannot drift from the apps);
- a selection is resolved with `ArticleLexicalIndex::evidence_containing`,
  as the apps do.

Per question it records the passages sent, the labelled relevant passages,
how many were found and the rank of the first. Totals and per-kind scores:
mean recall, share of questions with every relevant passage sent, and mean
precision. Off-topic questions pass only if no passage is sent.

## Corpus

`fixtures/wikimedia/enwiki/rag003/`: 25 current enwiki revisions (physics,
mathematics, computer science; titles in
[RAG_003_CORPUS_TITLES.txt](RAG_003_CORPUS_TITLES.txt)), each the exact
Action API `action=parse` response for one pinned revision, stored
zstd-compressed (1.7 MB instead of 11.8 MB). Each sidecar records page and
revision IDs, the request URL, licence, the SHA-256 of the stored file and
`content_sha256` of the exact response; the evaluator checks both before use.
Fetched once with `scripts/fetch_rag_corpus.py` (generic user agent; existing
revisions are never overwritten). Articles are read with the SRC-003
rendered-article reader; image blocks are dropped, which chat never indexes.

## Questions

`fixtures/rag003/article_chat_suite_v1.json`: 100 questions, 4 per article:
28 factual, 20 explanation, 16 multi-section, 15 selection, 12 ambiguity,
9 off-topic. Each relevant passage is named by a short verbatim snippet that
must occur in exactly one passage (`--check-labels` checks this without
retrieving). Written by three model subagents from the passage text; they
were not shown retrieval results and were told never to reword a question to
improve them. The owner spot-checks the set as part of the review.

## Baseline (suite v1, before any retrieval change)

| Kind | Questions | Mean recall | All relevant sent |
|---|---|---|---|
| factual | 28 | 0.714 | 20 |
| explanation | 20 | 0.700 | 13 |
| selection | 15 | 0.600 | 9 |
| multi-section | 16 | 0.229 | 0 |
| ambiguity | 12 | 0.125 | 0 |
| **answerable** | **91** | **0.529** | **42 (0.461)** |
| off-topic | 9 | | **8 got passages** |

Mean precision for answerable questions is 0.105 (six passages are usually
sent for one or two relevant ones). For 37 answerable questions no relevant
passage was sent. Two causes stand out in the failures:

- **Different words:** "How heavy is an electron in kilograms?" vs. "The
  invariant mass of an electron"; "the biggest prime anyone has found" vs.
  "largest known prime". Lexical search cannot bridge these (RAG-004 is the
  semantic/hybrid evaluation).
- **Weak abstention:** off-topic questions ("How do I change a flat bicycle
  tyre?" on Tide) still get passages through ordinary shared words.

## Regression gate

The Rust workspace workflow runs the evaluator on every push with floors equal
to this baseline (`--min-recall-per-mille 529 --min-all-found-per-mille 461
--min-precision-per-mille 105 --max-off-topic-answers 8`), uploads
`rag003-article-chat-report.json` (stamped with the tested commit and the
suite's SHA-256) and fails if a score drops. Checked locally: with the
passage limit cut to 3 the run fails (recall 424, all-found 373). Raise the
floors when retrieval improves.

## Not done

- Answer support and citation precision of real model answers: needs answers
  from a model on this suite and the owner's review.
- RAG-003 stays unchecked until then.
