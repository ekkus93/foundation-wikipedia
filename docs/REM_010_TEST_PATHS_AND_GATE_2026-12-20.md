# REM-010.2, .4 and .5: tests on the product path, retained checks, and an observed gate failure (2026-12-20)

## REM-010.2: integration tests use the production path

**Change (`fa673bc0`, exact-head CI 5/5).** The QA-003 offline matrix (`crates/wiki-ffi/tests/offline_matrix.rs`) used to turn the builder's verified `FWPACK01` pack into library packs with a `convert_v2::convert` call written for the test. It now finishes them with `wiki_pack_builder::build_output::complete`, the step every build job (`build_job.rs:441`) and the CLI build (`tools/wiki-pack/src/build_dump_pack.rs:167`) end with.
- It installs exactly the set a real build offers: a custom article pack (lineage `<project>/custom/<definition>/<snapshot>/NN`) and the verified image volume it needs.
- Installation goes through the public `OfflineLibrary` API.

**Remaining direct conversion calls,** each allowed by R-010 ("valid only when testing conversion itself or when the same production entrypoint performs it"):

| Where | Why it is allowed |
| --- | --- |
| `crates/wiki-pack-builder/src/convert_v2/tests.rs` | Tests the converter itself |
| `public_dump_pack.rs`, `a_series_input_job_keeps_its_built_pack_for_conversion_only` | The series-input job's pack is what the official series' `convert-v2` run reads, the production path for official packs |
| `public_dump_pack.rs`, `converting_the_exported_sample_keeps_every_credit_and_visual` | REM-014.3: tests conversion itself (credits and visuals survive it) |
| `tools/wiki-pack/src/convert_v2.rs` | The CLI entrypoint |
| `build_output.rs` | The production completion step |

**Test kinds,** as R-010 distinguishes them:
- **Current path:** the offline matrix, `pack_images.rs`, `cross_pack.rs`, `real_pack_install.rs`, `android_library.rs`, `saved_offline.rs`, the builder's job and CLI tests (`a_finished_build_jobs_output_installs_in_the_current_library`, `the_cli_and_the_app_build_the_same_verified_pack` and others).
- **Legacy conversion:** `convert_v2/tests.rs`, the saved-article migration tests (REM-008), the legacy pack tests (`remove_legacy_packs`, Android `LegacyPacksTest`), and the retired-format refusal (`FormatNoLongerSupported` in the matrix).
- **Historical primitives:** the `FWPACK01` container tests in `wiki-pack-format` (`stage_roundtrip.rs`). The hostile `FWPACK01` inputs in `hostile_packs.rs` and `hostile_packs_cli.rs` stay because the CLI still reads that format for conversion.

## REM-010.4: retained checks and declared prerequisites

| Check | Where | Runs in |
| --- | --- | --- |
| UniFFI Kotlin bindings match the Rust exports | `android-ffi-bridge.yml` ("Committed Kotlin bindings match the Rust exports": regenerate, then `git diff --exit-code`) | Android FFI bridge |
| Android instrumented contract and UI tests | `android/app/src/androidTest` (88 tests; CI requires exactly `OK (88 tests)`) | Android FFI bridge |
| Desktop DTO and workflow contracts | `desktop/scripts/*.test.mjs` (31 files), `desktop/src-tauri` Rust tests (68) | Platform shells, desktop workflows |
| Hostile packs | `crates/wiki-ffi/tests/hostile_packs.rs` (19), `tools/wiki-pack/tests/hostile_packs_cli.rs` (4), `pack_images.rs` (`a_volume_with_an_unsanitised_svg_is_refused`) | Rust workspace |
| Hostile article HTML | `reader_document.rs` and `rendered_article.rs` sanitiser tests | Rust workspace |
| Fixture provenance | `scripts/verify_fixture_provenance.py` (every file under `fixtures/` has a matching sidecar) | Rust workspace (`rust.yml`) |

No new fixtures were added for REM-010; the matrix reuses committed, provenance-tracked Wikimedia fixtures.

**Model-backed tests.** These need downloaded model files, unlike the synthetic unit regressions:

