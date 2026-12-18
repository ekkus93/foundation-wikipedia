# REM-009.2 — Library fault injection (2026-12-18)

**Requirement:** [R-009](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md); REM-009.2 asks for ENOSPC, short writes, sync/rename/commit failures and corrupt bytes, checking old usable data, committed personal state, staging visibility and owned/unowned residue.

**Commits:**
- `8676a505` test(rem-009): fault injection.
- `8e32dc20` test(rem-009): fail the library's file removals too.

## How it works

`crates/wiki-store/src/fault.rs` is a test-only hook. In normal builds `fault::hit(op)` does nothing; in tests a thread-local arms one failure:
- `arm(op, nth, errno)` makes the `nth` operation of kind `op` fail with that OS error;
- `disarm()` reports whether it fired;
- `fault::write_all` turns an armed write failure into a short write: half the bytes are written, then the error.

These library paths go through it:
- every file write (the install tee and saved objects);
- every file `sync_all`, rename and directory sync;
- every database commit (all `tx.commit()` calls became `commit(tx)`);
- file removals (`Op::Remove`): a pack's file, saved objects, and the migration's removal of an old folder.

`library/tests/faults.rs` holds the sweep. For each fault kind it fails the 0th, 1st, 2nd … matching operation of an action, one run each, until the action no longer reaches that many. After each run it reopens the library and checks, through `assert_settled`:
- the action either took full effect or left the library as it was, with no partial state;
- old data is still readable;
- no orphaned or staged files remain, and no pack is left in staging;
- saved articles (personal state) are intact.

| Fault | Error injected |
| --- | --- |
| Write (short write) | ENOSPC |
| Sync | EIO |
| Rename | ENOSPC |
| Directory sync | EIO |
| Commit | ENOSPC |
| Remove | EIO |

## Tests and coverage

| Test | Action | Fault kinds reached |
| --- | --- | --- |
| `a_failed_install_leaves_the_library_as_it_was` | install | write, sync, rename, dir-sync, commit |
| `a_failed_supersede_leaves_exactly_one_readable_version` | official supersede | all six |
| `a_failed_pack_removal_leaves_it_whole_or_gone` | remove a pack | commit, remove (1 point) |
| `a_failed_save_keeps_the_earlier_save_and_leaves_no_files` | save an article | write, sync, rename, dir-sync, commit, remove (1) |
| `a_failed_saved_removal_leaves_the_save_whole_or_gone` | remove a save | commit, remove (2) |
| `a_failed_migration_keeps_every_save_readable` | migrate old saves | rename, dir-sync, commit, remove (9) |
| `a_failed_search_rebuild_keeps_the_published_index` | rebuild search | commit |
| `corrupted_stored_bytes_are_refused_and_nothing_else_is_affected` | flip bytes in a stored pack and a saved object | read: refused; `verify_files` reports exactly one failure |

A failed removal of a pack file is ignored by design: the row is gone, and the file is removed on the next open. A failed removal during saved-object settling is deferred the same way. So for `Remove`, the sweep accepts success as well as an error.

Real disk-full on a real filesystem is covered separately by the REM-008 SQLite page-quota tests (`a_save_the_full_disk_stops_…`, `a_migration_the_full_disk_stops_…`, `5c529bbf`). Process death is covered by the REM-009.1 kill harness.

## Baseline

The sweep found **no product defect**. It did catch one wrong expectation in my own test check: mid-migration, the library legitimately holds old and new saves side by side, so the strict equality check applies only once no old saves remain. A mutation check removed the `settle_saved_files` cleanup; the save test then failed with leftover files, which shows the check catches residue.

## CI

| Head | Result |
| --- | --- |
| `8676a505` | 5 of 6 passed: Rust workspace `50280949575`, Pack inputs on Windows and macOS `50280949670`, Platform shells `50280949586`, Android Rust ABI `50280949600`, Android record codec `50280949479`. Android FFI bridge `50280949464` failed one UI test (`StreamedDraftUiTest.anUnreachableModelServerIsReportedBesideTheQuestion`, a 30 s timeout) that this change does not touch; it passed on the next head. |
| `8e32dc20` (includes `8676a505`) | 6 of 6 passed: Rust workspace `50282334279`, Pack inputs `50282334073`, Platform shells `50282334261`, Android Rust ABI `50282334111`, Android record codec `50282334121`, Android FFI bridge `50282334334`. |

## Not covered

- Recovery deletions at open (`recover`) are not hooked.
- Faults are injected in the process; power loss and storage that lies about `fsync` are not simulated (STORE-002/003 remain the owner's).
- Device runs belong to REM-009.4.
