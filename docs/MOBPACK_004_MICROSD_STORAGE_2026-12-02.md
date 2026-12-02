# MOBPACK-004 — Android offline data on internal storage or a microSD card (2026-12-02)

Added at the owner's request after fitting a new microSD card to the phone. Code: `7fa85e5a` (feature), `b30e7e3d` (CI test count).

## What was built

- **Location** (`LibraryLocation.kt`): internal storage (`files/offline-library`, as before) or the app's private folder on a removable volume from `getExternalFilesDirs` (no storage permission). Packs, saved articles, the shared image store, official downloads and on-device models all follow the choice (the library holder, on-device models and the download free-space check use it). The choice is a preference; a chosen card that is out is still listed.
- **Move** (Settings › Storage, previously "No controls"): lists Phone storage and each card with free space and the bytes of offline data in the current place. Move here asks first, then (library and models closed) copies every file except interrupted-install residue, compares each copy's SHA-256 with the source, renames the copy into place, opens it with the shared library and requires every pack to list undamaged and the saved-article list to read; only then is the preference saved and the old copy deleted. Any failure deletes the partial copy and keeps the old location. Not enough space is refused before copying.
- **Card out**: the reader shows "Your offline data is on <card>, which is not available. Insert it, or choose phone storage in Settings › Storage." and retries when the user searches again; Settings › Storage marks the card not available and offers Start over on phone storage, which leaves the card's data untouched. Nothing is reported as damaged.
- **FAT behind FUSE**: installs on the card first failed (`VerificationFailed`). Three checks refused files whose permission bits let others read or write: the search index database, the staging directory and the media-lease registry. A FAT/exFAT volume has no permission bits (everything shows one fixed mode), and Android's FUSE layer keeps the app's folder private. `wiki_pack_format::filesystem` now recognises those filesystems by `statfs` type (vfat, exFAT, and on Android FUSE) and skips only the permission-bit tests there; internal storage and the desktop keep them, and link, symlink, hash and identity checks are unchanged.

## Tests and checks

- Rust: `filesystem` tests (temporary storage enforces permissions); store tests adjusted only where the test itself needs permission bits or a symlink. 1,546 workspace tests pass.
- Cross-compiled store and FFI test binaries run on the emulator with their temporary directory on the card (510 MB vfat): every installer, reader, search, saved-article, hostile-pack and image test passed except those that create symlinks (impossible on FAT) or read fixtures from the build machine's path.
- Instrumented `RemovableStorageLibraryTest` (install, activate, search, open, reopen on the card; skipped without a card, as on CI) passed on the emulator. Android unit test `StorageTextTest`; unit tests and lint pass.
- By hand on the emulator: the real 20 MB library (two simplewiki packs) moved to the card ("Every file was checked"), internal storage no longer held it, and after a restart Moon opened from the card with its images; with the card unmounted the reader and Storage showed the unavailable message and nothing crashed; after remounting the data was back; moving back to phone storage worked and left the card folder empty.

## CI

- `7fa85e5a`: seven of eight workflows passed, incl. [Desktop Windows and macOS 46855303089](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46855303089) and [Rust workspace 46855302961](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46855302961); Android FFI bridge ran `OK (64 tests)` but the workflow expected exactly 63.
- `b30e7e3d` (expects 64): [Rust workspace](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46858957357) and [Platform shells](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46858957472) passed; [Android FFI bridge 46858957405](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46858957405) first failed the two `PackImagesUiTest` pixel checks (the recurring CI-only black screen capture, image served 200), and its rerun passed `OK (64 tests)`.

## Not yet

- The owner's A54 with its new card (likely exFAT rather than vfat; the same code path, not yet seen).
- A move interrupted part-way (process killed) or failing after the copy; only successful moves and a full refusal path were exercised.
- FAT32 cannot hold a file over 4 GiB (a very large pack or its download spool).