| Test | Needs | Fetched by |
| --- | --- | --- |
| `crates/wiki-embed/tests/bundled_model.rs` | `models/all-minilm.gguf` | `scripts/fetch_embedding_model.py` |
| `crates/wiki-ffi/tests/hybrid_chat.rs` | `models/all-minilm.gguf` | `scripts/fetch_embedding_model.py` |
| `crates/wiki-ffi/src/article_vectors.rs`, `only_the_most_recent_articles_are_kept_in_memory` (unit test module; the type is crate-private) | `models/all-minilm.gguf` | `scripts/fetch_embedding_model.py` |
| `crates/wiki-local-model/tests/runtime.rs` | `models/test-stories260K.gguf` | `scripts/fetch_test_chat_model.py` |

- **Missing model:** each test fails with a message naming the fetch script; none skips silently.
- **CI:** `rust.yml` fetches both models before testing, and the Android and desktop workflows fetch the embedding model the apps bundle.
- **Synthetic tests:** every other test needs no network, model or downloaded dataset (CLAUDE.md).

## REM-010.5: a deliberate current-path failure is caught

**The break.** On a throwaway branch, `rem-010-5-gate-probe` (commit `d5dacec0`, never merged and since deleted), `build_output::complete` "forgot" to ship the image volumes its article packs need. It deleted them and left them out of the listed set, a realistic dependency-handling regression on the production path.

**Local run** (`cargo test -p wiki-pack-builder --lib`, `cargo test -p wiki-ffi --test offline_matrix`). Seven tests failed:
- `a_finished_build_jobs_output_installs_in_the_current_library`
- `an_interrupted_build_job_resumes_and_never_offers_a_partial_pack`
- `the_cli_and_the_app_build_the_same_verified_pack`
- `a_build_started_from_the_workspace_is_followed_and_its_pack_kept`
- `a_definition_is_rebuilt_from_a_newer_dump_and_compared_with_its_earlier_pack`
- `real_articles_of_every_kind_read_offline_and_failures_are_contained`
- `real_articles_keep_exact_revisions_footnotes_credits_and_volume_dependencies`

**CI.** The Rust workspace workflow, started by hand on the probe branch (`workflow_dispatch`, run 50684027661, head `d5dacec0`), **failed**. Both offline matrix tests reported FAILED; cargo stops at the first failing test target, so the builder tests did not run there.

**Corrected head.** Master never had the break. Exact-head CI on the current-path matrix passed:
- `fa673bc0`: 5/5 (Rust workspace, Android FFI bridge, Android Rust ABI qualification, Platform shells, Pack inputs on Windows and macOS).
- `fec167ea`: 5/5.

## REM-010.3: the matrix covers every listed case

`crates/wiki-ffi/tests/offline_matrix.rs` has two tests:
- `real_articles_of_every_kind_read_offline_and_failures_are_contained`
- `real_articles_keep_exact_revisions_footnotes_credits_and_volume_dependencies`

| Case | Where | Commit (exact-head CI) |
| --- | --- | --- |
| Short, long, science, maths, tables, redirect, disambiguation, Russian, Japanese | first test | earlier QA-003 work; rerun on `fa673bc0` 5/5 |
| Exact pinned revisions, every footnote, image credits | second test | `fec167ea` 5/5 |
| Two packs holding one article (newer copy read; removal falls back) | second test | `fec167ea` 5/5 |
| Image volume missing, then installed | second test | `fec167ea` 5/5 |
| Interrupted: a cut volume download, then the library reopened as after a kill; nothing half-installed, notes unchanged | second test | `32457ee4` 5/5 |
| Interrupted: a cut article-pack download | first test | `fa673bc0` 5/5 |
| Damaged, newer-format and retired-format packs | first test | `fa673bc0` 5/5 |
| Packs built through the production path | both (`build_output::complete`) | `fa673bc0` 5/5 |
| No network | both: no transport is constructed | — |

**Covered outside the matrix:**
- **Saved articles** on real Hypotenuse: `crates/wiki-ffi/tests/saved_offline.rs` and `saved_offline.rs` unit tests, including `a_saved_articles_stored_page_loads_nothing_remote_when_read`, `d1a1da8e` 5/5.
- **Process kills at each write step:** the REM-009.1 kill harness.
