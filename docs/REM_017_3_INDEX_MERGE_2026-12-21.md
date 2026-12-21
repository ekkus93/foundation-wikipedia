# REM-017.3 — Merging the full-text index after installs (2026-12-21)

**Remediation ID / requirement:** REM-017.3 (partial, host side) / [R-017](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). Follows [REM_017_3_FIRST_SEARCH_PROFILE_2026-12-21.md](REM_017_3_FIRST_SEARCH_PROFILE_2026-12-21.md), whose "Options for the owner" listed this. Owner decision 2026-12-21: merge the index after installs. Host measurements only; no A54 run.

## Design

`Library::merge_search_index(cancelled)` (`crates/wiki-store/src/library/search_merge.rs`), exposed as `OfflineLibrary::merge_search_index(observer)` (`SearchMergeResult`: segments before/after, steps, settled).

- **A separate call, not part of install.** An install only adds a segment. The apps call the merge after the last install or removal of a batch, and once after opening. One merge serves a batch of installs, and no install or UI call waits for it. (Merging inside `install` would cost per pack and hold the install call.)
- **FTS5's own `merge` command in steps** of 500 pages (about 45 ms on the host's 560 MB index), after setting `usermerge=2` once (kept in the index, so a settled library's call writes nothing). Each step is its own transaction, committed under WAL and `synchronous=FULL`. Between steps no lock is held and the thread sleeps 4 ms. Without that pause a search starved for the whole merge: a mutex does not hand over to a waiter that is not running yet. The first measured run had one search wait 16.8 s; the pause fixed it.
- **Crash safety.** A step in flight rolls back, earlier steps stay, and FTS5 records a half-done merge in its structure record. The merge never touches `articles`, `packs` or the pack files, so an install is never at risk: it is committed before the merge starts, and the merge needs the writer lock per step only. Opening does not depend on the merge.
- **Bounded cost and write volume.** The merge is log-structured: segments of a level merge into the next level, so a pack added to a settled library merges with segments of its own size and not the whole index. Hence 0.17 s after a 9.9 s install (below), not a rewrite of the library. The settled state is a few segments (1 to 4), not exactly one; `optimize` (everything into one, 22 s every time) is not used.
- **No result changes.** Tests compare every hit, order and bm25 rank (to the bit) before and after.
- **Removal.** `remove` deletes the pack's rows from the index, which FTS5 records as delete markers in a new segment; the next merge folds them in. After removing a 4.8k-article pack from a merged library, the merge found nothing to do (0 steps), so removals need no more than the same call.

### Who calls it

- **Android** (`RustOfflineLibrary.kt`): every library change (`changing`, which all installs, downloads, removals and saves go through) restarts a 5 s timer; when it fires a coroutine runs the merge on the library's I/O dispatcher, and the next change cancels a merge still running (it carries on later). `open` also schedules one. Failures are swallowed (the index stays whole). A settled library costs a no-op step and writes nothing. The Kotlin change is limited to that one file, plus the regenerated `uniffi/wiki_ffi/wiki_ffi.kt`.
- **Desktop** (`offline_packs.rs`, `pack_builder.rs`): `merge_search_soon` starts one thread (single-flight, waits 3 s) after the library is first opened, after `install_offline_packs` (once per batch, also after a failure part way), after `remove_offline_pack` and after an official download.
- **Existing libraries** (the A54's 75 packs) are merged by the same open-time call: no migration or version bump, the index just ends up with fewer segments. The open itself does not wait for it.

## Measurements (host)

Same library as the profile doc: 23 real packs (7 chemistry, 16 earth-and-space), 109,613 articles, 564 MB `library.sqlite`, 20 FTS5 segments. Release build, Ryzen 7 5825U, NVMe. Examples: `crates/wiki-ffi/examples/merge_probe.rs`, `install_merge_probe.rs`; cold cache by `posix_fadvise(DONTNEED)` as before.

**The merge of an existing library.** 20 segments to 2 (the second holds 39 of 40,027 leaf entries, so it is one in effect) in **21.0 s**, 346 steps; `library.sqlite` 564 to 572 MB. With 2,000-page steps it took 16.8 s in 92 steps. Searches run on a second thread during the merge (456 of them, the four queries below, warm cache): median 42 ms, p99 155 ms, worst 282 ms. Without the merge the same queries are 2 to 38 ms warm, so the merge makes a concurrent search slower by tens of milliseconds while it runs and never blocks it.

**Cold first search, 7 interleaved runs each, medians (ms):**

| Query | 20 segments | merged | change |
| --- | --- | --- | --- |
| photosynthesis | 38.9 | 32.5 | -16 % |
| speed of light | 105.2 | 120.4 | +14 % |
| mitochondria | 9.6 | 7.0 | -27 % |
| prime number | 19.8 | 16.9 | -15 % |

Warm repeats: 2.8 / 38 / 1.6 / 8.3 ms before and 2.5 / 36 / 1.3 / 7.6 after. 4 KB `pread64` calls in one cold run (strace): 459 / 8,576 / 260 / 1,160 before and 419 / 8,006 / 221 / 1,015 after (−5 to −15 %).

**This is a much smaller gain than the profile doc's.** That doc measured `optimize` taking the new ranking from 60 / 136 / 15 / 27 ms to 30 / 117 / 6.5 / 16 ms. On the rebuilt library the 20 segments cost only 39 / 105 / 10 / 20 ms to begin with, and merging takes off 15 to 27 % for three queries and nothing for "speed of light" (the difference there, 15 ms, is within what I saw between runs). I could not reproduce the earlier gap and do not know why. A first baseline taken just after installing, before I copied the file, read 56 / 156 / 16 / 24 ms for the same bytes, so cold numbers on this host move by 30 % with how the file reached the disk. The comparison above is the careful one (interleaved, same copy of the bytes, synced), but it says that **on this library the merge saves tens of ms per cold search and 5 to 15 % of the page reads, not half**. Reading the structure shows why: one segment already held 28k of the 50k leaf entries, and a search reads postings (the bulk of the reads for a multi-word query) whatever the segment count.

**What one more install costs on a merged library.** Remove, merge, reinstall `enwiki-earthspace-16` (4,880 articles): removal 0.76 s and nothing to merge; install 9.91 s; merge after it **0.17 s** (17 segments to 4, 3 steps). One install writes 16 segments (FTS5 flushes several per large transaction), so segments pile up quickly without a merge. The merge adds under 2 % to an install, far below the 20 s the owner was willing to accept.

## Tests (`library/tests/merge.rs`, `wiki-ffi` `official_pack_tests`)

All fast (about 1 s together). `cargo test -p wiki-store --locked`: 398 lib tests pass; `-p wiki-ffi`: 58 pass; desktop `cargo +1.90.0 test --locked --lib`: 71 pass; fmt and clippy clean.

- segments left by 12 installs are counted (the structure parse equals `count(DISTINCT segid)` over `article_fts_idx`), a merge reduces them to 2 or fewer, and every hit, order and rank is identical, `check_search(true)` is `Ready` before and after reopening;
- a pack added to a merged library joins segments of its own size (the old segment survives);
- a stopped merge (`cancelled` true) changes nothing and a later call finishes;
- an interrupted merge (a committed one-page step plus an uncommitted step dropped with the connection) leaves a library that opens, searches identically, passes the deep index check and merges on;
- searches run while a merge runs on another thread, an install after it is searchable at once;
- a merge after a removal keeps the rest searchable and identical;
- a settled library's merge call writes nothing to the index.

## A54 (owner-approved update of the everyday app)

Release APK built from a clean worktree at `a11f63ee` (SHA-256 `c9b64e9546d273d7aff9448a53de47535e6928055528a8bf837d5ef62e6988fa`, release certificate `4b4687ed…`), installed with `adb install -r` over the 86a944e4 build. `firstInstallTime` unchanged (2026-12-04). The library's 49 article packs and 26 image volumes were listed before and after; the sorted file lists match exactly.

First search after `force-stop` and a fresh launch, from the app's own "Offline search found" log line (ms):

| Query | Old app (86a944e4) | New app, before the merge | New app, merged |
| --- | --- | --- | --- |
| photosynthesis | 4,071 / 3,695 / 3,579 | 980 | 869 / 858 / 759 |
| prime number | 4,397 (REM-017.2) | – | 1,297 |
| speed of light | 4,757 (REM-017.2) | – | 5,121 |

- **Catch-up merge** on the existing library (75 packs): about 16 minutes after the first open, about 4 min 40 s of app CPU at 30 to 50 % of one core. Battery temperature stayed at 34.4 to 34.6 °C. The app stayed in front and a search during it returned normally (980 ms). `library.sqlite` grew from 1,364,488,192 to 1,367,474,176 bytes. After it the app idles at 0 % CPU and later opens trigger no further work.
- **What helped:** most of the gain on single-word and rare-term queries comes from ranking inside the index (`ca95bc3e`), about 4×. The merge adds roughly 10 to 20 % more on top.
- **What didn't:** "speed of light" is no faster (about 5 s cold, and a second search for it in the same process was also 5.5 s once before dropping to 0.5 s). The cost is the very common term "of", whose posting list must be read whatever the segment count. This needs its own fix (for example ranking phrase queries without reading common-term postings first) and is recorded as open below.

## Common-word queries (`f25ae342`)

**Cause.** bm25 weighs each query word by how many articles hold it, and FTS5 counts that by reading the word's whole index entry. On a copy of the A54's `library.sqlite` (233,145 articles, pulled with the app stopped), "of" is in 230,705 articles and "the" in 230,584. Each search for "speed of light" read about 23 MB for the title search and again for the body search (Python `sqlite3`, bytes read from `/proc/self/io`):

| Expression | Hits | Read |
| --- | --- | --- |
| `title : ("light" AND "of" AND "speed")` | 9 | 22.7 MB |
| `"light" AND "of" AND "speed"` | 20 | 25.7 MB |
| `"light" AND "speed"` | 20 | 4.0 MB |

The top five titles are the same with and without "of".

**Fix.** `Library::search_bounded` now leaves out a query word that a sample of the index finds in at least 80 % of articles, because such a word neither filters nor ranks. The sample is 8 rowid windows of 250 rowids spread over the index. Counting one word in it reads about 0.2 to 0.4 MB, and the result agrees with the full count:

| Word | Sample share | Real share |
| --- | --- | --- |
| of | 1.00 | 0.99 |
| the | 0.99 | 0.99 |
| in | 0.97 | – |
| light | 0.17 | 0.15 |
| speed | 0.04 | 0.06 |

Every word is kept when:
- all the query's words are that common;
- the sample holds fewer than 400 articles (a small library is fast anyway);
- in the any-word search, the other words match nothing.

Test: `bounded_search_leaves_out_words_in_nearly_every_article`.

### On the A54 (owner-approved update)

Release APK built from a clean worktree at `f25ae342` (SHA-256 `319237e01380e588d7aafab4350f4fd2d74cb7f82876d4d7c02ca45ce4600fc6`, release certificate `4b4687ed…`), installed with `adb install -r`. `firstInstallTime` was unchanged and the sorted pack and image-volume lists matched before and after (49 and 26).

First search after `force-stop` and a fresh launch (ms; the OS file cache is not cleared between runs):

| Query | `a11f63ee` (merged) | `f25ae342` |
| --- | --- | --- |
| speed of light | 5,121 | 1,580 / 1,443 / 1,574 |
| photosynthesis | 869 / 858 / 759 | 138 |
| prime number | 1,297 | 286 |
| theory of relativity | – | 316 |

A repeat "speed of light" in the same process took 209 ms. The results list opens with "Speed of light" (enwiki-physics-04), then "Speed of light (cellular automaton)", "A Slower Speed of Light", "Fizeau's measurement of the speed of light in air" and "Variable speed of light".

What remains of the 1.5 s is the work of weighing "light" (34,782 articles) and "speed" (13,611), about 4 MB of index on the SD card.

## What remains

- **Common-word queries.** Fixed in `f25ae342` and measured on the A54 (above): about 1.5 s cold, from about 5 s.
- **Owner decision:** whether to keep the open-time merge. Its cost is one-time per existing library (16 minutes of background work on the A54) and it bought about 10 to 20 %; after it the call writes nothing.
- Scrolling smoothness during the catch-up merge was not measured.
- REM-017.3's other open items (see the profile doc) are unchanged.
