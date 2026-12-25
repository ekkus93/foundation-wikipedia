# REM-021.6: the two version 3 updates that failed with "Storage error" on the A54 (2026-12-24)

Requirement: [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021). No checklist box is ticked.

## Result

**The cause is not found.** The failure did not reproduce on the build host with the same old code, the same packs and the same order. What the phone's monitor recorded narrows it, but the error itself was never logged and the library it happened in was cleared for the next measurement phase. Current `master` has not been shown to be safe from it.

A second, separate defect was found while reading the failure path, and fixed: if a failed install also failed to clean up, trying again reported "already installed".

## The failure

From [REM_021_6_A54_INSTALL_TIMING_2026-12-24.md](REM_021_6_A54_INSTALL_TIMING_2026-12-24.md), phase A: build `b75896a8`, library on the exFAT card. Version 2 of `enwiki-biology-01` to `-10` installed, then version 3 of each. 01 to 08 updated. 09 and 10 showed "Storage error. Check free space and try again.", and did so again on one retry. The app shows that text only for `LibraryException.Storage`, which the Rust side returns for an I/O error (other than a source read failure or early end of file), a database error or an unsafe directory.

## Reproduction on the host: did not fail

- `b75896a8` checked out on its own; `crates/wiki-store/examples/install_timing.rs` built in release.
- `install_timing <new library> after-each` with the ten version 2 packs from the card and then the ten version 3 packs (`sha256` of 09 and 10 as listed in [REM_022_4_REDIRECT_TITLES_2026-12-24.md](REM_022_4_REDIRECT_TITLES_2026-12-24.md)), so with the old build's merge between packs. All 20 installs succeeded.
- Then 09 and 10 removed, and version 2 and version 3 of both installed again over the other eight at version 3, with the bytes written at each step recorded. Both updates succeeded.
- REM-022.4 had already updated all 49 packs from version 2 to 3 on the host, with a binary from before the write-path fix, without an error.

Differences from the phone: the host has ext4 and no FUSE, packs were streamed in (the app's folder import copies each pack to the card and moves it), and it is an x86-64 build.

## What the phone's monitor shows

From the samples of the measurement run (`tmp/rem0216/logs/A.samples`, not committed): every 2–3 s, the bytes the process had passed to write calls, and every fifth sample the database file sizes.

- Each failed attempt wrote 93–99 MB, four times out of four (09 and 10, then the retry of both, leaving out the retry's copy of the two packs). A successful update on that phone wrote 480–970 MB. So each failed early, and at about the same point.
- On the host, updating 09 into the same library contents writes about 27 MB for the titles, then about 20 MB for each batch of 256 articles (20 batches), then removes version 2. The phone's figure therefore fits a failure in the titles or the first few article batches, followed by the clean-up of what had been staged. This is an estimate: the monitor does not say which statement ran.
- `library.sqlite` stayed at 466,194,432 bytes and its log at 169,060,112 bytes through all four attempts.
- The process was not restarted between the first failures and the retry. A restart was never tried.
- No line in the captured `logcat` explains it (the capture kept only lines naming the app, WorkManager or a crash).
- The merge that follows a batch wrote nothing measurable afterwards. That fits either nothing to merge or a merge that failed (its errors are ignored), and does not tell which.

## Ruled out

| Suspicion | Why not |
| --- | --- |
| A redirect name colliding with a title, page or other pack | The same bytes in the same order into the same code succeed on the host, and into newer builds on the phone. A constraint failure from the data would fail everywhere. |
| A size or count limit | 09 is 75.8 MB (06 is larger) and 10 is 70.7 MB, the smallest of the ten. Names added (15,282 and 14,500) are within the range of the other eight. |
| A full card or phone | 18 GB and 10 GB free. |
| SQLite temporary files with nowhere to go | The bundled Android build keeps them in memory (`SQLITE_TEMP_STORE=3` in `libsqlite3-sys`). |
| The permission-bit checks on exFAT | They run when the library opens, not during an install. |

## Likely causes, most likely first

None is proven.

1. **Damage in that library's database or search index.** A SQLite "malformed" error is a database error, so it gives this message. It fits two different packs failing at the same point, again on retry, while newer builds with new libraries installed the same files. Against it: eight updates had just succeeded, and nothing checked the database afterwards.
2. **An I/O error from the card's FUSE layer** on a read or write of the database or its log (169 MB at the time). It fits the message and the phone-only occurrence. Less likely to repeat at the same point ten minutes later, unless tied to one region of a file.
3. **State in the running process** (the one SQLite connection, or memory: `SQLITE_NOMEM`). Fits the retry failing; the app was never restarted to test it.
4. **A read error on the copied pack.** Unlikely: the retry made new copies.

## Is `master` safe?

Not known. Nothing found in the data or the code path would make `master` fail on these packs, and `1278d535` and `ab7ef30d` installed them on the phone, into other libraries. But those builds write about a third as much, cap the log at 64 MB and keep a different schema, so they may only avoid whatever the old build ran into. If the cause was the card or damage to the database, it can happen again.

No two-pack synthetic case was made, because no data condition was found to build one from. The 49-pack sequences were not rerun on `master`.

## Found and fixed: a failed clean-up blocked the next try

An install writes a `staging` pack row before its titles and articles, and deletes it if the install fails. If that delete also failed, which is what a failing card or database would cause, the row stayed until the library was next opened. Until then the same pack was reported "already installed", both by the install and by the check a folder import uses to skip packs, though it was not installed.

- Failing test: `a_pack_whose_clean_up_also_failed_installs_on_the_next_try` (`crates/wiki-store/src/library/tests/faults.rs`) fails all storage from each operation of an install onward, restores it, and tries again without reopening.
- Fix: only a `ready` pack counts as installed, and an install first discards any `staging` rows (installs run one at a time, so none of them is in progress).

This is not what the phone showed: its retry gave the storage message again.

## Still missing: the error itself

`wiki-ffi` turns every such error into `LibraryError::Storage` with no detail (`From<store::LibraryError>` in `crates/wiki-ffi/src/android.rs`). There is no logging facility and no last-error or diagnostics call that the apps read, and the Kotlin side logs only errors it has no message for. So the next failure would be as opaque as this one. Nothing was added here.

The smallest change that leaves every exported signature alone: add `log`, and `android_logger` for the Android target, to `wiki-ffi`; set the logger up once when the library is opened; and log the store error with `{:?}` at the point where it is turned into `Storage`. It reaches `logcat` on a release build. The text can name files in the app's own folders, and holds no article or user content. It adds two dependencies, so it is left for a decision.

If it happens again, before clearing anything: capture `logcat`, try again after restarting the app, copy `library.sqlite` and its log off the card, and run `PRAGMA integrity_check` and FTS5's `integrity-check` on the copy.

## Since: the cause is now carried

A later change the same day puts the cause on screen and in logcat: [REM_021_6_STORAGE_ERROR_DETAIL_2026-12-24.md](REM_021_6_STORAGE_ERROR_DETAIL_2026-12-24.md). It does not explain the failure described here.
