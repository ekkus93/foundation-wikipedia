# REM-010.1 — the six defect regressions

**Remediation ID / finding / requirement:** REM-010.1 / F01–F06 / [R-010](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-010)

**Audited at:** `8676a505` (worktree branch head). This document changes no product code and adds no test: an audit found all six regressions committed, with recorded baseline failures, running in CI.

## Result

| Defect | Fixed by | Regression test (file : name) | Baseline evidence | CI target | Status |
| --- | --- | --- | --- | --- | --- |
| F01 saved images lost in old-pack cleanup | REM-001 (`b6fcf478`, `8c86dff7`, `dc5c4167`, `89981128`) | `crates/wiki-ffi/src/saved_offline.rs` : `removing_old_packs_keeps_a_saved_only_librarys_images` (false legacy detection), `removing_old_packs_frees_only_what_no_saved_article_uses` (image lost, `VerificationFailed`), `unreadable_saved_ownership_stops_removal_until_it_is_readable` | [REM_001](REM_001_SAVED_IMAGE_CLEANUP_2026-12-14.md) "Baseline failure": panic output per test | `rust.yml` `cargo test --workspace --locked` (wiki-ffi lib); also `LegacyPacksTest` in `android-ffi-bridge.yml` | COMPLETE |
| F02 builder emits FWPACK01, importer rejects | REM-002 (`325513b0`) | `crates/wiki-pack-builder/src/public_dump_pack.rs` : `a_finished_build_jobs_output_installs_in_the_current_library` | [REM_002](REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md): `Container(UnsupportedFormat { newer: false })`, no conversion added to the test | `rust.yml` workspace test (wiki-pack-builder lib) | COMPLETE |
| F03 stale Verified publisher after key revocation | REM-003 | `crates/wiki-ffi/src/android.rs` : `official_pack_tests::installed_trust_follows_the_current_keyring_after_reopening`; store level `crates/wiki-store/src/library/tests.rs` : `installed_trust_is_decided_again_under_each_keyring` | [REM_003](REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14.md): `left: VerifiedPublisher, right: VerificationFailed` ("revoked") | `rust.yml` workspace test (wiki-ffi, wiki-store) | COMPLETE |
| F04 custom pack deletes or blocks an official family | REM-004 | `crates/wiki-store/src/library/tests.rs` : `a_custom_pack_cannot_replace_an_official_family`, `a_custom_pack_cannot_version_block_an_official_family` | [REM_004](REM_004_REPLACEMENT_AUTHORITY_2026-12-14.md): `the official pack was deleted`; `Err(Superseded { installed: 9223372036854775807 })` | `rust.yml` workspace test; `pack-inputs-windows-macos.yml` (`wiki-store --lib`) | COMPLETE |
| F05 missing pack/volume cannot be reimported | REM-005 (`15a82ff8`, `7c77948a`) | `crates/wiki-store/src/library/tests.rs` : `a_missing_article_pack_is_restored_from_its_own_file`, `a_missing_image_volume_in_use_is_restored_from_its_own_file` | [REM_005](REM_005_PACK_RESTORATION_2026-12-14.md): `AlreadyInstalled`; preflight `assertion failed: !library.is_installed(…)` | `rust.yml` workspace test; `pack-inputs-windows-macos.yml` | COMPLETE |
| F06 lost `article_fts` silently empty | REM-006 (`9e5695d8`) | `crates/wiki-store/src/library/tests.rs` : `a_lost_search_index_is_reported_not_silently_empty` | [REM_006](REM_006_SEARCH_INDEX_REBUILD_2026-12-14.md): `search is silently empty after the index was lost` | `rust.yml` workspace test; `pack-inputs-windows-macos.yml` | COMPLETE |

## What was checked

- **Committed.** Each named test exists at the audited head.
- **Baseline.** Each evidence doc records the failure output of the regression against the pre-fix code. F02's is the test as first written, with no conversion step.
- **CI.** None of the tests has `#[ignore]`, a feature gate or a platform cfg. The test modules are plain `#[cfg(test)]`. `wiki-ffi`'s `android::official_pack_tests` and `saved_offline::tests` run on the host. The `target_os = "android"` cfg in `wiki-ffi` covers only `android_tls`. `rust.yml` runs `cargo test --workspace --locked`, which includes `wiki-ffi`, `wiki-store` and `wiki-pack-builder`. `pack-inputs-windows-macos.yml` also runs `wiki-store --lib` on Windows and macOS.
- **Passing now.** At the audited head, `cargo test --locked` for the three crates, filtered to these tests, passed: 6 wiki-store tests (the F04, F05 and F06 tests plus the rebuild test), 6 wiki-ffi tests (the F01 and F03 tests plus two neighbours) and the F02 test. Run with `umask 022` and `CARGO_INCREMENTAL=0`.
- **Not re-reproduced.** The baseline failures were not run again. They rest on the evidence docs, each of which names an exact tested SHA with exact-head CI.

## Tests added

None. No regression was missing or partial.

## Open gaps (outside REM-010.1's own scope)

- The regressions run in CI as part of the workspace test, not in a named "six regressions" target. If REM-010.5 needs a CI step that proves they ran, such as a test-name check against the `rust-test.log` artifact, that is new work. It is not added here.
- F02 is proven at `wiki_store::library::Library` (the library both apps wrap), not through the desktop Tauri commands or the Android folder import on a device (REM_002 gaps). Multi-article-pack sets from a build job are untested (REM_002). Both belong to REM-002.5 and REM-010.2.
- Device and instrumented-UI exercise of F03 (failed-pack wording), F05 (condition messages, folder import) and F06 (rebuild controls) is still open. This is recorded in REM_003, REM_005 and REM_006 and belongs to REM-003.3, REM-005.3 and REM-010.5.
- Exact-head CI for this documentation commit has not been checked. The CI receipts cited are those in each REM evidence doc.

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
