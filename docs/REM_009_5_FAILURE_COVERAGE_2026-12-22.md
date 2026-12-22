# REM-009.5 — failure coverage by platform, and what power loss would add (2026-12-22)

**Requirement:** REM-009.5 / [R-009](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-009): run the relevant Linux, Windows, macOS and Android negative coverage, and record power-loss qualification or an explicit accepted scope decision separately. **No checklist box is ticked by this document**; the power-loss decision is still open (below).

## Where the coverage runs

| Short name | Workflow | Runner | Trigger |
| --- | --- | --- | --- |
| Linux | Rust workspace (`cargo test --workspace`) | ubuntu-24.04 | every push |
| Win/mac | Pack inputs on Windows and macOS | windows-2022, macos-15 | changes to the pack format, store, FFI, builder or lockfile |
| Desktop | Platform shells (Linux); Desktop Windows and macOS (`desktop/src-tauri --lib`) | all three | the latter only on desktop, `third_party` or `wiki-embed` changes, else by hand |
| Android JVM | Platform shells (`testDebugUnitTest`) | ubuntu-24.04 | every push |
| Emulator | Android FFI bridge (instrumented) | API 35 x86_64 | path filtered |

The Rust tests run on the host; no `wiki-store` test runs on an Android target. On Android the same library is exercised through the instrumented tests.

## Inventory

"All" means Linux, Windows and macOS.

| Tests | Failure behaviour | Runs on |
| --- | --- | --- |
| `wiki-store` `library/tests/kill.rs` (8) | process death during install, removal, supersede, replacement, restore, save, migration (timed and before every step), search rebuild | All (**Windows new**) |
| `wiki-store` `library/tests/faults.rs` (11) | injected disk full, short write, sync, rename, directory-sync, commit and removal errors; storage gone mid-migration; corrupt stored bytes; leftovers that cannot be removed at open | All (**Windows new**) |
| `wiki-store` `library/tests/locked.rs` (2) | a file held open by another program (sharing violation) | Windows only (**new**) |
| `wiki-store` `library/tests.rs` | damaged, truncated, refused and missing packs; interrupted install, removal and migration leftovers; database full; newer-format library; search index lost, corrupt or interrupted; durability settings (**new**) | All |
| same, the two symlink tests | a symlink planted in the library is refused | Linux, macOS (`cfg(unix)`) |
| `wiki-store` `user_state` tests | personal-state durability settings (**new**), schema and value refusals | All; permission and symlink cases `cfg(unix)` |
| `wiki-store` `offline_search`, `catalog_persistence`, `shard_io` | old-format store: damaged shards and search files | All; symlink and permission cases `cfg(unix)` |
| `wiki-pack-format` unit tests | truncated, appended, altered and unsafe pack input; rollback of a failed staging | All; symlink cases `cfg(unix)` |
| `wiki-ffi` `hostile_packs`, `pack_images`, `build_output_install` | hostile and damaged packs and volumes through the app library | All |
| `wiki-ffi` unit tests (`pack_download`, `official_packs`) | interrupted, resumed, cancelled and truncated downloads; failed updates keep the old version | All (**Win/mac new**) |
| `wiki-ffi` `interrupted_import`, `mixed_library`, `offline_matrix` | a source lost mid-import; old and new packs with removals and a move; corrupt input and no network | All (**Win/mac new**) |
| `wiki-pack-builder` tests | interrupted, cancelled and resumed builds and publications; damaged inputs; changed source tables | All (**Win/mac new**) |
| desktop `--lib` | damaged pack in a set, refused files, data-folder migration | All (Win/mac by the Desktop workflow) |
| `FolderImportRecoveryTest`, `PackFolderImportTest`, `UnfinishedImportButtonsTest` | lost stream, provider, tree or card; interrupted folder import stays owed | Android JVM |
| `LibraryMoveRecoveryTest` | library move killed before and after the switch; failed check after copy | Emulator |
| `RemovableStorageLibraryTest` | a library on a removable card | Skips without a card (the CI emulator may have none) |
| `FailedPackUiTest`, `PackTrustUiTest`, `PackLibraryTrustUiTest`, `FolderImportRestoreUiTest` | failed, untrusted and unfinished packs shown to the person | Emulator |

