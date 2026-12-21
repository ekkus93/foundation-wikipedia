# REM-008 — Saved articles in the library's indexed store (2026-12-18)

**Remediation ID / requirement / original task IDs:** REM-008 / [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008) / STORE-002, UX-004, UPD-004, ARCH-001.

**Exact tested code:**
- Code commit `13550643`. It was pushed together with the docs-only commit `f4c01cc2`, and CI ran on that combined head: `f4c01cc2a3fc5288848e9cdbcaf7713a9034aef9`.
- Design: [REM_008_SAVED_STORE_DESIGN_2026-12-18.md](REM_008_SAVED_STORE_DESIGN_2026-12-18.md), and the ADR 0012 §4 amendment for the owner's 2026-12-18 decision to keep everything saved inside the library.

## Baseline failure

New regression `an_old_layout_save_moves_into_the_librarys_indexed_store` (`crates/wiki-ffi/src/saved_offline.rs`):
1. It makes a save in the per-folder layout earlier versions wrote.
2. It reopens the library.
3. It expects the save in the library's indexed store, with unchanged details and no old folder.

Against the code before the fix:

```
the old saved folder is still there after reopening
```

Before the fix:
- A save was `<data>/saved/<project>.<page_id>/`, with its images in `shared-images/`.
- Every image miss, saved listing and saved-title search read every saved folder (the ADR 0012 "Leftovers" scan).

## Corrected behaviour

