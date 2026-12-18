# REM-017.1: scale probe replay and query-plan review, 2026-12-18

Requirement R-017 (REM-017.1): retain and replay the synthetic 500-pack / 100,000-image scale probe, and inspect query plans and regressions for install, global ranking, lookup, list, start and ownership operations. This is a host measurement on synthetic data. It sets no budgets (the owner does that in REM-017.5) and it is not phone evidence (REM-017.2).

## Setup

| | |
|---|---|
| Commit measured | `f4c01cc2` plus the probe extension in this commit |
| Build | `CARGO_INCREMENTAL=0 cargo run --release -p wiki-ffi --example scale_probe`, rustc 1.85.1, release profile |
| CPU | AMD Ryzen 7 5825U, 16 logical CPUs |
| RAM | 28 GiB |
| OS | Linux 6.12.118+deb13-amd64, x86-64 |
| Storage | NVMe, ext4 (`/home`, repo-local `./tmp`, deleted afterwards) |
| SQLite | rusqlite 0.32 bundled (libsqlite3-sys 0.30.1). Plans below were taken with the system SQLite 3.46.1 through Python on a copy of the probe database; the bundled version is one patch release older |
| Runs | One full run (n = 1). No repeats, so small differences are noise |

Command (ARCH-001's arguments plus the new fifth argument):

```
CARGO_INCREMENTAL=0 cargo run --release -p wiki-ffi --example scale_probe -- tmp/scale-run 500 100 100000 10000
```

Dataset, as in ARCH-001: 50 image volumes of 2,000 synthetic 300-byte PNG-headed images (100,000 images), then 500 article packs of 100 articles (50,000 articles, 2 images each, 60 words from a 5,000-word vocabulary), installed one at a time with `Library::install_file`. At 10/50/100/250/500 packs the library is closed, reopened and timed. `library.sqlite` plus WAL is 85 MB at 500 packs, as before.

### What the probe now adds (backward compatible)

- A fifth argument, `saved` (default 0, which keeps the old behaviour). When it is above 0, a saved-article phase runs after the last checkpoint. It saves that many articles with `Library::save_article` (2 images each, numbered above the volumes' range so they are in no volume), then times: `saved_articles` listing, `saved_article` (row lookup), `open_saved_article`, `image` for a saved-only image (volume lookup misses, then `saved_objects`), `image` for a digest nobody holds (both miss), `saved_titles_matching`, a reopen of the library, and `remove_saved_article` for 200 articles. It prints one extra JSON line with `"phase":"saved"`.
- Each checkpoint line gains `check_search_ms`: the time of `Library::check_search(false)`, which is the search-coverage count that `Library::open` also runs (REM-006). It separates that part of open time.

## Results

### Checkpoints compared with ARCH-001 (2026-12-12)

ARCH-001 did not record the hardware. Microsecond figures across the two runs are therefore indicative only; the shape across pack counts is the comparison that matters. Times are p50 / p95.

| packs | articles | open ms (ARCH-001 → now) | of which `check_search` ms | list ms (→ now) | install ms (→ now) | title µs now | article µs now | image µs now | search µs now |
|---|---|---|---|---|---|---|---|---|---|
| 10 | 1,000 | 2 → **52** | 0 | 0 → 0 | 18 → 7 | 16 / 20 (was 45 / 60) | 34 / 40 (was 99 / 126) | 23 / 29 (was 63 / 81) | 97 / 153 (was 256 / 308) |
| 50 | 5,000 | 2 → **55** | 2 | 0 → 0 | 19 → 8 | 18 / 22 | 37 / 41 | 23 / 26 | 69 / 289 |
| 100 | 10,000 | 2 → **60** | 4 | 0 → 0 | 24 → 9 | 18 / 20 | 37 / 41 | 23 / 26 | 80 / 488 |
| 250 | 25,000 | 4 → **68** | 11 | 1 → 0 | 28 → 17 | 19 / 20 | 38 / 41 | 23 / 25 | 100 / 1,485 |
| 500 | 50,000 | 6 → **91** | 23 | 3 → 1 | 19 → 11 | 19 / 21 (was 53 / 68) | 38 / 43 (was 110 / 134) | 23 / 26 (was 62 / 77) | 186 / 220 (was 500 / 733) |

- **Title, article and image lookups** are flat from 10 to 500 packs, as in ARCH-001. Index depth only.
- **Install** per pack (mean of the last 10) is flat to slightly rising: 7–17 ms for 100 articles. The 250-pack figure of 17 ms is a single-run bump; no trend is claimed.
- **Listing** is 0–1 ms for 550 packs.
- **Search** p50 stays under 0.2 ms. The p95 at 250 packs (1.5 ms) is the any-word fallback with many hits, as ARCH-001 found.
- **Open** is the regression (below).

### Saved-store phase (10,000 saved articles, 2 images each)

Run on top of the 500-pack library. 20,000 distinct saved images; 29,400 `saved_objects` rows after the removals.

| operation | p50 | p95 | notes |
|---|---|---|---|
| `save_article` | 3.2 ms | 17.2 ms | 10,000 saves in 55.1 s total, `synchronous=FULL`, fsync of staged files and directories |
| open after saves (500 packs + 10,000 saves) | 88 ms | n/a | single reopen; the same as without saves (91 ms), so saved rows add nothing measurable to start |
| `saved_articles` (list all 10,000) | 25 ms | n/a | one call; this is the app's cap (`MAX_SAVED_ARTICLES` is 10,000) |
| `saved_article` (row lookup) | 25 µs | 30 µs | |
| `open_saved_article` (row, read frame from saved-objects, re-hash, decode) | 40 µs | 48 µs | |
| `image` for a saved-only image (volume miss, then `saved_objects`) | 31 µs | 38 µs | the volume miss adds under 10 µs over a direct `saved_objects` hit |
| `image` for a digest nobody holds (both miss) | 12 µs | 13 µs | |
| `saved_titles_matching` (2 words, limit 20) | 26.1 ms | 28.3 ms | see regression 2 |
| `remove_saved_article` | 5.4 ms | 38.8 ms | each removal commits, then settles `saved_files` |

## Query plans

`EXPLAIN QUERY PLAN` on the probe database after the run (550 packs, 50,000 articles, 50,000 titles, 100,000 images, 50,000 FTS entries, 9,800 saves, 29,400 saved objects, 19,600 saved-image rows). The SQL is copied from `crates/wiki-store/src/library.rs` and `library/saved.rs`.

| query | plan |
|---|---|
| image lookup | `SEARCH i USING INDEX sqlite_autoindex_images_1 (sha256=?)`, `SEARCH p USING INDEX sqlite_autoindex_packs_1 (digest=?)` |
| image fall-through | `SEARCH saved_objects USING INDEX sqlite_autoindex_saved_objects_1 (sha256=?)` |
| article winner | `SEARCH a USING INDEX sqlite_autoindex_articles_2 (project=? AND page_id=?)`, `SEARCH p USING INDEX …packs_1`, `USE TEMP B-TREE FOR ORDER BY` (sorting the few copies of one page) |
| title lookup | `SEARCH t USING INDEX sqlite_autoindex_titles_1 (project=? AND normalized=?)`, `SEARCH p …`, temp b-tree for the few copies |
| packs listing | `SCAN packs`, temp b-tree for `ORDER BY lineage, version` (550 rows) |
| search MATCH | `SCAN article_fts VIRTUAL TABLE INDEX 0:M2` (the FTS match itself), `SEARCH a USING INDEX sqlite_autoindex_articles_1 (fts_rowid=?)`, `SEARCH p …`, temp b-tree for the rank order |
| health: readable pages | `SCAN a USING COVERING INDEX sqlite_autoindex_articles_2`, `SEARCH p …` per row, then the `DISTINCT` subquery |
| health: indexed and ready | `SCAN p`, `SEARCH a USING INDEX articles_by_pack (pack=?)` |
| health: indexed | `SEARCH articles USING COVERING INDEX sqlite_autoindex_articles_1 (fts_rowid>?)` |
| health: FTS entries | `SCAN article_fts VIRTUAL TABLE INDEX 0:` (`count(*)` on an FTS5 table) |
| health: format | `SEARCH search_meta USING INDEX sqlite_autoindex_search_meta_1 (key=?)` |
| recover: pack states | `SCAN packs` (twice: staging, then all) |
| recover: `saved_files` | `SCAN f USING COVERING INDEX …saved_files_1`, correlated `SEARCH o USING COVERING INDEX …saved_objects_1 (sha256=?)` (empty table at rest) |
| `saved_row` | `SEARCH s USING INDEX sqlite_autoindex_saved_1 (project=? AND page_id=?)`, `SEARCH i USING COVERING INDEX …saved_images_1 (project=? AND page_id=?)`, `SEARCH o USING INDEX …saved_objects_1 (sha256=?)` |
| `saved_articles` | `SCAN s USING INDEX sqlite_autoindex_saved_1`, then the same two searches per row |
| save: known object | `SEARCH saved_objects USING COVERING INDEX …saved_objects_1 (sha256=?)` |
| delete save: images, record, row | all `SEARCH … USING INDEX sqlite_autoindex_saved_1` / `…saved_images_1 (project=? AND page_id=?)`; the foreign-key cascade uses the same key |
| release unowned | `SEARCH saved USING COVERING INDEX saved_by_record`, `SEARCH saved_images USING COVERING INDEX saved_images_by_sha` |

### Scan findings

No query scans a large table to answer one lookup. Every per-request path (image, article, title, saved row, ownership checks, install's takeover) is an index SEARCH. The scans that remain are:

1. **`packs` scans** (listing, recover, staging check): 550 rows, one row per pack; inherent.
2. **The search-coverage counts at open** (`search_health_of`): three full passes over `articles` (readable-pages `DISTINCT`, `indexed_ready` through `articles_by_pack`, `indexed` through the `fts_rowid` index) plus a `count(*)` over `article_fts`. These are O(articles) by design, since they compare counts; they use covering indexes already, so there is no clear-cut missing index. They are the cost in regression 1.
3. **`saved_articles`** scans `saved` (10,000 rows at the cap) by design.

**Index changes: none.** Nothing met the bar of a clear-cut missing index, so `create_schema` is unchanged and no index test was added.

## Regressions found

1. **Open time is about 15× ARCH-001's at the same pack count.** 6 ms → 91 ms at 550 installed packs (50,000 articles, 100,000 images). Parts:
   - **Search coverage count: 23 ms at 50,000 articles** (0 / 2 / 4 / 11 / 23 ms at 1k / 5k / 10k / 25k / 50k). This is REM-006's count, linear in articles. The 2026-12-14 run (25 / 66 / 115 ms at 10k / 50k / 100k articles) used a different library shape, so its totals are not directly comparable with this table; both show open growing with article count.
   - **Pack header re-verification: the remaining ~68 ms** (REM-003). A control run with the same 50 volumes holding 2,000 images in all instead of 100,000 opened in 3 ms at 10 packs, 6 ms at 50 and 9 ms at 100. So the cost follows how much header each pack carries (objects per pack), not only the pack count: about 1 ms per 2,000-image volume against 0.08 ms per 100-article pack. This attribution is from that control run and is not a profile. A real library (about 5,000 articles per pack and large image volumes) will have much bigger headers, so this part is likely to grow on real packs.
   - The ARCH-001 caveat still holds: this is a desktop NVMe. The A54's exFAT-over-FUSE card makes every file open and header read costlier. REM-017.2 has to measure it there.
2. **`saved_titles_matching` costs 26 ms per call at 10,000 saves.** It calls `saved_articles()` (the full join, 25 ms) and filters titles in Rust, so each call is linear in saves, and the list-all join alone is almost all of it. If the UI calls it per keystroke, that is a visible stall at the cap. It is correct and the cap bounds it, but it is the one saved-store operation that is not index-driven.
3. **Saved-article removal p95 is 38.8 ms** against a 5.4 ms median. Each removal also runs `settle_saved_files` (a scan of `saved_files`, empty at rest), file deletion and fsync-level work, so the tail is plausibly filesystem work, not a query. This is a single run; it is unconfirmed.
4. **Saving is dominated by durability work, not SQL.** 3.2 ms median per save with `synchronous=FULL` and per-file and per-directory syncs. Importing many saves (migration of old saves, `migrate_saved`) should be expected at roughly 3 ms per article on this disk, far more on the card.

No regression was seen in lookup, article open, image read, listing or install.

## Recommendations

1. **Cache the open-time search health.** Persist the covered-article count and the format in `search_meta` when an install, removal or rebuild commits, and have `open` compare that cheap number instead of scanning. Keep the full count for `check_search(false)` on demand and the deep check for repair. This removes the linear 23 ms (and its growth to 46 ms at 100,000 articles) from every start. Because REM-006 chose a count check for safety, the cached value has to be written in the same transaction that changes the index, so a crash cannot leave a stale "ready".
2. **Cache or batch the header re-verification.** Record a pack's file size and mtime (or inode) next to its digest after a successful verify and re-read the header only when they change; keep the full re-verify on demand and after an import. This keeps REM-003's guarantee against a file replaced while the app was closed, at the cost of trusting size and mtime for the quick check, so the owner should decide whether that is acceptable. A cheaper step is to verify packs lazily on first read of each pack, with open only checking that the file exists as ARCH-001 did.
3. **Do not measure start on the desktop alone.** Both parts of regression 1 are per-file I/O work that REM-017.2 must measure on the A54's exFAT card with the declared v2 library.
4. **Make `saved_titles_matching` index-driven or cache the list.** Either keep an in-memory title list refreshed on save and removal, or query `saved` with `lower(title) LIKE` in SQL with a limit. This is only needed if the UI calls it per keystroke.
5. **Keep the saved phase in the probe** and rerun it after any change to open, install, saved tables or the schema, so the numbers above are reproducible.

## Not covered here

- No owner budgets exist, so nothing above is pass or fail.
- Phone, exFAT and FUSE behaviour; real article and image sizes; cold-cache numbers (the probe reopens in-process and the page cache is warm); memory use.
- Library moves, garbage collection and the real-pack migration cost (REM-017.3).

## CI and follow-up

Exact-head CI for `48418577d1ee85e569d969e95095135d8394090d` (this replay and the probe extension), all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50260626905 |
| Platform shells | 50260627024 |
| Android FFI bridge | 50260627143 |
| Android Rust ABI qualification | 50260626939 |
| Pack inputs on Windows and macOS | 50260626951 |

**Follow-up `b6ed0b5f`:** the first recommendation above is implemented, with CI recorded separately.
- `search_meta` keeps a `verified` flag. Triggers on `articles` and `packs` clear it in the transaction of any change, and every check rewrites it to its own result.
- An unchanged open skips the coverage count. The first open after a change still counts.
- The probe now also reports `reopen_ms`. At 500 article packs, the first open after a change took 189 ms and the unchanged reopen 136 ms, in the same run on a loaded machine (load average about 4).
- The remaining open time follows image-volume header size, from the REM-003 re-verification. Caching it is the owner's decision.

## Follow-up CI

| Change | Exact head | Runs (all success) |
| --- | --- | --- |
| Open-time coverage count skipped when nothing changed (`b6ed0b5f`) | `b6ed0b5f82a0d7cc391bca18105471695eb1fec8` | Rust workspace 50262299410, Platform shells 50262299352, Android FFI bridge 50262299340, Android Rust ABI qualification 50262299607, Android record codec probe 50262299292, Pack inputs on Windows and macOS 50262299382 |
| Saved-title search scans titles only (`90a40afa`) | `afdae16cc43c98e80a7b84e34fea92672bbc71c6` (includes it) | Rust workspace 50266132143, Platform shells 50266132293, Android FFI bridge 50266132229, Android Rust ABI qualification 50266132323, Android record codec probe 50266132235, Pack inputs on Windows and macOS 50266132254 |

`saved_titles_matching` now reads only the titles (Unicode-aware matching stays in Rust) and fetches each matching row by key. A new test, `saved_titles_match_every_word_unicode_aware_up_to_the_limit`, covers it.

At 10,000 saves, p50 dropped from 26.1 ms to 3.4 ms (p95 4.2 ms). That figure comes from a run on a loaded machine where listing all saves took 58 ms against 25 ms in the original replay, so the gain is likely larger.
