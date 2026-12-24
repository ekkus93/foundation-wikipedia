# REM-021.4: the compact library schema (version 8) and its migration

Design and host evidence for [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021), after the write-path fix in [REM-021.3](REM_021_3_INGEST_WRITE_PATH_2026-12-24.md). Nothing here has been measured on the phone, no checklist box is ticked, and the pack format, the search index format and the UniFFI exports are unchanged.

## Schema

`packs` gains `id INTEGER PRIMARY KEY`; the digest stays as a unique column and every other table refers to the pack by the id. Statements still take and return digests, so no id is held outside a statement and nothing outside `wiki-store` sees one. Where two copies tie, the lower digest still wins (`ORDER BY p.digest`), and a migrated pack keeps its rowid as its id, so packs list in the same order.

| Table | Version 6 | Version 8 | Why |
|---|---|---|---|
| `articles` | rowid table; `(project, page_id, pack)`, `(pack)`, `(fts_rowid)`, `(project, wikidata_id)` | the same without `(project, wikidata_id)` | No statement reads by Wikidata item. It stays a rowid table: an install appends rows, and search joins on `fts_rowid`. |
| `titles` | rowid table; `(project, normalized, pack)` and `(pack)` | `WITHOUT ROWID` on `(project, normalized, pack)`; `(pack, page_id)` | The row is the key, so one tree goes. `(pack, page_id)` serves removal and the redirect titles of one article. |
| `images` | rowid table; `(sha256, pack)` and `(pack)` | `WITHOUT ROWID` on `(pack, sha256)`; `(sha256)` | A volume install appends to the table and a removal takes one run; only the hash index is written at random places. |
| `image_volume_of` | `WITHOUT ROWID` on `(pack, sha256)` | unchanged, integer pack | |
| `replacements` | digests | ids, `WITHOUT ROWID` | |
| `saved*`, `search_meta`, `article_fts` | | unchanged | User data and the index. |

Image hashes stay 32-byte BLOBs. `project` stays text in the rows (6 bytes, and several statements filter on it).

**A defect found on the way.** The statement that reads an article's redirect titles (`WHERE project=? AND page_id=? AND pack=?`) searched version 6's title index by `project` alone, so it walked every title in the library: 35.6 ms per article at 150,607 titles on the host. `rebuild_search` runs it once per article, so its cost grew with the square of the library; removal and restore run it for pages another pack also holds. It now searches `(pack, page_id)`.

## Sizes

Realistic library on the host, built by the version 6 code: 32 article packs (biology, computer science, maths, physics, chemistry; all version 2 packs but `physics-04` at version 1, for the update test) and 5 image volumes. 150,607 articles, 150,607 titles, 86,535 images, 287,618 image-volume rows. MB, from `dbstat`.

| Table with its indexes | Version 6 | Version 8 |
|---|---|---|
| `articles` | 59.4 | 21.1 |
| `titles` | 46.0 | 12.3 |
| `images` | 28.6 | 9.2 |
| `image_volume_of` | 34.1 | 13.4 |
| **All of the above** | **168.1** | **56.0** |
| `article_fts` (data, docsize, idx) | 658.9 | 658.8 |
| Free pages | 29.2 (7,121 pages) | 0 |
| **Database file** | **856.5** | **715.8** |

For the phone's 1.78 GB library this suggests roughly 1.1–1.2 GB after migration (estimate from these ratios and its 384 MB of free pages; not measured).

## Bytes written per install

Same method as REM-021.3 (`strace` around `install_timing`, on a copy of the library). Fresh: `chemistry-07` (68 MB). Update: `physics-04` version 2 over version 1.

| | fresh: v6 | fresh: v8 | update: v6 | update: v8 |
|---|---|---|---|---|
| Written, MB | 178.2 | 147.4 | 264.0 | 204.9 |
| – pack copy | 68.2 | 68.2 | 69.2 | 69.2 |
| – write-ahead log | 61.9 | 47.0 | 108.7 | 81.0 |
| – database | 48.1 | 32.2 | 86.0 | 54.7 |
| Syncs | 12 | 13 | 16 | 17 |
| Free pages after | 1,823 | 0 | 554 | 178 |

Apart from the pack copy, a fresh install writes 28% less and an update 30% less. What remains is mostly the search index.

## Migration

`crates/wiki-store/src/library/schema.rs`, run by `Library::open` when the tables are older than version 8.

1. Versions 1–7 are first completed to the version 6 tables.
2. It refuses, changing nothing, if the storage has less free space than the old database's used pages plus 64 MiB (`LibraryError::NoRoomToUpgrade`). On Windows the space is not asked; a full disk ends the copy with the same error.
3. The old write-ahead log is folded in (`journal_mode=DELETE`).
4. `library.sqlite.new` is written: version 8 tables, every row, and the FTS5 shadow tables copied row by row, so every `fts_rowid`, segment and merge setting is kept and no pack is read. No journal; `auto_vacuum=INCREMENTAL`; secondary indexes built after the rows. Row counts are compared before commit.
5. It is synced, then given `user_version` 8, then synced again.
6. `library.sqlite` → `library.sqlite.old`, `.new` → `library.sqlite`, with a directory sync after each, and `.old` is deleted.

