# ADR 0013 — How the library ingests packs and lays out its database

**Status:** Accepted. Implemented on master on 2026-12-24, before this record was written. Still the owner's to decide: where the search index lives on Android (left switched off until there are phone measurements), and whether the bytes written per install meet R-021's "small multiple". The requalification in REM-021.6 is not finished, and this record does not claim R-021 is met.  
**Date:** 2026-12-24  
**Requirements:** R-021 (REM-021.2), ARCH-001, MOBPACK-004, UPD-002  
**Amends:** [ADR 0012](0012-library-store-and-pack-format-v2.md): how an install writes the library (§2, §3), the database schema (§2) and when index segments are merged. Its decision for one library database and one library-wide index stands, as does pack format v2.  
**Amended by:** [REM-022](../REM_022_FTS_RANKING_TOTALS_2026-12-24.md): the store keeps the totals bm25 ranks with, so deleted entries no longer count in them (Consequences, "Dead entries stay longer"). Also [ADR 0014](0014-bounded-merging-during-a-batch.md): an install now merges index segments in bounded steps.

## Context

On the owner's A54, updating to the version 2 science packs took about 7 minutes a pack on average, with stalls of 14–23 minutes, for 64–76 MB article packs. The library database was 1.78 GB with a 352 MB write-ahead log, on an exFAT card behind Android's FUSE layer ([R-021](../WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021)).

The host investigation ([REM-021.3](../REM_021_3_INGEST_WRITE_PATH_2026-12-24.md)) found these causes:

