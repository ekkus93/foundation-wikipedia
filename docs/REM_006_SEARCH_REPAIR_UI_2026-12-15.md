# REM-006 — Search repair controls and disk-full recovery

Tested code commit `274d7403b450f939e7d789d8845596f5d0a0e2f7`. This follows the [library rebuild qualification](REM_006_SEARCH_INDEX_REBUILD_2026-12-14.md) for [R-006](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-006).

## Android and desktop

- On a Galaxy A54 running Android 16, the side-by-side debug build ran `LibraryReopenUiTest.refusedPackSearchShowsARepairNoticeAndCanBeRetried`. The test installed the repository's sample pack in an isolated library, closed it, set the search format to 0, and reopened it. With the pre-fix reader, the test timed out waiting for the in-reader notice. With the corrected reader it displayed the notice, rebuilt search through **Settings › Wikipedia & Offline Data**, and found **Tide** on retry. The notice cleared. Android also exposes progress and a **Cancel rebuild** button. The targeted device test exercised the successful rebuild path.
- The Linux desktop app ran under Xvfb with isolated application data and a custom 456-article pack with its image volume. A stale index produced the repair message in the offline reader. Settings displayed progress at 0 and 256 of 456 articles and reported 456 searchable articles on completion. The reader then found **100% renewable energy**. On a second run, **Cancel rebuild** reported cancellation, kept the stale format marker, and removed the scratch tables.

## Disk-full regression

`a_disk_full_rebuild_preserves_the_published_search_and_articles` caps SQLite's page count after creating the scratch tables. A rebuild that needs more pages returns `SQLITE_FULL`. The previous index still answers search and the stored article survives reopening byte-for-byte at the decoded record level. A fresh rebuild succeeds after reopening without the quota. Earlier tests cover index loss, stale and incompatible indexes, corruption, overlapping packs, Unicode and redirects, cancellation and interruption.

Local verification passed for Rust formatting, Clippy, workspace tests, Python tests with the pinned RAG-003 dependencies, fixture provenance, desktop unit tests and TypeScript checks, and Android Kotlin compilation and unit tests.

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
