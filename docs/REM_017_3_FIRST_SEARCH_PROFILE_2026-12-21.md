# REM-017.3 — The first search after opening (2026-12-21)

**Remediation ID / requirement:** REM-017.3 (partial, host side) / [R-017](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). **Code profiled:** `master` at `272b856d`, then the change below. Host profiling only: no phone, no A54 run.

## The observation

`docs/REM_017_2_A54_FULL_LIBRARY_2026-12-20.md`: with 75 packs (233,145 articles) installed, the first search after every app launch took 4.2–4.4 s, whatever the query. Repeat searches were fast.

## Setup

- Host: AMD Ryzen 7 5825U (16 threads), 27 GB RAM, Debian 13, Linux 6.12, NVMe. Release build.
- Library: 23 real signed article packs from the microSD card (7 chemistry, 16 earth-and-space; no image volumes), installed with `wiki-pack library-install`. 109,613 articles, 1.68 GB of packs, a 564 MB `library.sqlite`, 20 FTS5 segments. This is about half the phone's library; the disk had room for no more.
- Probe: `crates/wiki-ffi/examples/first_search_probe.rs`. It opens an `OfflineLibrary` in a fresh process and runs each query twice through `OfflineLibrary::search`, the call both apps use.
- Cold cache: root is not available, so before each run `posix_fadvise(DONTNEED)` dropped the cached pages of `library.sqlite` (it works on clean pages without root). That is a cold database file with a warm program and `packs/`.
- Numbers are medians of 5 runs, each in a fresh process. The runs agree within about 5 %.

## Findings

**1. Opening is not the cost.** `OfflineLibrary::new` took 8–25 ms cold (median 8 ms). The open-time health check takes the cached `verified` flag and does not count rows. `strace` shows no whole-file read at open.

**2. There is no one-time CPU cost in the first search.** With a warm page cache the first and second runs are the same (photosynthesis 17–32 ms against 17–27 ms). The difference between first and repeat searches is the page cache.

**3. Cold, the first search is thousands of random page reads.** One cold "photosynthesis" (573 matching articles) made about 2,400 4 KB `pread64` calls on `library.sqlite`. Cause: `Library::ranked` joined `articles` (the `fts_rowid` unique index, then the table row) and `packs` for **every** match, before `ORDER BY rank LIMIT 20` cut the list. Each match is two or three random reads in a 564 MB file. The earlier warm profile found the joins cheap; they are, once the pages are cached.

| Query (matches) | Warm repeat | Cold first, before | Cold first, after |
| --- | --- | --- | --- |
| photosynthesis (573) | 6.0 ms | 142 ms | 60 ms |
| speed of light (2,286) | 44 ms | 258 ms | 136 ms |
| mitochondria (204) | 2.6 ms | 24 ms | 15 ms |
| prime number (1,294) | 12.5 ms | 71 ms | 27 ms |

Each hit list was 20 articles. Warm repeats after the change: 2.7, 38, 1.5 and 8 ms.

**4. Segment count also matters.** FTS5 keeps one b-tree per segment, so every term costs one seek per segment. Running `INSERT INTO article_fts(article_fts) VALUES('optimize')` on a copy (22 s for this library; 20 segments to 1) cut the cold first search to 30, 117, 6.5 and 16 ms with the new statement, and to 74, 201, 11.5 and 42 ms with the old one.

## Does this explain 4.2 s on the phone?

Only in part, and this is an inference. The host reads about 2,400 pages in 140 ms (about 60 µs each). The phone has twice the articles, and flash random reads inside app storage are far slower than NVMe. At 1–2 ms a read, 2,400–5,000 reads give 2.4–10 s, which fits 4.2 s. But the phone was not measured, and a fixed 4.2–4.4 s for every query, including rare words, is flatter than this model predicts: a rare word makes far fewer reads. Something else on the phone may be constant per launch (for example first-touch of the file, or the SQLite page cache starting empty). Only a device run can tell.

## Change

`crates/wiki-store/src/library.rs`, `RANKED_SQL`: rank in the full-text index alone (a materialised CTE of rowid and bm25), then join `articles` and `packs` only for matches ranking no worse than the `limit`-th. Ties at the cut are all kept, so the final order (rank, project, page ID) and the hits are exactly the old statement's. The old statement and the new one are compared in `ranking_looks_up_article_rows_only_for_the_best_matches` (tests.rs), with a tie across the cut, and the test checks the query plan: the full-text scan must feed a materialised ranking and not drive a join per match. (Statement step counts do not show the saving, because it is page reads, so the plan is the guard.) The test also asserts that the old statement does not meet the plan check; before the change the first version of the test (a step-count guard) failed, and was replaced by the plan check because steps do not measure page reads.

Assumption: every search entry belongs to a ready pack. The open-time health check already rebuilds the index otherwise (`indexed != indexed_ready`). So the `ready` test now only guards the returned rows. It cannot change which articles are returned while the index is healthy.

`wiki-store` (391 lib tests and the integration tests) and `wiki-ffi` tests pass, with fmt and clippy clean. No `wiki-ffi` export changed, so no Kotlin regeneration.

## Options for the owner (not done)

- **Merge FTS segments after installs.** `optimize` halves the cold search again but rewrites the whole index (22 s here, and a larger write on a phone for 233k articles). A cheaper form is `INSERT INTO article_fts(article_fts, rank) VALUES('merge', N)` run in steps, e.g. after each install, or when the segment count is above a bound. It changes no results. It is a trade of install time and write volume for search latency.
- **Warm the file after open.** A background read of the FTS data pages at launch would make the first search warm. On a phone that reads hundreds of MB and competes with the foreground, and Android may evict the pages again. Not recommended unless the A54 shows reads, not CPU, dominate.
- **Larger SQLite page size.** Fewer, bigger reads, but it needs a library rebuild or `VACUUM`, and the effect on flash is unmeasured.

## What remains open

- Re-measure the first search on the A54 (a cold launch, then a device `strace` or timing split between open and first query) to see whether this change brings 4.2 s down, and whether a per-launch constant remains.
- Library of 75 packs / 233k articles on the host (this run used 109k).
- Still open under REM-017.3: GC and migration cost, library moves, update/build time, memory and disk, scrolling, current inference and thermal behaviour, and the journal/storage comparisons left open by ADR 0012.
- The 2–5 s first runs of common multi-word queries ("speed of light" is 136 ms cold here) remain the ranking cost described in `REM_017_3_WARM_SEARCH_PROFILE_2026-12-18.md`.
