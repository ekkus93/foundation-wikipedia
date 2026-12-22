# REM-008.4 — mixed libraries, overlapping removals, interrupted migration (2026-12-22)

**Remediation ID / requirement:** REM-008.4 / [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008). Earlier evidence: [REM_008_SAVED_STORE_MIGRATION_2026-12-18.md](REM_008_SAVED_STORE_MIGRATION_2026-12-18.md). No checklist box is ticked by this document.

## Defect found and fixed

The migration deletes a moved save's old folder with `remove_dir_all`, which takes its files in no set order. A process killed (or storage lost) partway left a folder the next open misread:

| Left in the old folder | What happened at the next open |
| --- | --- |
| `saved.json`, no `media/index.json` | The migration rewrote the save's rows from the folder, which now listed no image, and **deleted the saved images** from the library. |
| no `saved.json` | The folder was reported damaged on every open and never removed. While it stayed, offline search, the saved list and old-save image reads failed with `VerificationFailed`. |

- Failing tests: `76bcd641`.
  - `a_half_removed_old_folder_never_costs_the_moved_save` (`wiki-store`) failed with a saved image gone.
  - `a_half_removed_old_folder_does_not_break_search_or_the_saved_list` (`wiki-ffi`) failed on `search` with `VerificationFailed`.
- Fix: `69dfb9d1`. Once a save's rows are committed they are authoritative: the move is finished from them, not from the folder's image index, and a folder without `saved.json` whose save is in the library is finished and removed.

The half-removed folders are built by the tests (the files put back after a migration); no fault point exists inside `remove_dir_all`.

## Qualification tests

Added at `451b788b`. All passed on first run, so they are evidence of behaviour that was already correct (with the fix above in place):

| Test | Shows |
| --- | --- |
| `a_migration_killed_before_each_step_keeps_every_save_and_finishes_later` (`wiki-store`, `library/tests/kill.rs`) | A child process aborts before each write, sync, rename, commit and removal of a migration, one run per step (22 steps for three saves sharing images, one batch). After each, every save reads with its images, nothing is unsettled, and the migration finishes. Uses a new `fault::arm_kill`, test builds only. |
| `removing_overlapping_packs_in_either_order_keeps_what_another_owner_holds` (`wiki-store`) | Two article packs holding the same article, two image volumes holding one image in common, and a save of that article. Removed in both orders, with a reopen between: the survivor's articles, search and images read; a volume in use is refused; after the last owner goes no pack, volume or saved file is left. |
| `old_and_new_packs_and_saves_survive_removals_in_either_order_and_a_move` (`wiki-ffi/tests/mixed_library.rs`) | A data directory with a pack in the old format (built by `write_dump_pack`, installed by `install_custom_pack`), an old-layout save sharing an image with it, and two v2 packs sharing an article. The save moves in on open; old packs are removed before or between the v2 removals, and the v2 packs in both orders. The directory is then copied elsewhere, the original deleted, and reopened offline: the save, its image and the remaining pack read and are found by search. |

## Already covered before today

- **File-write ENOSPC:**
  - `a_failed_save_keeps_the_earlier_save_and_leaves_no_files` (REM-009.2) fails each of the save's 4 file writes short with ENOSPC, and `a_failed_install_…` / `a_failed_supersede_…` do the same for pack writes.
  - The migration writes no file bytes (`a_migration_makes_no_file_writes_…`), so a full disk reaches only its renames and commits, which `a_failed_migration_keeps_every_save_readable` fails with ENOSPC.
- **Storage lost mid-migration** (errors, not a real card): `a_migration_whose_storage_goes_away_keeps_every_save_and_finishes_later`.
- **Kill at timed points, two batches and more:** `a_killed_migration_keeps_every_save_readable_and_finishes_later`.
- **Database full:** see the 2026-12-18 follow-up.

## Still open

- A device run.
- Physical card removal (skipped by the owner).
- The library move here is a directory copy on the host; the app's own move between internal storage and a card is REM-009.4.
- ENOSPC is injected, not a really full filesystem, and not injected into the app's image download before a save reaches the library.
- A half-removed folder is finished only at the next open of the library. If a storage error (not a kill) leaves one, listing old saves can fail until then.

## Local checks

`cargo fmt --all`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` passed on the tested code. No UniFFI export changed. Exact-head CI had not been checked when this was written.

## CI

Exact head `232723a25947275359d08c74d757cf785876a87a` (contains `76bcd641`, `69dfb9d1`, `451b788b`, `ca3fbf3a`), all passed: Rust workspace 51034742674, Android FFI bridge 51034742705, Pack inputs on Windows and macOS 51034742689, Platform shells 51034742779. Later head `4e787433` also passed (8/8, see `REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22.md`).
