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

Measured on 2026-12-22 on the real app's library (49 article packs, 26 image volumes, on the SD card). Method for each run: force-stop the app; read 8 GB of image volumes with `cat` to push the library out of the operating system's file cache (`Cached` fell to about 1.3 GB of 5.4 GB RAM); launch; wait; search "speed of light" and take the app's own "Offline search found … in … ms" log line.

| Build | Wait after launch | First search (ms) |
|---|---|---|
| Release of `3e2919de` (no warm-up) | 20 s | 1,555 / 1,390 / 1,512 |
| Release of `52ce49e4` (warm-up), installed over it with data kept | 20 s | 329 / 327 / 332 |
| Same | 3 s | 311 |

The first search went from about 1.5 s to about 0.33 s. With only a 3 s wait it was just as fast, so the warm-up finishes within 3 s of launch on this library. The release was signed with the release key (certificate SHA-256 `4b4687ed…8889`); APK SHA-256 `02c307ea9dec0aeb234593753a99a5a38f3d0c88d4c15c240f8ebd2e1431d5e3`.

Not measured: a search typed before the warm-up has finished (under 3 s after launch), battery cost of the warm-up, and the first launch after a reboot.

## CI

Exact head `6556aabebf98d90fc792d5a89d4f72a23d61d03d` (contains `0cc8501d` and the REM-019.4 commits): all nine workflows passed. Rust workspace 50930077940, Android FFI bridge 50930077889, Android Rust ABI qualification 50930077921, Android install smoke 50930078044, Android record codec probe 50930078116, Desktop launch smoke 50930078166, Desktop Windows and macOS 50930078027, Pack inputs on Windows and macOS 50930078088, Platform shells 50930077944.
