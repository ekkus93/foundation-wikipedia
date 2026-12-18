# REM-017.3 — Where warm search time goes (2026-12-18)

**Remediation ID / requirement:** REM-017.3 (partial) / [R-017](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). **Code profiled:** `master` at `f804b56d`. This is host profiling only, with no device run and no code change.

## The observation

The earlier 40-pack A54 run recorded 1.3–2.38 s warm searches (spec §R-017). The owner's A54 library now holds 49 packs and 155,145 searchable articles (`docs/CODEX_HANDOFF_2026-12-15.md`).

## What a search does

`OfflineLibrary::search` (`crates/wiki-ffi/src/android.rs`, the path both apps use) runs these steps:
1. `Library::search(…, TermMatch::All)`. If nothing matches, the same query again with `TermMatch::Any`.
2. One indexed `article_pack` lookup per hit (at most 20).
3. `saved_titles_matching`.

It reads no article frames. `Library::search` (`crates/wiki-store/src/library.rs`) is a single statement:

```sql
SELECT … bm25(article_fts, 8.0, 1.0) AS rank
FROM article_fts JOIN articles a ON a.fts_rowid = article_fts.rowid JOIN packs p ON p.digest = a.pack
WHERE article_fts MATCH ?1 AND p.state = 'ready'
ORDER BY rank, a.project, a.page_id LIMIT ?2
```

FTS5 computes `bm25` for **every** matching row before `ORDER BY … LIMIT` keeps the top 20. Cost is therefore linear in the number of matching articles, whatever the limit.

## Measurements

Host: AMD Ryzen 7 5825U, Linux 6.12, NVMe, Python `sqlite3` with system SQLite 3.46.1. Medians are of 7–15 runs; the indexes are warm.

**Real articles.** The 456-article `enwiki-earthspace-050-01` pack (built 2026-12-15) was installed with `wiki-pack library-install`, then queried with the statement above:

| Query | Matches | Current query | Top-k inside FTS first |
| --- | --- | --- | --- |
| `"the"` | 456 | 3.63 ms | 3.28 ms |
| `"asteroid"` | 448 | 3.19 ms | 2.76 ms |
| `"planet" AND "orbit"` | 450 | 1.90 ms | 3.31 ms |
| `"star"` | 10 | 0.32 ms | 0.39 ms |
| `"zircon"` | 0 | 0.15 ms | 0.25 ms |

That is about 7 µs per matching real article. Moving the `LIMIT` inside the FTS subquery before the joins doesn't help, because the time is bm25 itself, not the joins. Both forms return the same order.

**Scaling.** A synthetic FTS5 table with the same definition held 800-word documents drawn from a Zipf vocabulary of 50,000 words, queried with `ORDER BY rank LIMIT 20`:

| Documents | Most common word (matches) | Time | Per match | Rare word (matches) | Time |
| --- | --- | --- | --- | --- | --- |
| 2,000 | 2,000 | 6.0 ms | 3.0 µs | 18 | 0.09 ms |
| 10,000 | 10,000 | 37.4 ms | 3.7 µs | 122 | 0.46 ms |
| 40,000 | 40,000 | 161.8 ms | 4.0 µs | 540 | 1.01 ms |

## Conclusion

Warm search time is dominated by bm25 scoring of every article that matches, so it grows with how common the query's words are and with library size, not with the result limit.
- At the A54's 155,145 articles, a query on a common word matches most of the library: roughly 0.6 s on this host at the synthetic rate.
- Real articles are longer than 800 words, and the phone is slower, which is consistent with the 1.3–2.38 s observed.
- That is an inference, not a measurement: the phone was not measured here (REM-017.2 does that).

Ruled out on this path:
- reading article frames (none are read);
- the joins to `articles` and `packs`;
- the saved-title match (3.4 ms at 10,000 saves since `90a40afa`);
- open-time checks.

The any-word fallback runs a second full query, but only when the all-words query matched nothing.

## Ways to fix it (not implemented; for decision)

1. **Rank a bounded candidate set.** For example, take the first N matches by a cheap order (title-column matches first, then body), then bm25 only those. Cost is bounded, but ranking quality changes and must be re-checked against the RAG-003 and MOBPACK-002 expectations.
2. **Title-first search.** Query `{title} : …` first; it is tiny and answers most navigational searches. Fall back to the ranked body search only when the title matches are fewer than the limit.
3. **Ignore very common terms in all-words matching** when the query has rarer terms, using document frequency from `article_fts`'s vocabulary (an `fts5vocab` table). This bounds the matched set for natural-language queries, but not for a query made only of common words.
4. **Precompute a static per-article score** (title, length), rank by it with a cheap match, and apply bm25 only to the top slice.

Any of these changes which results come back. The owner should choose before implementation, and the change should be measured on the A54 (REM-017.2) against today's numbers.

## Not covered here

The rest of REM-017.3 is not covered: GC and migration timing, library moves, update and build time, memory and disk, scrolling, inference and thermal behaviour, and the journal/storage comparison ADR 0012 leaves open. All need the A54 or the full library.

## Implemented: owner decision 1 (`c3654b47`)

`Library::search_bounded`, used by `OfflineLibrary::search` in both apps:
- **All-words search, titles first.** The ranked search runs over the title column; when title matches fill the limit, the body is not searched. Otherwise the body search follows unchanged, and hits are not repeated.
- **Any-word fallback, very common words left out.** A word is left out when it matches more than 2,000 articles and more than 10 times as many as the query's rarest matching word. Counts stop early (`LIMIT`), so a common word is never counted in full.

This departs from the decision's wording, based on measurement. Leaving out common words in the all-words search gained nothing, because requiring every word already limits ranking to the articles holding the rarest. Counting the words there cost about as much as ranking; one case went from 10 to 40 ms. So words are left out only in the any-word fallback.

Measured on the same synthetic 40,000-article FTS5 table, comparing the old query with the bounded one (median of 7):

| Query | Before | After |
| --- | --- | --- |
| One common word | 135 ms | 23 ms |
| Two common words, all required | 101 ms | 9 ms |
| Common + rare word, any word | 145 ms | 2 ms |
| Common + rare word, all required | 6 ms | 12 ms (the extra title query) |
| One rare word | 0.25 ms | 0.36 ms |

Tests:
- `bounded_search_answers_from_titles_first_and_still_finds_redirects`
- `bounded_search_leaves_out_far_more_common_words_but_keeps_the_rarest`

The A54 before/after measurement is still open (REM-017.2).

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
