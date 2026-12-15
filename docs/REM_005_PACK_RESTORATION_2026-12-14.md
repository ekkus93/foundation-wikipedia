# REM-005 — Missing, untrusted and damaged packs are restored from the same pack (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-005 / F05 / STORE-001 recovery, MOBPACK-001/002, UPD-002, ARCH-001. Requirement [R-005](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-005).

**Exact tested code SHA:** `7c77948ac6cefadab8b46dd04bc43a5748ee1f70`. The fix is `15a82ff8`; `7c77948a` corrects one test for Windows (see CI). This document changes no code.

## Baseline failure and corrected behavior

A pack whose file went missing kept its row, correctly marked unavailable. Every install path, though, treated the digest's mere presence as "already installed":

- `Library::install_blocker` refused it (`AlreadyInstalled`).
- The header-only preflight `Library::is_installed`, which Android's folder import uses to skip packs, said it was installed.
- The official download's `is_installed` refused it as well.

The version check counted missing rows too. The only way back was to remove the pack and lose its record.

New regressions in `crates/wiki-store/src/library/tests.rs`, run against the baseline:

| Test | Baseline outcome |
| --- | --- |
| `a_missing_article_pack_is_restored_from_its_own_file` | panicked: `the preflight skips a pack that needs restoring`; with that check skipped, the install itself: `restoring was refused: Err(AlreadyInstalled)` |
| `a_missing_image_volume_in_use_is_restored_from_its_own_file` | panicked at the preflight: `assertion failed: !library.is_installed(…)` |

Corrected behavior (`wiki_store::library`, used by both apps through `OfflineLibrary`):

- **States.** A pack is `ready`, `staging`, `missing` (file gone), `untrusted` (its header fails under the current keys, REM-003) or `damaged`. The new `damaged` state is recorded when `Library::verify_files` finds the file does not match its manifest. Only `ready` packs are read; another copy of an article takes over.
  - `damaged` survives a restart, because its header alone says nothing of its contents. It clears when the pack is restored or validates again.
  - Schema version 4 adds the state, migrated with the same one-transaction table rebuild as before.
  - `InstalledPack.state` reports the state, and the apps get it as `LibraryPack.condition`.
- **Restoration.** Importing a pack with the same digest as a recorded pack in a non-ready state restores it. This covers the stream, file, folder-import and official-download paths, since all of them go through `install_into`. The steps are:
  1. The header and current trust are checked.
  2. The person's review shows `restores`.
  3. Every object is verified as the file is copied (or checked in place when it is moved).
  4. The file is synced and renamed into place, and one transaction makes it ready and settles which copy of each article is read and searched.

  Same digest means the same manifest and objects, so the pack's recorded index is kept rather than rebuilt. Any failure before the rename leaves the recorded pack, its rows and its state untouched, with no partial file: corrupt, truncated or wrongly signed bytes, a size over the limit, a cancelled copy, or a declined review.
- **Version policy.** Only a **usable** (ready) newer version of an official family refuses an install. A missing or failed newer version no longer blocks restoring or installing a good copy. Restoring a newer version retires the older one through the normal same-family rule (REM-004). A pack already installed and ready is still `AlreadyInstalled`.
- **Preflight and official downloads.** `is_installed` is false for a recorded non-ready pack, so the folder import does not skip it. The official catalog shows such a pack as not installed, and downloading it restores it.
- **Messages.** Both apps' pack lists now say what to do for each condition:
  - Missing: restore the storage, import the same pack file again, or remove it.
  - Damaged: import the same pack file again, or remove it.
  - Failed verification: kept for checking; remove it or install a verified copy.

  Both review dialogs say when an import restores the installed copy.

## Tests and environment

Library (`cargo test -p wiki-store --lib library::`, 43 run):