Device runs are recorded in [REM_009_3](REM_009_3_INTERRUPTED_IMPORTS_2026-12-22.md) and [REM_009_4](REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md).

### Not run on Windows or macOS, on purpose or left

- `wiki-store` `activation`, `*_kill_harness`, `media_*`, `snapshot_state_isolation`, `verified_search_rebuild`: the retired v1 snapshot store; Linux only.
- `wiki-source` staging and `tools/wiki-pack` command-line tests: developer acquisition tools, mostly `cfg(unix)` (symlinks, permissions). Linux only.
- `wiki-ffi` `android_library`, `android_hosted_ai`, `chat_consent`, `cross_pack`, `hybrid_chat`, `local_only_traffic`: the app API and chat, not platform-specific storage behaviour. Linux only.
- `#[ignore]` tests need real packs, a model server, the network or large inputs; none is a failure case CI could run.

## Gaps fixed

| Gap | How it showed | Fix |
| --- | --- | --- |
| The kill harness and fault sweep were `cfg(unix)`: Windows ran none of them. | — | Enabled on Windows with Windows error codes; all pass there. |
| On macOS a commit used a plain `fsync`, which stops at the drive's cache, while file syncs use `F_FULLFSYNC`. | `commits_are_flushed_through_to_the_disk` and the personal-state test failed. | `PRAGMA fullfsync=ON` for the library and personal-state databases. |
| The library did not open if a leftover could not be removed. On Windows another program holding one file was enough (sharing violation, error 32); elsewhere a device error. | `a_leftover_that_cannot_be_removed_…` failed on all three; `a_leftover_another_program_holds_…` failed on Windows. | Removals at open are best effort; a later open finishes them. |
| Refreshing the official catalog failed on Windows: the folder was opened as a file to sync it, so official packs could not be listed or downloaded there. | 11 `official_packs` tests failed on Windows with `Storage`. | The folder sync is skipped on Windows, as in the pack builder. |
| Pack builder, downloads, interrupted import and mixed-library tests had only run on Linux. | — | Added to the Win/mac workflow. |
| The pack builder tests did not compile on Windows, and once built 7 failed there. | Unix symlink calls; scratch folders removed while the library in them was open (error 32); a path made by stripping `/`. | Test-only fixes. |
| Two object staging tests could share a temporary folder on macOS (microsecond clock). | Failed once on macOS with `AlreadyExists`. | A counter in the name. |

**Commits**, in order:

- `81cc8ee6` test(rem-009): run the failure coverage on windows and macos and add recovery cases
- `4c215d2e` fix(rem-009): flush commits to disk on macos and open past leftovers that cannot be removed
- `7e570e3a` ci(rem-009): run every windows and macos test step even after a failure
- `60e1ece1` test(rem-009): give each object staging test its own folder
- `e625d797` fix(rem-009): refresh the official catalog on windows without opening a folder as a file
- `0fb053cf`, `205af774`, `4a405734` pack builder tests on Windows

**Known limit found:** stable Rust has no hard-link count on Windows, so cleaning a build's image cache reports the bytes of a file another job still links to as freed. The other copy is not touched.

## What the durability design relies on

**SQLite.** `library.sqlite`: `journal_mode=WAL`, `synchronous=FULL`, `fullfsync=ON`, exclusive locking, foreign keys on. Personal state: WAL, `synchronous=FULL`, `fullfsync=ON`. A committed transaction is on the disk when `commit` returns, if the operating system and device honour the flush.

**Order of writes** (each step is durable before the next begins):

