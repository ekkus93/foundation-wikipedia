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
