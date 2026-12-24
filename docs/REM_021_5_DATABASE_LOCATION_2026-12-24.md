# REM-021.5: where the library database lives

Design and Rust capability for [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021). Android still opens the library as before; nothing on any phone changes until the wiring below is decided. REM-021.5 stays unchecked.

## The problem

On the owner's A54 the whole library is on an exFAT card behind Android's FUSE layer. `library.sqlite` was 1.78 GB with a 352 MB write-ahead log; every page write and sync of it goes through FUSE. The search index is 86% of the database (measured on a host library, R-021).

## What exists today

### Layout (`Library::open`, `crates/wiki-store/src/library.rs`)

`open` takes one root and keeps everything under it: `library.sqlite` (and its WAL), `packs/`, `images/`, `incoming/`, `saved-objects/`. `wiki-ffi` opens it at `<data dir>/library/`, with `library-holding/` beside it (`OfflineLibrary::open_with_keyring`, `crates/wiki-ffi/src/android.rs`). `OfflineLibrary`'s only constructor takes that one data directory.

Android's data directory is `<storage>/offline-library` (`LibraryLocation.kt`): the app's private folder on internal storage, or on a removable card. Bookmarks, reading history and chat history are **not** in it: they are in `noBackupFilesDir/chat-history` on internal storage (`RustReaderState.kt`) and are outside this change.

### What ties the database to the files beside it

| Database | Files | If the row is lost and the file kept |
| --- | --- | --- |
| `packs` (with state), `replacements` | `packs/`, `images/` | `recover()` **deletes** every `.wpack` that has no row |
| `articles`, `titles`, `images`, `image_volume_of` | offsets into pack files | rebuildable only by re-reading each pack (an install, not implemented as a repair) |
| `saved`, `saved_images`, `saved_objects`, `saved_files` | `saved-objects/` | the object files remain, but which are saves, their titles, times and images is gone |
| `article_fts`, `articles.fts_rowid`, `search_meta` | none | rebuilt from the packs by `rebuild_search`, with no network |

A row whose file is gone is kept: `recover()` marks the pack `missing` (or `untrusted`, or `damaged`), and importing the same pack restores it (REM-005).

The first row of the table is the hazard for any design that moves the whole database: an empty database opened over a full card (app data cleared, another phone, a different card) would delete every pack on it.

### Library move

`LibraryLocation.move` closes the library, copies the whole `offline-library` folder through `offline-library.moving`, checks each file's SHA-256, renames it into place, opens the copy to verify it, switches the preference and deletes the old copy. A journal in preferences finishes or undoes an interrupted move. It refuses a target that already has a library folder.

That last point matters here: **the app has no way today to adopt a library that is already on a card.** The chosen location is a preference, changed only by a move or "Start over on phone storage". So moving a card to another phone, or clearing app data (which resets the preference to internal storage), does not bring the card's library up in the app, whatever this design does. Android also deletes an app's private folders, including the one on the card, on uninstall (the storage screen says so); whether "Clear storage" does the same on the A54's card was not verified.

## Options

| Option | On the card | On internal storage | Lost if internal data is lost or the card moves | Verdict |
| --- | --- | --- | --- | --- |
| A. Whole database internal | packs, images, saved objects | everything | **saved articles**, pack rows and states; `recover()` would delete the card's packs | rejected |
| B. Whole database internal, with a card-side manifest to rebuild it | files and a manifest | everything | nothing, if the manifest is complete and current | rejected: the manifest duplicates the authoritative tables, needs its own crash protocol, is written to the card anyway, and needs new pack-adoption and `recover()` rules |
| C. **Only the search index internal** | files and `library.sqlite` with every authoritative table | `search-index.sqlite` | the search index only, rebuilt from the card | **recommended** |
| D. Leave it all on the card and only fix ingest (REM-021.3/.4) | everything | nothing | nothing | the fallback if C's costs below are not accepted |

## Recommendation: C

The index is the largest part (86%), the part FTS5 rewrites repeatedly while merging, and the only part that is purely derived. Moving it moves most database writes off the card without moving anything a person cannot get back.

What this does **not** do: it does not reduce the bytes written (REM-021.3 and .4 do), and the speed gain on the A54 is **not measured**. REM-021.6 should measure it before it is called a fix.

### Answers

