# REM-009.3: stream, provider and card loss during a folder import (2026-12-22)

**Goal:** losing a document stream, provider, tree or card leaves no partial pack and no lost work: the import either finishes later or stays owed and says why. This adds host and JVM coverage to the [A54 run of 2026-12-20](REM_009_3_A54_IMPORT_INTERRUPTION_2026-12-20.md), which covered a force-stop and re-import but no real loss of access. No box is ticked by this document.

## Cases and tests

`FolderImportRecoveryTest` (JVM, Robolectric; a fake installer in place of the Rust library, a fake document provider) is named F below. `interrupted_import.rs` (host, the real library through `wiki-ffi`) is named R.

| Case | Result | Tests |
| --- | --- | --- |
| 1. Stream throws or ends early | No pack listed, nothing left in `incoming/`, `packs/` or the holding area; the same pack installs on retry. The message says the file could not be read, or was only partly read. | R: all three. F: `aStreamThatFailsPartway…`, `aStreamThatEndsEarly…`, `aSingleFileThatEndsEarly…` |
| 2. Folder import cut off | A new run installs only what is missing; installed packs stay; nothing installs twice. A system stop leaves it owed. A file that has left the folder is named and stays owed. An owed import with no queued work is queued again. | F: `anImportCutOff…`, `aSystemStop…`, `aFileGone…`, `anOwedImportWithNoWork…` |
| 3. Tree or card unavailable | The import stays owed with what to do, across process restarts, and is not re-run by itself. **Try the import again** finishes it once access returns; **Forget this import** drops it. | F: `aRevokedTree…`, `aProviderThatAnswersNothing…`, `aMissingCardFolder…`, `aCardPulledDuringTheRun…`, `theLastFileLost…`, `aBlockedImport…`, `tryingAgain…`, `forgetting…` |
| 4. Provider revoked while one file is read | Same outcome as 1, saying that access was withdrawn. | F: `aRevokedProvider…` |

## Defects found and fixed

1. A tree that could not be read on resume (permission revoked, provider error) ended the import with "Something went wrong with the offline pack." and discarded what was owed.
2. A provider that returned no listing, or a missing directory, completed the owed import as "No packs were installed."
3. Files that had left the folder before a resume were dropped silently; the summary counted only the files still there.
4. A card pulled during a run listed per-file failures, then discarded the owed import. The report was held only in memory, so a run finishing in the background was never seen if the process ended.
5. After the system stopped the work, the screen still said an import was running in that process.
6. A withdrawn permission while reading a file showed "Something went wrong".
7. A stream that ended early was called damaged or modified, and in the Rust library an input that ended early could be reported as "Storage error. Check free space".
8. From reading the code, without a failing test first: an owed import recorded just before the process died could have no queued work; an exception opening the library (other than a missing card) left the import owed with nothing shown.

## Commits

Test first, then fix:

- `test(rem-009): a provider lost partway leaves no pack and a retry installs` — one of three failed (ends early reported as `Storage`).
- `fix(rem-009): report a pack that ends early as incomplete, not as a storage error`
- `refactor(rem-009): let the folder import run against any pack installer`
- `test(rem-009): interrupted folder imports must stay owed and say why` — 9 of 11 failed.
- `fix(rem-009): keep an unreadable or interrupted folder import owed and say why` — adds six more tests for the new retry, forget and restore behaviour.

## A54 checks (2026-12-22)

Test app `.remtest`, a debug build of `2a503810`, on the owner's SM-A546E (Android 17). Folder `Download/foundation-import-rem0093` holding `enwiki-cs-01`, `enwiki-images-cs-01` and `enwiki-images-maths-01`. The real app was not touched.

1. **Stopped mid-import, folder gone.** Force-stopped the app while it installed file 2 of 3, then renamed the folder. On reopening, the offline packs section said: "The pack import is not finished. The folder could not be read. If it is on a card or USB drive, insert it; or choose the folder again to give the app access.", with **Try the import again** and **Forget this import**. After renaming the folder back, **Try the import again** gave "Installed 1 pack. 2 were already installed." Passed. The renamed folder stands in for a revoked permission or a removed card: the app sees the same unreadable folder.
2. **Process killed by the system mid-import.** At 07:46:28 the process was killed with `kill -9` (as the low-memory killer does) during "Installing 3 of 3: enwiki-images-maths-01". WorkManager's job was rescheduled at once (30 s back-off, all its own constraints met) but did not run in the background: after 4 h 40 min JobScheduler still showed it not ready, with `readyNotRestrictedInBg: false` and standby bucket RARE. That is the phone holding back background work for a debug app that is rarely opened, not an app fault; the app's background restriction level is `adaptive_bucket` and no app-op denies background running. Opening the app at 12:28 ran the import straight away; it finished in 28 s with "Installed 1 pack. 2 were already installed." The pack list then showed `enwiki-images-maths-01` exactly once and no unfinished import. Passed: nothing was lost or doubled, and the import finished as soon as the app was opened.

## What remains

- **A54:** physically removing the card during a copy was skipped (owner decision, REM-009.4); revoking the folder permission in system settings was approximated by renaming the folder (check 1).
- ~~The two new buttons have no UI test.~~ Covered by `UnfinishedImportButtonsTest` (Robolectric, 7 tests): **Try the import again** and **Forget this import** appear only for an unfinished import that is not running and each calls its own action; Try waits for the library, Forget does not; both wait while another install is busy; failed packs are offered by name instead of Try, with Forget still there. The buttons moved unchanged into `FolderImportControls` so they can be shown on their own. Written after the behaviour, which it confirms; no defect found.
- Whether a background-only resume happens on a phone that does not hold the app back is unobserved on the A54; CI's tests cover the resume itself.
- A blocked import is shown in the offline packs section only; no notification is posted for one that blocks in the background.

## CI

- Exact head `f13bec03`: Android FFI bridge (instrumented, 93 tests), Android install smoke, Android Rust ABI, Platform shells and Pack inputs on Windows and macOS passed. Rust workspace failed (51072513675) on `scripts/test_android_junit_signatures.py`: two new JUnit tests used `= runBlocking` without `: Unit`.
- `8ffb079d` declares `: Unit` on both. Exact head `8ffb079d`: Rust workspace 51076727810, Android FFI bridge 51076727932, Android install smoke 51076727770, Platform shells 51076727898 passed.
- Exact head `23318514a6e6a3ab1e15fbb46216725ee283d106` (the button tests and the A54 checks above): Rust workspace 51164339851, Android FFI bridge 51164339666, Android install smoke 51164339714, Platform shells 51164339834 passed.
