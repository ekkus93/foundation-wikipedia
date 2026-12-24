# REM-021.3: what installing a pack writes (host)

Host measurements and the fix for [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021). Covers the host part of REM-021.1 and REM-021.3. Nothing here has been measured on the phone, and no checklist box is ticked.

## Setup

- Base library: 25 version 1 science packs (all but `maths-06`), installed and merged: 648 MB database, one index segment.
- Fresh: install `maths-06` (62 MB). Update: `physics-04` version 2 (69 MB). Batch: five updates, `maths-01`…`05`, with the app's merge after each (`install_timing after-each`).
- Bytes and syncs from `strace` (`write`, `pwrite64`, `fsync`, `fdatasync`) on a copy of the base. Linux, shared and often heavily loaded host, so times are indicative only.
- Tool: `crates/wiki-store/examples/install_timing.rs`.

## Before and after

| | fresh: before | fresh: after | update: before | update: after | batch of 5: before | batch of 5: after |
|---|---|---|---|---|---|---|
| Written, MB | 479 | 189 | 584 | 252 | 4,311 | 1,594 |
| – of it, the pack copy | 62 | 62 | 69 | 69 | 318 | 318 |
| – temporary file | 194 | 0 | 207 | 0 | 1,091 | 0 |
| – write-ahead log | 128 | 73 | 174 | 102 | 1,555 | 709 |
| – database | 96 | 54 | 134 | 80 | 1,347 | 566 |
| Syncs | 88 | 12 | 91 | 16 | 651 | 73 |
| Seconds, no `strace` | 8.5–10.8 | 5.3–5.5 | 10.5–13.5 | 5.9–6.0 | not compared | not compared |
| Database after, MB | 660 | 664 | 667 | 668 | 894 | 761–781 |
| Free pages after | 71 | 786 | 647 | 528 | 50,386 | 2,552–7,488 |

- The database before each run is 648 MB with 3,269 free pages.
- Longest time one article batch held the database during an update: about 0.3–0.4 s (one outlier of 2.6 s in one of four runs). Publishing held it under 0.12 s and removing the old version under 0.21 s.
- Process peak memory: 26 MB before, about 60 MB after (the page cache).
- Search results on the real library after the five updates are bit-identical between the old and new code: 15 queries, both term modes, 900 hits with their ranks.

## Causes

- **A segment for every article (the largest defect found).** SQLite opens a savepoint for a statement that could fail part way, and FTS5 writes its pending terms out as a segment at every savepoint. Each batch alternated index inserts with `articles` inserts and updates, so every article became its own segment, which FTS5 then merged again and again. A test install of 40 articles left 10 segments after crisis merges.
- **The temporary file was the statement journal.** Its writes were 47,318 pairs of a 4-byte page number and a 4,096-byte page, in one file. `temp_store = MEMORY` removes it.
  - Refuted for the phone: `libsqlite3-sys` builds Android's SQLite with `SQLITE_TEMP_STORE=3`, so Android never wrote this file.
- **Delete-merges rewrote the whole index.** A contentless delete only marks an entry. FTS5 rewrites a segment once 10% of it is marked, inside whatever insert comes next. In a merged library the largest segment is nearly the whole index, and three packs of 25 are over 10%.
  - This is the likeliest cause of the phone's 14–23 minute stalls: the work grows with the library. Not confirmed on the phone.
- **Small page cache and frequent checkpoints.** The 2 MB default cache spilled the same pages to the log repeatedly, and a checkpoint every 1,000 pages copied them into the database each time, with two syncs.
- **Removing the old version is cheap** on the host (under 0.21 s). Per-article deletes are not a main cost; their tombstones are, through the delete-merge above. Removal on its own was not measured.

## Changes, and what each was worth

Written MB (syncs). Each row adds to the one above.

| Change | fresh | update | batch of 5 |
|---|---|---|---|
| Before | 479 (88) | 584 (91) | 4,311 (651) |
| `temp_store = MEMORY` | 285 (88) | 377 (91) | – |
| `cache_size` 32 MB | 267 (88) | 348 (91) | – |
| Staging commits at `synchronous = NORMAL` | 267 (49) | 348 (53) | – |
| `wal_autocheckpoint` 8,192 pages, `journal_size_limit` 64 MB | 240 (16) | 312 (17) | 2,896 (107) |
| Index inserts grouped, one segment per batch or so | 223 (15) | 302 (19) | 2,866 (103) |
| `deletemerge` 40 | 223 (15) | 302 (19) | 1,878 (91) |
| `automerge` 0 | 189 (12) | 252 (16) | 1,594 (73) |

