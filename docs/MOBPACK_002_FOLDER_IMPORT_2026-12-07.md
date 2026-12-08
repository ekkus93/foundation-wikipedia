# MOBPACK-002: import a folder of packs on Android (2026-12-07)

## The gap

The enwiki maths series is 69 packs (PACK-005, `PACK_005_REDUCED_IMAGES_2026-12-05.md`), copied to the A54's microSD card at `FoundationLibrary/enwiki-maths/`. The Android app's only import was **Import a .wpack file**. It uses the system's single-document picker and shows a review dialog per pack, so installing the series meant 69 picks and 69 confirmations. The owner asked for folder import (2026-12-07).

## The change

Settings › Offline packs has a new **Import a folder of packs** button.
- It opens the system folder picker (`OpenDocumentTree`). The chosen folder survives the app being killed while the picker is open, like a chosen file.
- **Which files:** the `.wpack` files directly in the folder, case ignored. Hidden names (starting with `.`, e.g. Android's `.trashed-…`) and subfolders are skipped.
- **Order:** files are taken in reading order, with digit runs compared as numbers, so `pack-2` comes before `pack-10` and `enwiki-maths-01`…`69` stay in order.
- **One confirmation:** the person confirms the whole folder once ("Install 69 packs?"). The dialog says each pack is checked for integrity, that only packs that pass are installed, that custom packs are never shown as from a verified publisher, and that installed packs are skipped.
- **Per pack, the same checks as a single import:** each file is streamed into the Rust installer. A pack is installed only if Rust reports it as `CUSTOM_INTEGRITY_VERIFIED` or `VERIFIED_PUBLISHER`, the same two statuses for which the single-file dialog offers **Install**. Every other status is declined.
- **Failures don't stop the rest:** a damaged, unreadable or refused file is listed with the usual pack error message. A pack already installed is counted as such, not reinstalled.
- **Progress and stopping:** progress reads `Installing 12 of 69: enwiki-maths-12.wpack…`. **Stop after this pack** ends the run between packs.
- **The summary:** at the end, one summary counts what was installed, what was already installed, each failure by file name, and any packs not tried after a stop.
- **Nothing is activated:** the person still chooses which pack to read. Searching across all installed packs is separate work.

Code: `android/app/src/main/java/org/foundationlibrary/reader/PackFolderImport.kt` and `OfflinePacksSection.kt`.

## Tests

- **Unit tests** (`app/src/test/.../PackFolderImportTest.kt`, 3 tests, passed locally):
  - only pack files are taken, in reading order, without duplicates or hidden names, and a shuffled `enwiki-maths-01`…`69` comes back in order;
  - the summary counts each outcome and names each failure;
  - a stopped import says how many packs were not tried.
- **Instrumented tests** (`app/src/androidTest/.../PackFolderImportLibraryTest.kt`, 2 tests, through the real Rust library):
  - `aFolderInstallsEachVerifiedPackAndReportsTheRest`: a folder of two good packs, a damaged copy (one byte flipped), a second copy of an installed pack and an unreadable file. The two good packs are installed as custom, integrity verified, and none is activated. The damaged file gets the verification-failed message, the copy is reported as already installed, the unreadable file gets the could-not-be-read message, and progress is reported for every file.
  - `aStopIsHonouredBetweenPacks`: a stop during the first pack leaves the second untried, and the summary says so.
  - CI's expected count is now `OK (74 tests)`.
  - These cannot run on the A54: it runs the release build, and installing the test build would mean uninstalling it, which loses its data. They run on CI's emulator.

Local checks: `gradle :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug` passed.

## CI

**`f3f76b06`** (exact head), all four workflows passed:
- [Android FFI bridge 47797017055](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47797017055) `OK (74 tests)`, which ran both `PackFolderImportLibraryTest` tests on the API 35 emulator;
- [Platform shells 47797016781](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47797016781), which ran the unit tests and lint;
- [Rust workspace 47797016728](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47797016728);
- [Android install smoke 47797016737](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47797016737).

## A gap found on the A54: the folder was never listed

On the A54, every folder import ended with "Something went wrong with the offline pack." straight after the folder was allowed, before the confirm dialog. The log showed `LeftCompositionCancellationException: The coroutine scope left the composition`, shown as a generic pack error.

**Cause:** the effect that lists the folder was keyed on `pendingFolder` and cleared it before listing. Clearing it restarted the effect, which cancelled the listing still running inside it. The instrumented tests call `listFolderPacks` and `importPackFolder` directly, so they did not go through this effect. The single-file import was not affected: it launches its work in the section's scope.

**The fix:** the folder is listed in the section's scope, as the single-file import does, with "Reading the folder…" shown meanwhile. It was qualified on the A54 by importing the 69-pack `enwiki-maths` folder (see below).

## Import speed on the A54

The `enwiki-maths` import on the A54 runs at about 2–4 minutes a pack, against about 15 s a pack on the build PC.
- **The card is not the limit.** From the shell, `dd` reads the packs at 36–39 MB/s, at 64 KiB and at 4 KiB blocks.
- **The stream makes many small calls.** On the PC, installing `enwiki-maths-01` through `install_pack_stream` made 3,265 source calls, 378 of them under 4 KiB, and took 9 s.
- **The install threads were mostly sleeping** during sampling. The release build cannot be profiled, so the cause on the phone is not yet known.

**Change:** the stream is now buffered and read in 1 MiB blocks, so each block crosses into the app once. The new test `a_streamed_import_reads_the_source_in_large_blocks` asserts that. The overrun test's source now always returns one byte more than asked, so a large first read still exercises the overrun check.

Whether this makes the phone faster is not yet measured. It was not installed during the running import.

## Qualified on the A54

**The import, 2026-12-07:**
- The first run started at 11:37 with the folder-listing fix installed. It installed packs 1–40, then Android closed the app at 14:27 while it was in the background. The log reads "depends on provider com.android.externalstorage/.ExternalStorageProvider in dying proc".
- The re-run re-read pack 1 in full (about 4 minutes) before reporting it as already installed. To avoid repeating that for 40 packs, packs 41–69 were imported from their own folder: 15:10–16:47, "Installed 28 packs. 1 was already installed." Pack 41 had finished before the app was closed.
- The packs were moved back afterwards, and all 69 still match `SHA256SUMS`.

**After a cold start:** the log showed `Prepared 74 offline packs in 264821 ms` (the 69 maths packs and 5 earlier test packs). A search for "Riemann hypothesis" listed results from `enwiki-maths-25`, `-35`, `-40`, `-50`, `-59` and `-69`, each with its pack.

**Open:**
- An import stops if Android closes the app in the background. A foreground service would avoid that.
- A pack that is already installed is read in full before it is skipped.
- Checking 74 packs at start-up takes about 4½ minutes on the A54.

## CI

- **`dc4df723`** (exact head, folder-listing fix), all passed:
  - [Android FFI bridge 47901607909](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47901607909); its instrumented-test step requires `OK (75 tests)`;
  - [Rust workspace 47901607658](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47901607658);
  - [Android install smoke 47901607720](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47901607720);
  - [Platform shells 47901607691](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47901607691).
- **`709ced6e`** (exact head, 1 MiB stream blocks), all passed:
  - [Rust workspace 47903868084](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47903868084), which ran `a_streamed_import_reads_the_source_in_large_blocks`;
  - [Android FFI bridge 47903868449](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47903868449);
  - [Pack inputs on Windows and macOS 47903868221](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47903868221);
  - [Platform shells 47903868402](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47903868402);
  - [Android Rust ABI qualification 47903868201](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47903868201).