| Area | Behaviour |
| --- | --- |
| Store | `library.sqlite` schema 5 adds `saved`, `saved_objects`, `saved_images` and `saved_files`. Bytes (frames and images) are content-addressed files `saved-objects/<aa>/<sha256>`, stored once per content and re-hashed on every read. |
| Lookup | `Library::image` checks ready volumes, then `saved_objects`. Saved rows, frames and images are found by indexed queries. `OfflineLibrary` (both apps) no longer walks saved folders, except to read old-layout saves that have not moved in yet. |
| Ownership | Saves always own their bytes, so removing, superseding or losing a pack or volume cannot damage a save. Two saves listing an image store it once. The last save that lists an object reclaims it. |
| Crash safety | Files being written are recorded `pending` and released files `reclaim`, so opening settles them without a directory scan. Staging leftovers in `incoming/save-*` are removed on open. |
| Migration | `Library::migrate_saved` runs in batches of 64. Each save's rows are committed before its files are renamed in (same filesystem, no extra space); then the old folder is dropped. Until the files move, reads fall back to the old paths. A rerun after any interruption finishes the move. |
| Damaged or stale old saves | An old save whose frame does not re-hash, or whose identity, image presence or image size does not check out, is left untouched, reported and still removable. If the page has been saved again with different content, the old folder is dropped. |
| Apps | `OfflineLibrary::open` migrates under a 5-second budget. Anything left moves on a later open and stays readable meanwhile. A save writes into the store and removes any old-layout copy of the same page. |
| Preserved details | Revision, `saved_at`, title, frame bytes (and with them the article's credits and media notices), and image bytes. User-state anchors (bookmarks, positions, history) are keyed by article and revision, which do not change. |

While reviewing crash recovery before commit, I fixed a bug in my own first draft. A rerun after a crash between the commit and the renames would have treated the old folder as stale and dropped a frame that had not moved yet. Now only a save with *different* content makes the old folder stale. `a_migration_a_crash_interrupted_still_reads_and_finishes` covers this.

## Tests

Store (`cargo test -p wiki-store --lib library::`, 58 run):

| Test | Shows |
| --- | --- |
| `saves_share_bytes_and_the_last_owner_reclaims_them` | an image two saves list is stored once (`shared_image_bytes`); removing one keeps it; removing the last reclaims every file |
| `a_save_owns_its_images_whatever_happens_to_the_packs_holding_them` | an image both a save and a volume hold, removed in both orders: whichever owner remains still reads it |
| `a_newer_save_replaces_the_older_and_its_frame_is_reclaimed` | replacement reports the old revision and reclaims the old frame |
| `files_a_crash_left_pending_or_released_are_settled_on_open` | an unlisted pending file is deleted on open; a released file listed again is kept |
| `old_saves_move_in_by_rename_keeping_every_detail_and_survive_a_move` | two old saves sharing an image migrate with identical details. The files are moved, not copied (no files left in `shared-images`). After the whole data directory is copied elsewhere and reopened offline, everything reads. |
| `a_migration_a_crash_interrupted_still_reads_and_finishes` | a kill between commit and renames, emulated: rows in, files and folder at the old place. The save still reads, and the rerun finishes. |
| `an_old_save_that_does_not_verify_is_left_untouched_and_reported` | a corrupted old frame is reported, left byte-for-byte and still removable |
| `a_stopped_migration_changes_nothing_and_a_stale_old_copy_gives_way` | a stopped migration leaves everything in place; a newer save of the same page wins over the old folder |

FFI (`crates/wiki-ffi/src/saved_offline.rs`):
- The regression above.
- The saved-article round trip now checks that removal empties `saved-objects/`.
- The REM-001 tests run against old-layout saves beside an old v1 pack, the state a library is in before it migrates.

Scale: 10,000 saves in `scale_probe`. Every per-request saved query is an index search (see [REM_017_1_SCALE_REPLAY_2026-12-18.md](REM_017_1_SCALE_REPLAY_2026-12-18.md)):

| Operation | p50 |
| --- | --- |
| Row lookup | 25 µs |
| `open_saved_article` | 40 µs |
| Image fall-through to `saved_objects` | 31 µs |
| Miss in both | 12 µs |

`saved_titles_matching` filters the 10,000-row listing in Rust, at 26 ms. That is recorded as a follow-up.

Local at the tested code:
- `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace --locked --no-fail-fast` (117 test binaries, 0 failures).
- The desktop backend's `cargo +1.90.0 test` (68).
- The UniFFI bindings regenerate unchanged.

## CI

Exact head `f4c01cc2a3fc5288848e9cdbcaf7713a9034aef9`, all passed:

| Workflow | Run | Result |
| --- | --- | --- |
| Rust workspace | 50257479205 | success |
| Platform shells | 50257479118 | success |
| Android FFI bridge | 50257479169 | success |
| Android Rust ABI qualification | 50257479289 | success |
| Android record codec probe | 50257479206 | success |
| Pack inputs on Windows and macOS | 50257479176 | success |

This qualifies REM-008.1–.3.

## Remaining gaps

- **REM-008.4:**
  - Disk full during migration and during a save, and storage removed mid-batch, were not simulated.
  - The migration kill was emulated at one boundary only (after commit, before renames). A real process kill at each step belongs with REM-009.
  - No device run yet. The owner's A54 has no saved articles, so its migration is empty.
- **REM-008.5:** callers are inventoried in [REM_008_5_CALLER_INVENTORY_2026-12-18.md](REM_008_5_CALLER_INVENTORY_2026-12-18.md). The 3,598 lines of dead pack-builder preflight code are removed (`7464381a`); the rest waits on REM-008.4, and the `media-maintenance` CLI on the owner.
- **Follow-ups:**
  - `saved_titles_matching` is not index-driven (26 ms at 10,000 saves).
  - `old_saves_remain()` reads the old `saved/` directory on each fallback check. That is one directory listing, not a scan of saves, but it repeats while damaged old saves remain.

## Follow-up: REM-008.4 disk full, and an REM-008.5 caller moved (2026-12-18)

Tests added at `5c529bbf`. They use a SQLite page quota, as REM-006's rebuild test does: SQLITE_FULL without filling the host filesystem.

| Test | Shows |
| --- | --- |
| `a_save_the_full_disk_stops_keeps_the_earlier_save_and_leaves_no_files` | A replacement save fails with DiskFull **after** its new frame and image are moved into `saved-objects/`, because its row needs an overflow page. The earlier save still reads, nothing new is left in `saved-objects/` or `incoming/`, and the same save succeeds after reopening with room. |
| `a_migration_the_full_disk_stops_leaves_every_old_save_as_it_was` | A migration batch fails with DiskFull. Every file under the old `saved/` and `shared-images/` is byte-for-byte unchanged, and the library holds no saves or objects. The next open migrates both saves. |

**Mutation check:** I temporarily removed the cleanup that `save_article` runs on failure (`settle_saved_files`). The first test then failed, with the new frame and image left in `saved-objects/`. So it does reach the point after the files are moved in. No product code changed for these tests; the behaviour was already correct.

**REM-008.5:** `crates/wiki-ai/examples/local_answer_eval.rs` reads its single article through `Library` with the official keys (`--library <dir>`) at `afdae16c`. It no longer uses the v1 reader or `pack_install`. I smoke-tested it against a scratch v2 library: a present title passes the lookup, and a missing one is reported.

**CI:** exact head `afdae16cc43c98e80a7b84e34fea92672bbc71c6` includes both changes, and all six workflows passed (run IDs in the REM-017.1 follow-up table).

**Earlier failure:** the head `5c529bbf` itself failed one test, `tools/wiki-pack/tests/signing_cli.rs:197`, in the Rust workspace run (50264814311). That test is unrelated to this change.
- It passed 300 times in a row locally and passed again in the Rust workspace runs on `afdae16c` and `4d0ccd5f` (50267551036).
- Its assertions now print the command's output (`4d0ccd5f`), so a recurrence can be diagnosed.

**Still open for REM-008.4:**
- ENOSPC while the files themselves are written (only the database running out of room is simulated);
- storage removed mid-batch;
- a real process kill at each step;
- a device run.

## Follow-up: mixed libraries and removal order (2026-12-20)

Commit `354ffd98`, exact-head CI 6/6:
- Rust workspace
- Platform shells
- Android FFI bridge
- Android Rust ABI qualification
- Android record codec probe
- Pack inputs on Windows and macOS

| Test (`crates/wiki-store/src/library/tests.rs`) | Shows |
| --- | --- |
| `mixed_old_and_new_saves_sharing_an_image_survive_removals_in_either_order` | An old save not yet moved in and a new save share an image. (1) The new save goes first, then migration: the old save reads whole, with only its own objects left. (2) Migration first (the shared image stored once), then the old save goes: the new save keeps the shared image, also after a reopen. (3) The old save is removed through the old-layout path before it moves in: the new save is untouched, and nothing is left to migrate. In each case the last owner's removal leaves no file in `saved-objects/` and nothing in the old layout. |
| `saves_sharing_bytes_give_them_up_only_with_the_last_owner_in_either_order` | The reverse removal order of `saves_share_bytes_and_the_last_owner_reclaims_them`. |

Both passed on first run. No product code changed: the behaviour was already correct, and these tests pin it.

**Already covered elsewhere:**
- A save and a pack sharing an image, removed in both orders: `a_save_owns_its_images_whatever_happens_to_the_packs_holding_them`.
- Migrated saves surviving a library move and an offline reopen: `old_saves_move_in_by_rename_keeping_every_detail_and_survive_a_move`.
- A real SIGKILL at staggered points during migration, with every save read at each reopen, mid-migration mixed states included: `a_killed_migration_keeps_every_save_readable_and_finishes_later` (REM-009.1).
- A full database during migration and during a save (follow-up above).

**Still open for REM-008.4:**
- ENOSPC while the files themselves are written;
- storage removed mid-batch;
- a device run (the owner's A54 has no old saves to migrate).