- *Install:* commit a `staging` row → write and check the file under `incoming/` → `sync_all` → rename into `packs/` or `images/` → sync that folder → commit `ready` → remove what it replaces (commit, then delete the file). A `staging` row or unreferenced file is cleared at the next open.
- *Restore:* check → `sync_all` → rename over → sync the folder → commit.
- *Save:* write and `sync_all` each file under `incoming/` → commit them as `pending` → rename into `saved-objects/` → sync those folders → commit the save and release the old files → delete released files.
- *Migration of old saves:* commit a save's rows → rename its files in → sync the folders → delete the old folder. Reading falls back to the old place until then.
- *Downloads:* partial file kept and resumed by range; verified by hash before install; `sync_all` at the end.
- *Android library move:* journal `copying` → copy, `fd.sync()` each file and compare hashes → rename → open the copy → one preference commit sets the new place and `switched` → delete the old copy → clear the journal.

**Platform limits.**

- Windows has no folder sync; a rename is left to NTFS. A cut could in principle keep the `ready` commit and lose the rename. The pack would then show as missing (and its `incoming/` file be cleared), to be imported again.
- The Android move syncs files but not folders, and a removable exFAT or FAT card has no journal. A cut around the switch could lose directory entries in the new copy after the old one is deleted.
- The record of an owed folder import on Android is written and renamed without a sync. A cut could lose it, and the import would not be resumed or mentioned (packs already installed stay).

## Kill harness versus power loss

| The kill harness and fault sweep show | Only real power loss (or block-level replay) would show |
| --- | --- |
| Recovery from the process stopping between, and during, our writes: the OS still holds everything already written and writes it in time. | What is on the device when written but unflushed data disappears, or reaches it out of order. |
| Recovery from errors the OS reports. | That no flush is missing from the orders above: a missing `sync_all` or folder sync passes every test here. |
| That staging, pending and released files are cleared and committed data stays readable. | That the filesystem (ext4, f2fs, NTFS, APFS, exFAT) and the device honour flushes, and survive a torn write. |

The orders above were checked by reading the code. That review is not a test.

## Owner decision needed

REM-009.5 needs one of these; none has been chosen.

1. **Accept the present evidence as the v0.1 scope.** Kill harness, fault injection and the order review above; the documentation says power loss is not qualified. No further work. Leaves every item in the right-hand column unknown.
2. **Block-level power-cut replay on Linux.** Run install, supersede, save, remove and migration on a `dm-log-writes` device (ext4, and exFAT for the card case), replay to each flush point and open the library. Needs root on a Linux machine or VM and a script to be written. Finds missing or misordered flushes in our code on those filesystems; says nothing about particular hardware, NTFS, APFS or Android's storage stack.
3. **Physical power pull.** Cut power to a named machine (and/or pull the card from a reader) during install, save and library move, a fixed number of times each, and record every reopen. The A54's battery cannot be removed, and a forced restart is not the same as a power cut. Tests real hardware, but hits the narrow windows only by chance.

Suggested: 2, or 1 if v0.1 need not claim power-loss safety. Option 3 alone is weak evidence for the effort.

## CI

The fixes were developed against a temporary branch, run by hand, before being rebased onto `master` (the SHAs above are the rebased ones).

| Run | Code | Result |
| --- | --- | --- |
| Win/mac `51174377922` | tests only | Failed as expected: the durability and leftover tests on both, the held-file test on Windows |
| Win/mac `51174773326` | first fixes | Windows: 11 catalog tests and the builder build failed; macOS: the temporary-folder collision |
| Win/mac `51188123083` | all fixes, before the rebase | Passed on both (Windows 16 minutes, macOS 7) |
| Desktop Windows and macOS `51184035223` | all product fixes, before the rebase | Passed: tests, launch and packages on both |

Exact-head CI on `master` had not been checked when this was written.

## Exact-head CI (recorded 2026-12-22)

Head `7518c619d198e1d17bcc08f0b5921d8008dae8f6`, all passed: Rust workspace 51192114091, Pack inputs on Windows and macOS 51192114064, Platform shells 51192114071, Android FFI bridge 51192114228, Android Rust ABI qualification 51192114057, Android record codec probe 51192114226, Desktop Windows and macOS 51192117160 (started by hand). The power-loss scope is still the owner's decision; REM-009.5 stays open until it is made.