- every article became its own FTS5 segment, because each batch alternated index inserts with `articles` statements and FTS5 writes its pending terms out at every savepoint;
- statement journals spilled to a temporary file (on the host; Android's SQLite already keeps them in memory);
- FTS5 rewrote a segment once 10% of it was deleted, inside whatever insert came next, and in a merged library the largest segment is nearly the whole index (the likeliest cause of the stalls, not confirmed on the phone);
- a 2 MB page cache and a checkpoint every 1,000 pages wrote the same pages repeatedly.

Apart from that, every article, title and image row and index carried the pack's 64-character digest as text.

## Decision

### 1. The library-wide index stays

One contentless FTS5 index covers the whole library, built on the device from each article as it is verified. ADR 0012 stands.

- **Per-pack indexes and query fan-out remain rejected**, including at about 540 packs. A query would run once per pack, and bm25 weighs a word by its rarity within one index, so scores from separate indexes do not compare (ADR 0012). This was not measured again.
- **A prebuilt SQLite index per pack remains rejected:** it cannot be merged cheaply into one index (ADR 0012).
- **Packs do not ship tokenised term lists.** This is **not done**. ADR 0012 named it as the fallback if indexing on the device proved too slow. The work of 2026-12-24 fixed the measured write causes in the ingest path, with no pack format change. No evidence document measures shipped term lists, so they are neither shown to help nor ruled out.

### 2. The ingest write path

`crates/wiki-store/src/library.rs` and `library/search_merge.rs`.

**Grouped index inserts.** Articles are written in transactions of 256. A batch is read, checked against its signed frame digests and decoded without holding the database. In its transaction the `articles` rows go in first; then the FTS inserts for the copies that win run one after another; then their rowids are recorded. Because the index inserts are no longer interleaved with other statements, a batch makes about one segment.

**Connection settings:**

| Setting | Value | Reason |
|---|---|---|
| `journal_mode`, `locking_mode` | WAL, `EXCLUSIVE` | as in ADR 0012: no shared-memory file through FUSE |
| `temp_store` | `MEMORY` | no temporary file on disk; set before a separate index is attached, because changing it drops that index's temporary triggers |
| `cache_size` | 32 MiB (for each database file) | the 2 MB default spilled the same pages to the log again and again |
| `wal_autocheckpoint` | 8,192 pages | a page is copied into the database once per checkpoint, and each checkpoint flushes twice |
| `journal_size_limit` | 64 MiB | one large transaction does not leave its size behind |
| `fullfsync` | on | macOS only |

**Which commits are flushed.** The connection runs at `synchronous=FULL`. These commits run at `NORMAL`:

- an install's staging commits: the pack row and its recorded replacements, title batches, article batches, image rows and the image-volume map;
- search merge steps and page-release steps.

The commit that publishes a pack is `FULL`, and so are removals (including the retirement of a replaced version), restores and every other commit.

**Why this is crash safe.** In WAL mode, `NORMAL` can lose the latest commits at power loss. It does not lose an earlier one while keeping a later one, and it does not damage the database. A staging pack is never read and is discarded on the next open, and a lost merge or page-release step is done again. The `FULL` publishing commit flushes the log up to and including itself, so a published pack has all its staged rows on disk. The pack file is synced, renamed and its directory synced before that commit.

With the search index in a separate file (§6), article batches stay `FULL`: they advance a generation in both files, and rolling back the library alone would make the two disagree and force a full index rebuild.

**FTS5 settings**, kept in the index, set by an article-pack install and by the merge call, so existing libraries get them without a migration:

- `automerge=0`: an insert or delete never merges;
- `usermerge=2`: the merge call may merge as few as two segments of a level;
- `deletemerge=40`: a segment is rewritten once 40% of it is deleted entries, not 10%.

**One merge for a batch of installs.** `merge_search_index` merges in steps of 500 pages, holding no lock between steps and stoppable. On Android (`SearchMergeSchedule.kt`) it runs 5 seconds after the last change and after opening, and never during a *batch*: one run of a folder import, or one catalog download of an article pack with the image volumes it needs. A batch schedules the merge when it ends, however it ends. An import of a single file is not a batch. **The desktop app has no batch:** it starts a merge 3 seconds after opening, an install or a removal, one at a time.

**Rejected** (measured on the host, REM-021.3):

- **A 16 MB FTS5 `hashsize`:** fewer segments, but no fewer bytes written and a 10–20 MB larger database.
- **`crisismerge=64`:** wrote less while the per-article flush remained, but left 40–56 segments for search to seek; not needed once that was fixed.
- **Batches of 1,024 articles:** a few percent fewer bytes, but one batch held the database for 10 s on a loaded host.
- **One index transaction per pack:** would block reads and searches for the whole install.

### 3. Schema version 8

`crates/wiki-store/src/library/schema.rs`; evidence in [REM-021.4](../REM_021_4_SCHEMA_COMPACTION_2026-12-24.md).

- **Integer pack keys.** `packs.id` is what every other table refers to. The digest stays as a unique column and remains the identity outside `wiki-store`. Ties between copies still go to the lower digest.
- **`WITHOUT ROWID`:** `titles` on `(project, normalized, pack)`, the key it is looked up by, so one tree goes; `images` on `(pack, sha256)`, so a volume install appends and a removal takes one run; `replacements`; and `image_volume_of`, as before.
- **`articles` keeps its rowid:** an install appends rows, and search joins on `fts_rowid`.
- **Secondary indexes:** `official_versions` (unique, official packs only), `packs_by_family`, `replacements_by_old`, `articles_by_pack`, `titles_by_pack(pack, page_id)` and `images_by_sha`, besides those the unique constraints make.
- **Dropped:** the index on `articles(project, wikidata_id)`. No statement reads by Wikidata item.
- `titles_by_pack` carries `page_id` because reading one article's redirect titles had searched by `project` alone, walking every title in the library (35.6 ms an article at 150,607 titles on the host).
- Image hashes stay 32-byte BLOBs. `project` stays text in the rows: it is short and several statements filter on it.

**Free pages.** A new or migrated database has `auto_vacuum=INCREMENTAL`. `merge_search_index` ends by releasing free pages beyond the larger of 64 MiB and a sixteenth of the file, 512 pages a step, with no lock held between steps. Pages under that are left for the next install. Removal only marks index entries deleted, so it may free little until FTS5 rewrites the segment.

**Rejected:**

- **`VACUUM` after updates and removals** rewrites the whole library. (`auto_vacuum` cannot be turned on for an existing database without one, so it came with the migration's new file.)

### 4. Migrating from version 6 to 8

`Library::open` migrates any older library (versions 1–7 are first brought to the version 6 tables).

1. It refuses with `LibraryError::NoRoomToUpgrade { needed, free }` if free space is less than the old database's used pages plus 64 MiB. A version 6 library is unchanged by the refusal; a still older one has already been brought to version 6. Windows does not ask for free space; a full disk during the copy gives the same error.
2. The old write-ahead log is folded in.
3. `library.sqlite.new` is written: version 8 tables, every row, and the FTS5 shadow tables row by row. Every `fts_rowid`, segment and merge setting is kept and **no pack is read and the index is not rebuilt**. Row counts are compared.
4. It is synced, given `user_version` 8, and synced again.
5. `library.sqlite` is renamed to `library.sqlite.old`, the new file to `library.sqlite`, with a directory sync after each, and the old one is deleted.

**Recovery.** Before opening, if `library.sqlite` is missing, `.new` is put in its place if its header says version 8, otherwise `.old`. A migration killed earlier leaves the old database, and the next open starts the copy again from the beginning.

**One way.** A build from before schema 8 refuses the library as newer.

**An index that cannot be read** (SQLite reports corruption while copying it) is left out, and search asks to be rebuilt. Damage elsewhere fails the migration.

**Progress.** `OfflineLibrary.new_reporting_upgrade` reports `(0, 0)` while the work is uncounted and then rows copied of rows in all. Android and desktop show it, and show the sizes when there is no room ([upgrade progress](../REM_021_4_UPGRADE_PROGRESS_2026-12-24.md)). This had not been run on a phone or emulator when recorded.

**Why a copy and two renames, and the alternatives rejected:**

- **Rewriting in place, then `VACUUM`:** a failure part-way would not leave the old database as it was; it writes new tables, a log and then a vacuumed copy; and Android's SQLite would build that copy in memory.
- **One rename over the old database:** replacing a file is not atomic on exFAT. If `library.sqlite` went missing at power loss, the app would create an empty library and delete every pack file as unknown.

### 5. The search index's on-disk format is unchanged

`title, body`, contentless with `contentless_delete=1`, `unicode61`, full positional detail. Measured on 31,902 articles on the host, inserted 256 at a time with `automerge=0`, then merged (MB):

| `article_fts` options | Index | Written, insert | Written, with merge | Why rejected |
|---|---|---|---|---|
| as now (`detail=full`) | 147 | 817 | 1,170 | (kept) |
| `detail=column` | 61 | 328 | 526 | every bm25 rank is 0, so body results come in rowid order; no phrase or `NEAR` queries |
| `detail=none` | 28 | 188 | 272 | the same, and no column filters, so no title search |
| `prefix='2 3'` | 309 | 1,631 | 2,390 | twice the index, for a query the app does not make |
| `columnsize=0` | – | – | – | SQLite refuses it with `contentless_delete=1` |

Phrases matter: text in scripts without spaces is searched as phrases. A smaller index would need the app's own ranking and a rebuild of every library.

### 6. Where the database lives on Android

The database stays with the packs, in the location the user chose. `Library::open_with_search_dir` can keep **only the search index** in another directory ([REM-021.5](../REM_021_5_DATABASE_LOCATION_2026-12-24.md)). It is **off**: neither app calls it, `wiki-ffi` does not export it, and the Android wiring is only a design.

The index is the largest part of the database, is rewritten by merges and can be rebuilt from the packs. The two files carry a random binding and a generation; if they disagree, the index is emptied and search needs a rebuild. Nothing else depends on it.

**Rejected:**

- **The whole database on internal storage:** if app data were cleared or another card inserted, saved articles and pack records would be lost, and opening an empty database over a full card would delete its packs.
- **The same with a manifest on the card to rebuild from:** the manifest would duplicate the authoritative tables, need its own crash protocol, still be written to the card, and need new pack adoption and recovery rules.

**Owner decision, 2026-12-24** (recorded under REM-021.5 in the remediation TODO): leave it off; land the ingest fix first, measure the A54 with the library on the card and on internal storage, and decide with those numbers. Costs if it is switched on: a full index rebuild after a mismatch or after a kill between the two files' commits (rebuild time on the A54 is not measured), about 1.5 GB of internal storage, and a gain that is not measured. The only A54 comparison so far moves the packs and the whole database together (§7), so it does not measure this option.

## Measured results

### Host (Linux, shared and often loaded; bytes and syncs by `strace`)

Write-path fix, still on the version 6 schema: a base of 25 version 1 science packs (648 MB database), installing a 62 MB pack or updating a 69 MB one.

| | Fresh: before → after | Update: before → after | Five updates with a merge after each: before → after |
|---|---|---|---|
| Written, MB | 479 → 189 | 584 → 252 | 4,311 → 1,594 |
| Temporary file, MB | 194 → 0 | 207 → 0 | 1,091 → 0 |
| Syncs | 88 → 12 | 91 → 16 | 651 → 73 |

Search results after the five updates were bit-identical between old and new code (15 queries, both term modes, 900 hits).

Schema 8, a different base (32 article packs and 5 image volumes, 150,607 articles):

| | Version 6 | Version 8 |
|---|---|---|
| Database file, MB | 856.5 | 715.8 |
| of it `articles`, `titles`, `images`, `image_volume_of` with indexes | 168.1 | 56.0 |
| of it the search index | 658.9 | 658.8 |
| Fresh install of a 68 MB pack, written MB | 178.2 | 147.4 |
| Update with a 69 MB pack, written MB | 264.0 | 204.9 |

- Migrating that library took 13 s (load average about 22), 50 MB peak resident memory, 716 MB written. Packs, articles, a sample of images, saves and 12,424 searches with their ranks printed identically before and after (190,263 lines).
- Removing 26 of 32 packs and merging once shrank the file from 715.9 to 231.2 MB, writing 526 MB.
- On the version 6 schema, installing all 49 article packs into an empty library took 668.6 s, left 35 segments, and one merge of 41.3 s left 2 ([REM-022.3](../REM_022_3_FULL_LIBRARY_SEARCH_2026-12-24.md)).

### Galaxy A54 ([REM-021.6](../REM_021_6_A54_INSTALL_TIMING_2026-12-24.md))

Side-by-side test app (debug Kotlin, release Rust), not the real app or its library. **Each figure is one run.** Ten biology packs of 70–77 MB, minutes a pack. The merge after a batch is not included for the builds after the first; the first merged between packs, so its merge work is in its figures.

| Build, library location | Fresh | Update (version 2 → 3) |
|---|---|---|
| Before both fixes (`b75896a8`), card | 0.81 | 3.8 (8 of 10; 2 failed) |
| No mid-batch merge and write fix (`1278d535`), card | 0.68 | 1.07 |
| Also schema 8 (`ab7ef30d`), card | 0.69 | 0.84 |
| Also schema 8 (`ab7ef30d`), phone storage | 0.20 | 0.23 |

- For the schema 8 build on the card the ten updates took 505 s, then 163 s of merging; 2.7 GB was written during the batch and 0.9 GB in the merge (bytes passed to write calls, pack copies included).
- With `1278d535` on the card, the other 39 packs installed into the ten-pack library in 55.9 min (median 73 s, longest 162 s), then merged for 12.9 min. No stall like the 14–23 minutes appeared. About one pack in three took 104–162 s against 36–85 s for its neighbours; why was not established.
- Migrating that 49-pack library took 10.2 min (database 1,790 MB and a 67 MB log before, 1,201 MB after; `VmHWM` about 230 MB before and 297 MB during).

**Not measured:** updates into a full 49-pack library with any build (the case R-021 started from); a fresh 49-pack import into an empty library; installs on schema 8 at 49 packs; removal; syncs; cold search after a restart; times with the screen off or the app in the background; a migration that is backgrounded or killed; the power-loss and repair reruns; the real app's import and upgrade; the separate search index, on host or phone. The cause of the old build's two failed updates was not investigated.

## Consequences

- **More segments during a big import.** Nothing merges until the batch ends (about 30 in the middle of a five-pack batch on the host), so searches made meanwhile seek more. FTS5's crisis merge still bounds 16 a level. A process killed mid-batch merges after the next open.
- **Dead entries stay longer.** Up to 40% of a large segment can be deleted entries before it is rewritten, so the database can be larger and reads longer for a while; the rewrite, when it comes, still costs the size of that segment. They do not count in bm25's totals, which the store keeps itself (REM-022).
- **Higher peak memory.** The page cache may use 32 MiB (64 MiB with a separate index); host process peak during installs went from 26 MB to about 60 MB.
- **The upgrade is long and can restart.** There is no foreground service. Android may freeze or kill a backgrounded app, and a killed migration starts again. The progress bar can stand still for minutes.
- **No room means no library.** A library that cannot be migrated is not opened until space is freed; the old database is kept. An app build from before schema 8 cannot open a migrated one.
- **Bytes written per install.** On the host the write fix left about 3–4 times a pack's bytes for one pack and 5 times for a batch with merging (version 6). The later single-pack figures on schema 8, on a different base library, are about 2.2 times (fresh) and 3 times (update); the batch was not measured again. **The owner has not yet judged** whether this is R-021's "small multiple".
- **The free-page bound covers free pages only,** not deleted entries still inside index segments.

## Open

- Owner: the search index's location on Android, after phone measurements.
- Owner: the write budget and the A54 time budgets.
- REM-021.6: the measurements listed as not measured.