| Test | What it shows |
| --- | --- |
| `a_missing_article_pack_is_restored_from_its_own_file` | REM-005.1: install → remove file → reopen → the preflight does not skip it → reimport restores it → after restart it reads and searches |
| `a_missing_image_volume_in_use_is_restored_from_its_own_file` | REM-005.1: an in-use volume restored without touching its article pack; the image reads again |
| `a_failed_restoration_keeps_the_missing_pack_and_a_good_copy_then_restores_it` | corrupt, truncated, wrongly signed, over-limit, cancelled mid-copy and declined attempts each leave the pack `Missing`, no file and no partial copy, including after a restart. The good copy restores it (the review reports `restores`), verified, and a repeat import is `AlreadyInstalled` |
| `a_damaged_or_untrusted_pack_is_restored_from_a_good_copy` | `verify_files` records `Damaged`; the other copy of the article is read and searched; the state survives a restart; the preflight does not skip it; importing a good copy makes it ready and it validates. A pack whose stored signature was replaced (`Untrusted`) is restored from the original |
| `restoring_keeps_the_newer_usable_version_policy` | official v1 is refused while v2 is usable; with v2 missing, v1 installs; restoring v2 retires v1 again and v2's article is read |
| `a_missing_pack_is_restored_from_a_file_moved_into_the_library` | restoration through `install_file` from the library's file system moves the file into place |

FFI: `a_missing_official_pack_is_restored_by_downloading_or_importing_it_again` (`crates/wiki-ffi/src/android.rs`). It runs twice, once downloading the official pack again and once importing the same file. Each time:

1. The official article pack's file is deleted and the library reopened.
2. The pack lists as `Missing` with "Not yet checked", search is empty, and the catalog shows it not installed.
3. The download or import restores it, and the reviewer sees `restores = true` exactly once.
4. The pack is Ready and Verified publisher again, and search finds its article.

Local, at the tested code:
- `cargo fmt --all -- --check`, clippy (`-D warnings`) and `cargo test --workspace --locked --no-fail-fast` (117 test binaries, none failing).
- Desktop: `cargo +1.90.0 test --locked` (68 passed), `npm run lint`, `npm test` (168 passed).
- Android: app and instrumented-test Kotlin compile, with UniFFI bindings regenerated for the new `PackCondition`, `LibraryPack.condition` and `PackReview.restores`.

## CI

On the fix commit `15a82ff87f3ceee44461dc02d04163fce8c32ac0`, eight workflows passed and **Pack inputs on Windows and macOS failed** (run 49445191911) in `a_missing_pack_is_restored_from_a_file_moved_into_the_library`. The test asserted the restored file had been moved into the library. The library only moves a file where it can tell the file is on the same file system, which is Unix; elsewhere it copies. The restoration itself passed. The test now expects a move on Unix and a copy elsewhere.

Exact-head CI for `7c77948ac6cefadab8b46dd04bc43a5748ee1f70`, all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 49448189976 |
| Platform shells | 49448190060 |
| Android FFI bridge | 49448189934 |
| Android Rust ABI qualification | 49448189877 |
| Android record codec probe | 49448189991 |
| Pack inputs on Windows and macOS | 49448190004 |

The desktop workflows were not triggered by the test-only commit. On `15a82ff8`, whose desktop and app code is identical, they passed: Desktop Windows and macOS 49445191957, Desktop launch smoke 49445191975, Android install smoke 49445192207.

REM-005.1 and .2 are qualified by this evidence. Two items stay open:
- REM-005.3 (restoration through file, stream, folder and official-download paths, with an actionable message) is done at library and FFI level. It stays open until the apps' condition messages and folder import run in an instrumented test or on a device.
- REM-005.4 stays open for the untested disk-full case.

## Remaining gaps

- **Disk full.** A full disk during the copy is an I/O error like the cancelled copy tested here, but it was not simulated.
- **Device and UI.** The condition messages and the "restores" line were compiled and type-checked, not exercised in an instrumented test or on the A54. Android's folder import relies on the library preflight tested here, not an instrumented run.
- **Crash after the rename.** A crash between moving a damaged pack's replacement into place and recording it ready leaves the pack `damaged` with a good file. Importing it again, or a full check, makes it ready; nothing is lost.
