# REM-022.1/.2: a search naming an article returns it first (host work)

Date: 2026-12-24. Requirement: R-022. No checklist box is ticked by this work.

## Defect

Measured on a copy of the owner's 233,145-article library (R-022): among the
articles whose title holds a one-word query, the main article ranked last or
near last ("DNA" 286th of 286, "Water" 509th of 511, "Cell (biology)" 785th of
795), and only `limit` rows (at most 100) were kept. FTS5's bm25 divides by the
length of the whole row, title and body, so the longest article ranks last.
`wiki-ffi` moved an exact title first only among the rows already kept.

## Regression

Commit `test(rem-022)`, failing before the fix:

- `crates/wiki-store/src/library/tests/title_ranking.rs`: hundreds of short
  articles with the word in the title and a 3,000-word main article, limit 10.
  Cases: exact title in any case, redirect title, titles beginning with the
  query, a disambiguated title's base, several words, underscores, accents, a
  query naming no article, one page held by two packs, a pack not `ready`.
- `crates/wiki-ffi/src/android.rs` (`title_order_tests`): the same through
  `OfflineLibrary::search`, with saved articles while pack hits fill the limit.

Before the fix 4 of the 6 library tests and the `wiki-ffi` test failed (for
example, "water" listed "Water accord 0" to "9" and not "Water"). The two that
passed guard behaviour that must not change.

## New order

`Library::search_bounded` with every word required (what both apps run first),
title stage in `library/title_search.rs`:

1. a title equal to the query (case, underscores and spacing ignored);
2. a redirect title equal to the query;
3. a title holding exactly the query's words (any order; accents and
   punctuation as the index ignores them);
4. "query (…)";
5. a title beginning with "query ";
6. other titles holding every word;
7. then body matches, as before, ranked by bm25.

Within a class: fewest title words, then the longer article, then title. One
result per page, never more than `limit`.

The `titles` index is case-sensitive after the first letter, so up to four
spellings are looked up (as typed, lower case, upper case, each word
capitalised). Other spellings (for example "mRNA" typed "mrna") are still found
by the full-text title match, which ignores case.

"Longer article first" is a chosen stand-in for prominence among titles of
equal standing. bm25 is no longer used for title matches.

`wiki-ffi` no longer re-sorts the hits. A saved article is inserted before the
first hit of a lower class (`title_match`), then the list is cut to `limit`.
Up to 500 matching saved titles are considered. The desktop app
(`desktop/src-tauri/src/offline_packs.rs`, `search_installed`) and the Android
app call this same method and keep its order. The any-word fallback
(`TermMatch::Any`) is unchanged, as are the common-word and ubiquitous-word
rules for body search.

## Query plans and cost

From `every_title_statement_searches_an_index`:

| Statement | Plan | Bound |
| --- | --- | --- |
| installed projects | `SCAN packs USING INDEX packs_by_family` | one row per pack |
| exact or redirect title | `SEARCH t USING INDEX sqlite_autoindex_titles_1 (project=? AND normalized=?)`, `SEARCH p` by digest, temp B-tree for `ORDER BY` | 4 spellings per project; one row per pack holding the title |
| title prefix | `SEARCH titles USING INDEX sqlite_autoindex_titles_1 (project=? AND normalized>? AND normalized<?)` | 400 rows per spelling and project |
| a page's copy | `SEARCH a ... (project=? AND page_id=?)`, `SEARCH p` by digest, `SEARCH d USING INTEGER PRIMARY KEY` | only for rows above |
| title matches | `SCAN article_fts VIRTUAL TABLE INDEX 0:M2`, `SEARCH d USING INTEGER PRIMARY KEY` | one length record per title match |
| an entry's article | `SEARCH a USING INDEX sqlite_autoindex_articles_1 (fts_rowid=?)`, `SEARCH p` by digest | `limit`, plus entries of packs still installing |

The title-match statement replaces the old bm25 title ranking. It grows with the
number of title matches as that did: bm25 reads the same length record for each
match, and this does not compute bm25. It holds 24 bytes per match while sorting
them. Times and bytes read on the full library were not measured.

Correction (2026-12-24): the table's "400 rows" was wrong. The code stopped the
prefix scan at the first `limit` articles in byte order, so the alphabet chose
which longer titles were listed. The scan and the order below the first three
classes were replaced; see
[REM_022_2_TITLE_CANDIDATES](REM_022_2_TITLE_CANDIDATES_2026-12-24.md).

## Not changed

Database schema, FTS table definition, pack format, UniFFI exports (including
doc comments, so the Kotlin bindings stay valid), `Library::search` and
`RANKED_SQL`. No existing test was changed.

## Remaining

- The recorded query set in the app on the A54 (REM-022.1 and the acceptance).
- Search cost, cold and warm, and any index change (REM-022.3).
- Redirect navigation and lock contention (REM-022.4/.5).
- The "begins with" classes compare accents, so for a query typed without them
  an accented title beginning with it counts as an ordinary title match. The
  accented article itself still comes first (class 3).
