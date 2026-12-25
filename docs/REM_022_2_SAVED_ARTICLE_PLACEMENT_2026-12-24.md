# REM-022.2: where a saved article appears in search results

Date: 2026-12-24. Requirement: [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022).
Closes the leftover in [REM_022_2_TITLE_CANDIDATES](REM_022_2_TITLE_CANDIDATES_2026-12-24.md).
Host work only: nothing was run on the phone, and no checklist box is ticked.

## What was wrong

`OfflineLibrary::search` (`wiki-ffi`) added saved articles to the pack
results itself. Each saved title containing every word of the query (as
substrings) and not among the results returned **for that limit** was inserted
before the first result of a lower title class. Since the ordering change,
results below the first three classes are ordered by weight, not class, so:

- A short saved "Water bottle" (beginning with the query) went to place 3,
  above a long "Heavy water" (only holding it) and every longer title
  beginning with "water".
- A saved article that a pack holds, ranked past the limit, was treated as one
  no pack holds: it jumped to place 3 of the 20, with no pack recorded. The
  list for 20 was then not the start of the list for 100.

## The rule now

`Library::search_with_saved` (`library/saved_search.rs`) does the whole merge;
`wiki-ffi` only supplies the saved rows.

1. A page a ready pack holds is ranked as the pack has it. Saving it does not
   move it. If the pack's title lacks the query's words (renamed since), it is
   ranked under the saved title.
2. Any other saved article whose title holds every word is ranked among the
   packs' title matches: same classes, and the same weight of length, form and
   title words. It has one name and is never a redirect match. So it comes
   first only if it is the query or if its weight puts it there with no pack
   article named by the query.
3. A matching saved article not listed by 1 or 2 is appended after everything
   else, if there is room: a title holding the query only as parts of words
   ("zyzz"), or a pack article the pack results leave out.
4. Saved candidates are outside the 100-candidate bound. One result per page;
   a shorter list is the start of a longer one. The fall back to "any word"
   still depends on the packs alone; saved titles with every word come first
   there.

A hit's `pack` is the pack holding the page, empty only when none does (as
`article_pack` reports), including for renamed pages.

## The length of a saved article is an estimate

The saved row records the compressed record's size, not its word count.
Reading the record would add a file read per matching saved article to every
search, so the body is taken to hold `(record_bytes − 1,000) / 9` words,
capped like any article at 8,191.

Fitted to the 155,145 pack articles of a library copy from 2026-12-15 (frame
bytes against the index's body token count). It is rough: the median error is
a factor of 1.47, 52% are within 1.5 times and 70% within 2 times. Articles
saved from Wikipedia itself were not measured. An exact count needs a column
in `saved`, which is a schema change and was not made.

## Cost

No schema, pack format or UniFFI change; pack ranking statements are
unchanged. One new statement, a pack's title for a page (`HELD_SQL`, an index
search, checked by `every_title_statement_searches_an_index`), runs for each
saved title holding every word that is not already a candidate.

Bytes read by the first search after opening (`rchar`), on a test library of
3,003 pack articles, with a temporary test run on the old and new code:

| Saves | Query | Before | Now |
|---|---|---|---|
| none | water; water accord; water accord 7; zzzz | 82,037; 217,205; 204,917; 82,037 | the same within 2 bytes |
| 50 no pack holds | the same four | 90,232; 221,304; 209,016; 86,136 | the same within 1 byte |
| 50 that a pack holds | water; zzzz | 90,234; 86,138 | the same |
| 50 that a pack holds | water accord | 225,402 | 249,978 |
| 50 that a pack holds | water accord 7 | 213,114 | 237,690 |

The increase is 24 KB for 50 matching saves past the candidate bound (about
0.5 KB each). The full library was not measured.

## Tests

`title_order_tests` in `crates/wiki-ffi/src/android.rs`: weight placement of
saves no pack holds; saving a pack article changes neither list; the named
article stays first and lists are prefixes of longer ones; any-word fall back,
part-word match and renamed page. The first commit holds the tests, three of
which failed before the fix.

## Not covered

- The app on a phone.
- At most 500 matching saves are considered, the first by project and page ID,
  as before.
- A saved title is matched with its accents ("mobius" does not find a saved
  "Möbius strip" that no pack holds), as before.
- Redirect names a saved article's record holds are not searched.
