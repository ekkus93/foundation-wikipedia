# REM-005 — Restoration through the apps and under disk pressure

Tested code commit `274d7403b450f939e7d789d8845596f5d0a0e2f7`. This follows the [restoration qualification](REM_005_PACK_RESTORATION_2026-12-14.md) for [R-005](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-005).

## Import and recovery messages

- The A54 folder-import run in the [handoff](CODEX_HANDOFF_2026-12-15.md) showed the missing-file notice, returned no results for the missing custom article pack, and restored it by re-importing the folder. The image volume was already installed and the article returned to search.
- On Linux, an isolated desktop library held the same custom article pack and image volume. After moving the installed article file aside and reopening the app, Settings showed the missing-file message. The missing card omitted the generic unchecked trust badge. Importing the same `.wpack` showed the restoration note in the review dialog. After confirming, the pack showed **Custom — integrity verified**, and the reader found and rendered **100% renewable energy** in offline mode.
- The earlier library and FFI tests cover file, stream and official-download restoration, including an in-use image volume and the already-installed response on repeated import.

## Filesystem disk-full run

On Linux, a private mount namespace held a 32 MiB `tmpfs` used only for a disposable `wiki-pack library-install` run. The library held the 6,752,563-byte custom article pack, its image volume and the repository's `android-sample.wpack`. The installed article file was removed from this test library and its row was confirmed as `missing`. A scratch file left 1 MiB free. Re-importing through the CLI's streaming path failed with `No space left on device (os error 28)`.

After the failed copy and reopening, the target was still `missing`, the incoming directory was empty and the other two files retained their SHA-256 hashes. After releasing the space the same import restored byte-identical pack data, a repeated import reported already installed, and the FTS entries for **100% renewable energy** and **Tide** resolved to ready packs. SQLite `quick_check` and `foreign_key_check` passed before and after the failure and restoration.

## CI

Exact-head CI for `274d7403b450f939e7d789d8845596f5d0a0e2f7`: all nine workflows passed. The first Android FFI bridge attempt failed on an emulator timeout in `SavedContentUiTest.bookmarkingAndOpeningHistoryReturnToTheReader` — a bookmark snackbar wait in code this change does not touch, with no FFI error or crash in logcat. The rerun passed all 84 instrumented tests (`OK (84 tests)`).

| Workflow | Run |
| --- | --- |
| Rust workspace | 49681777316 |
| Platform shells | 49681777165 |
| Android FFI bridge | 49681777107 |
| Android Rust ABI qualification | 49681777106 |
| Android install smoke | 49681777344 |
| Android record codec probe | 49681777112 |
| Desktop Windows and macOS | 49681777269 |
| Desktop launch smoke | 49681777100 |
| Pack inputs on Windows and macOS | 49681777264 |
