# REM-017.3: warming the search index's length records after opening (2026-12-21)

## What was slow

After the common-word fix (`f25ae342`), "speed of light" still took about 1.5 s as the first search after a launch on the A54, against 209 ms for a warm repeat and 138 ms for "photosynthesis".

The library database was copied from the real app on the A54 (read-only, app not running: 233,145 articles, 75 packs, 1.4 GB) and the search's statements were replayed on the host, counting SQLite's file reads with `strace`:

| Statement | Read |
|---|---|
| Index entries for "speed" / "light" alone | 0.18 MB / 0.33 MB |
| Title pass, `title : ("speed" AND "light")` | 0.67 MB in 163 reads |
| Body pass, `"speed" AND "light"` | **3.47 MB in 846 reads** |

The two words match 5,516 articles together. bm25 reads every matching article's length record from `article_fts_docsize`, and that table's 850 pages (3.5 MB) are spread through the whole file (842 separate runs of pages, from page 18 to page 318,907), so the body pass read 846 of them, one random 4 KB read each. On the phone's SD card that is about a second; once those pages are in the operating system's cache the same search took 209 ms.

Making the table contiguous would need a `VACUUM` of the whole 1.4 GB database, which is too slow and needs as much free space again on a phone.

## Change

`Library::warm_search` (`crates/wiki-store/src/library/search_warm.rs`) reads every length record, in steps of 4,096 rows with no lock held between steps, and then the term index (`article_fts_idx`, 1.4 MB) that a query uses to find a word's entries. It changes nothing, stops between steps when asked, and does nothing while search needs a rebuild. On the host copy it read 4.9 MB in 1,196 reads.

Both apps call it on a background thread right after opening the library, before the index merge, through the new `OfflineLibrary::warm_search_index` export (Kotlin bindings regenerated):
- Android: `RustOfflineLibrary.warmSearch()`, on the library's maintenance scope, stopped when the library closes.
- Desktop: `warm_search` in `offline_packs.rs`, on its own thread.

## Tests

- `warming_search_reads_every_length_record_and_changes_no_answer` (wiki-store, committed first, failed to compile without the method): 800 articles; a stopped call reads nothing; a full call reads all 800 length records and some term-index rows; three searches give the same answers before and after; an empty library reads nothing.
- The FFI test `search_state_check_and_rebuild_through_the_exported_api` checks the export: stopped, then a full read, and the same search answer.

## On the A54

To be measured with a release build that contains this change: the first "speed of light" after a launch, against about 1.5 s before.

## CI

Recorded after the push.