**App internal data cleared, or card moved to another phone.** Only the search index is lost. Saved articles (rows and objects), packs and their states stay together on the card and can never disagree because of the split. The index is rebuilt from the card alone by `rebuild_search`. Until then search is refused (`NeedsRebuild`); reading, links, title lookup and saved articles work. (Subject to the adoption gap above, which exists today. Bookmarks and history are on internal storage today and are lost either way.)

**A different card is inserted.** The library database records a random 64-bit binding and a generation; the index file records the same two. A temporary trigger advances both generations on every change to which articles are indexed. On open, the index is used only if the library has no index table of its own and both values match; otherwise it is emptied, every `articles.fts_rowid` is cleared, a new binding is written to both, and search reports `NeedsRebuild`. This also covers:

- a crash or power loss between the commits of the two files (SQLite in WAL mode does not commit attached files atomically);
- an index file restored from an older copy;
- the library having been opened without the split in between (that open creates its own index table, or finds the marker and creates one).

A missing index file is the same case. A file SQLite reports as corrupt or not a database is deleted and recreated. If the index directory cannot be used at all, the open fails before anything is recovered or removed.

**Backup.** No change: Android backup and device transfer are disabled for everything (`data_extraction_rules.xml`).

**Library move.** The index is not part of the library folder, so it is not copied. If the app keeps one index directory across locations, the moved library's binding still matches and nothing is rebuilt.

**Repair.** `rebuild_search` builds the new index in the index file and swaps it there. `verify_files` and pack restore are unchanged. `check_search` checks the index file.

### Costs the owner should weigh before it is switched on

1. **A mismatch costs a full rebuild.** Rebuild time at 49 packs on the A54 is not measured; expect a long foreground job, probably hours. It restarts from the beginning if the process dies.
2. **A kill between the two commits also costs a full rebuild.** Installs commit in batches, and each commit now ends in two files. The A54 has killed this app for memory during a long import before. Today such a kill costs only the pack being installed.
3. **Converting the existing phone library** drops the index in `library.sqlite` and needs a rebuild. The pages it frees stay in the file until REM-021.4 reclaims them. Doing the switch together with that migration, or with a fresh import, avoids paying twice.
4. **Internal space:** about 1.5 GB for the current index, plus its write-ahead log, plus room for the old and new index during a rebuild.
5. An app build from before this change that opens a split library sees an empty index and reports that search needs a rebuild; installs in it can fail until the rebuild is done. No packs or saves are lost.

**Open decision (owner):** accept C with these costs and switch Android to it, or stay with D.

## Rust capability (implemented, off by default)

`Library::open_with_search_dir(root, keyring, search_dir)` in `wiki-store`. The index file is attached as schema `idx`; because the library file then has no `article_fts`, the existing unqualified statements reach the attached one, so install, publish and removal are unchanged. `Library::open` behaves as before; its only new step applies to a library that carries the split marker (clear the stale `fts_rowid`s so search reports `NeedsRebuild` instead of reading an empty index as complete).

In split mode the "search coverage verified" flag is kept under its own key and the ordinary one is left clear, so a build or open without the split counts coverage rather than trusting it.

The triggers are temporary objects of the connection. Changing SQLite's `temp_store` pragma deletes temporary triggers, so any such pragma must be set **before** the index is attached and never later. `search_split` tests check that installs and removals advance the generation.

`wiki-ffi` is unchanged: no export changed and no bindings were regenerated.

## Android wiring (design, not implemented)

1. Add a second `OfflineLibrary` constructor taking `data_dir` and `search_dir`; regenerate the Kotlin bindings (`cd android && gradle :app:generateUniFfiKotlin`).
2. Use one directory, `noBackupFilesDir/search-index`, for every location, internal or card. Every open goes through `RustOfflineLibrary.open`, so one code path covers it, **including the move's `verifyOpens`**: verifying the copy without the split, or with another directory, would force a rebuild.
3. Before first using it, check internal free space (at least twice the current database's size); if short, open without the split and say so.
4. When search reports `NeedsRebuild`, start the rebuild in a foreground job with progress (today it is a button in Settings), and say on the search screen why results are unavailable.
5. If the rebuild fails on a damaged index file, delete the `search-index` directory and open again; deleting it is always safe.
6. "Start over on phone storage" creates a new library, which takes over the index directory; going back to the card later rebuilds its index.
7. Desktop needs no change: its library is on local disk.

Separate gap, not part of REM-021: offering to adopt a library already on an inserted card.