**Why a copy, not an in-place rewrite and `VACUUM`.** The old database is only read, so a failure at any point leaves it as it was; there is one write of the new database instead of new tables, a log and then a vacuumed copy; and `VACUUM` builds its copy in the temporary store, which Android's SQLite keeps in memory.

**Why two renames.** Replacing a file by rename is not atomic on exFAT. If `library.sqlite` were missing after a power loss, the app would create an empty library and then delete every pack file as unknown. With two renames a complete database always exists under one of the three names, and every open first puts it in place: `.new` if its header says version 8, else `.old`.

**Measured on the realistic library** (host under load, average about 22): 13 s including the open and the search coverage count that follows a schema change; peak resident memory 50 MB; 716 MB written (the new database, once); temporary space 716 MB (the check asks for 891 MB). The next open took 0.3 s.

**Equivalence.** `examples/library_answers.rs` printed the packs, every article (hash, source pack, title and alias lookups), a sample of images, missing images, 12,424 searches with their ranks, and the saves, from the version 6 build and from the migrated library: 190,263 lines, identical.

**An index that cannot be read** (SQLite reports corruption while copying it) is left out, no article claims an entry in it, and search asks to be rebuilt. Damage in any other table fails the migration, as it would fail reads today.

**Split index (REM-021.5).** The library database has no `article_fts` then; the binding, the change counter and every `fts_rowid` are copied, the index file is untouched, and no rebuild is needed. A new index file is made with `auto_vacuum=INCREMENTAL`.

**Progress.** `Library::open_with_progress` reports (rows copied, rows in all). The apps do not see it: that needs a UniFFI export (below).

## Free pages afterwards

A new or migrated database has `auto_vacuum=INCREMENTAL`. `merge_search_index`, which the apps already call after installs and removals and on opening, now ends by releasing free pages beyond the larger of 64 MiB and a sixteenth of the file, 512 pages per step, with no lock held between steps and stoppable. Free pages under that are left for the next install.

On the host: removing 10 packs left 12 MB free (deleting only marks index entries), so nothing was released. After removing 26 of 32 packs, one merge call rewrote the index and shrank the file from 715.9 to 231.2 MB (67 MB kept free), in 13 s, writing 526 MB for the merge and release together. A `rebuild_search` leaves the whole old index free; releasing it moves the new index down and writes about its size once.

## Plans and tests

`crates/wiki-store/src/library/tests/schema.rs`:

- every statement the library ran (traced) is explained: none scans a table that grows with the library or searches one by `project` alone, apart from the coverage counts;
- every foreign key has an index, so removal never scans a child table;
- a version 6 fixture (an update that retired a version, two volumes, a removal, saves, free pages) answers the same after migrating, passes FTS5's integrity check and shrinks;
- failure of each commit, sync, rename, directory sync and removal, storage going away after each step, and the process aborting before each step and during the copy: the next open finishes and answers the same;
- the states a power loss can leave, no room, progress, an unreadable index, the split layout, a fresh library, and reclaiming.

Existing tests changed because they encoded the old layout: two that write `replacements` or join `packs` in SQL now use the id; the previous-format, schema 1 and licence-column tests now start from a real version 6 database; "version 7 returns to version 6" is now "version 7 is migrated"; the newer-library test uses 9.

## Search index format (REM-022.3): measured, not changed

31,902 articles (every fifth article pack, 288 MB of search text), inserted 256 at a time with `automerge=0`, then merged. MB.

| `article_fts` options | Index | Written, insert | Written, with merge | What stops working |
|---|---|---|---|---|
| as now (`detail=full`) | 147 | 817 | 1,170 | |
| `detail=column` | 61 | 328 | 526 | **bm25 ranking** (every rank is 0); phrase and `NEAR` queries |
| `detail=none` | 28 | 188 | 272 | the same, and column filters (`title : …`), so title search |
| `prefix='2 3'` | 309 | 1,631 | 2,390 | nothing; twice the index |
| `columnsize=0` | – | – | – | refused: not allowed with `contentless_delete=1` |

**Recommendation: keep the current format.** Dropping positions would cut the index by 59–81% and its writes by more than half, but on a contentless table bm25 then has nothing to count, so body results come in rowid order. Phrases also matter: text in scripts without spaces is searched as phrases. A prefix index serves no query the app makes. Getting a smaller index would need the app's own ranking and a full rebuild on every library.

## For the ADR (REM-021.2)

- Packs are referred to by integer id; the digest is the identity outside the database.
- The `WITHOUT ROWID` choices and which index serves which path.
- Migration by copy with two renames, and why; the free-space requirement.
- Migration is one way: an earlier app refuses the library as newer.
- `auto_vacuum=INCREMENTAL` and the release policy.
- The search index format is unchanged and why.

## Open, for the owner

- **One way.** An app build from before this cannot open a migrated library.
- **No room.** A library that cannot be migrated is not opened at all until space is freed; the apps show a storage error. The phone needs about the database's used size (about 1.4 GB) plus 64 MiB free.
- **Progress and the message** (proposal, changes the Kotlin bindings): a `LibraryUpgradeObserver { progress(done, total) }` callback on an `OfflineLibrary` constructor, and a `LibraryError` variant carrying the bytes needed and free.

## What remains for the phone

Migration time, memory, the two renames and `statvfs` through FUSE on exFAT, what the app shows meanwhile (it opens the library off the main thread, with no progress), size after migration, and REM-021.1/.6's install times and syncs.