- Grouping the inserts matters more than its row suggests: it cut the time each batch holds the database from about 2 s to about 0.3 s (measured under different loads).
- The same grouping now applies where `settle_winner` re-indexes pages (a pack restored after its file was missing), which had the same per-article flush.
- The merge settings are kept in the index itself and are set by an install and by `merge_search_index`, so existing libraries get them without a migration.

## Rejected

- **A larger FTS5 `hashsize` (16 MB):** fewer segments (5 instead of 12 after a fresh install), but no fewer bytes (193 and 264 MB against 189 and 252) and 10–20 MB more database.
- **A higher `crisismerge` (64):** with the per-article flush still in place it wrote less, but left 40–56 segments for search to seek. Not needed once the flush was fixed.
- **Batches of 1,024 articles:** a few percent fewer bytes, and one batch held the database for 10 s on a loaded host.
- **One index transaction per pack:** would block reads and searches for the whole install.
- **`VACUUM` or `auto_vacuum` to reclaim pages:** `VACUUM` rewrites the whole library; `auto_vacuum` cannot be turned on without one. Left to the schema task. Free pages are reused by later installs.

## Crash and power-loss safety

- The database stays in WAL mode at `synchronous = FULL`. Only an install's staging commits (pack row, titles, article batches, image rows) and search merge steps run at `NORMAL`.
- In WAL mode, `NORMAL` can lose the latest commits on power loss, never an earlier one without the later ones, and cannot damage the database. Staging rows are discarded on open anyway, and a lost merge step is merged again.
- The publishing commit is `FULL`, which flushes the log up to and including itself, so a published pack has all its staged rows on the disk. Removals and every other commit are also `FULL`.
- **Separate index file** (`open_with_search_dir`, REM-021.5): article batches stay `FULL`. They advance a generation in both files, and a roll-back of the library alone would leave the files disagreeing and force a full index rebuild. The index file is always `FULL`. Pack-row, title and image commits touch only the library and stay relaxed.
- `temp_store` is set in `open` before `search_split::attach`, whose temporary triggers a later change would drop.
- Every article is still checked against its signed frame digest. No schema or pack format change, and no public API or UniFFI change.

## Trade-offs

- With `automerge` off, segments collect until the merge call: up to about 30 in the middle of a five-pack batch (FTS5's crisis merge still bounds 16 per level). Searches made mid-batch seek more segments. Both apps merge after installing; Android waits for the batch to end.
- With `deletemerge` 40, up to 40% of a large segment can be dead entries before it is rewritten, so the database and reads of it can be larger for a while. When it is rewritten, the cost is still the size of that segment, about once for every 40% of churn instead of every 10%.
- The page cache may use up to 32 MB (64 MB with a separate index file).

## Regression tests

`crates/wiki-store/src/library/tests/ingest.rs`, run on every platform without `strace`:

- temporary data in memory, cache, checkpoint and log limits;
- which commits are `NORMAL` and which `FULL`, for install, update and removal, and with a separate index file;
- the flush setting is restored after a failed install;
- one segment per batch, none merged by an install;
- an update of a fifth of a merged library does not rewrite its large segment;
- search results are the same after a merge and, in hits and order, after a rebuild, and database size stays bounded over repeated updates.

A rebuild moves ranks in their last digits after an update, because deleted entries stay in bm25's average length until then. This was so before the change.

## What remains

- **Schema (REM-021.4):** 64-character text digests in every key and rows landing at random places in large B-trees are most of what is still written to the database and log; reclaiming free pages needs a migration.
- **Phone (REM-021.1, REM-021.6):** times, syncs through FUSE to exFAT, whether the stalls are gone, memory use, and the separate-index configuration (not measured on the host either).
- **R-021's target:** the host now writes about 3–4 times a pack's bytes for one pack and 5 times for a batch with merging. Whether that is an acceptable "small multiple" is the owner's call.
