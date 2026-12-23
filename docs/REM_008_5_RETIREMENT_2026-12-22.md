# REM-008.5 — retirement of superseded store code (2026-12-22)

**Remediation ID / requirement:** REM-008.5 / [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008). Inventories: [2026-12-18](REM_008_5_CALLER_INVENTORY_2026-12-18.md), [2026-12-20](REM_008_5_CALLER_INVENTORY_2026-12-20.md). No checklist box is ticked by this document.

Everything listed as removed is on `master`; nothing is held back on a branch.

## Removed

| Commit | What | Lines |
| --- | --- | --- |
| `test(rem-008): check built packs and lay out old packs without the old installer` | Builder tests stage a built pack and check it directly; `wiki-ffi/tests/mixed_library.rs` lays out the old installed pack itself. | preparation |
| `refactor(rem-008): remove the v1 pack installer` | `wiki-store/src/pack_install.rs` (2,641), `tests/pack_install_kill_harness.rs` (242), `examples/pack_stream_probe.rs` (229) and its steps in `android-codec-probe.yml`; one reclaim test in `saved_articles.rs`. | about 3,160 deleted, 400 added |
| `refactor(rem-008): remove the v1 shard reader` (2026-12-23) | `wiki-store/src/shard_io.rs` (187), `tests/shard_io.rs` (29), `--test shard_io` in `pack-inputs-windows-macos.yml`. Its corrupted-magic check moved to the `record_codec` tests. | 216 deleted |
| `refactor(rem-008): remove snapshot activation` (2026-12-23, owner decision 18f) | `wiki-store/src/activation.rs`, `tests/activation.rs`, `tests/activation_kill_harness.rs`, `tests/snapshot_state_isolation.rs`; `release_inactive_snapshot_pack_and_reclaim_media` with `InactivePackReleaseError` and its two tests in `media_gc.rs`. The `user_state.rs` test that switched snapshots now only reopens the database. | about 3,440 deleted |
| `refactor(rem-008): drop the exact-revision wikidata lookup` (2026-12-23, owner decision 18g) | `wiki-store/src/revision_lookup.rs`, `src/offline_reader.rs` (with their inline tests). `tests/offline_search.rs` lost its reader assertions; `tests/fts_search_probe.rs` calls `search_verified`, which the reader wrapped. | about 1,110 deleted |

Kept from the installer: `create_private_dir`, `prepare_root`, `sync_dir` (now `private_dirs.rs`), `snapshot_pack_metadata` and its constants (now `snapshot_metadata.rs`, used by the dump builder), the display-limit refusal test, and the altered-catalog-schema test (now in `catalog.rs`).

The old installer's directory tree was compared once with the hand-laid one in `mixed_library.rs`. The hand-laid tree leaves out `search.sqlite`, `.media-lease.sqlite` and an empty `staging/`, and writes `{}` as the installer record; nothing reads any of these from an old pack before removing it.

## Left to do

Nothing outside what is listed under "Kept". `saved_articles::saved_image_digests`, listed here before, was already gone: `75196eb1` removed it.

## Kept

- The media group and the `media-maintenance` / `media-owner-release` CLI (owner: until STORE-002 closes), and `shared_media`, `media_lease`, `legacy_store`.
- The old-layout saved reader and writer in `saved_articles` (migration source and its test fixtures).
- `catalog`, `search_index`, `pack_media`: used by the dump builder, the library and the conversion.
- `convert_v2` and `write_dump_pack`.
- `tests/offline_search.rs` and `tests/fts_search_probe.rs`: they test `search_index` and `catalog`, which stay. The Windows/macOS workflow still runs `--test offline_search`.

## Owner decision needed

None. Both questions were answered on 2026-12-23 ([owner decisions](OWNER_DECISIONS_2026-12-18.md)):

- **18f, snapshot activation:** remove it, with the one media function that depended on it. The rest of the media group and its CLI stay until STORE-002 closes; the STORE-002 notes say the function is gone.
- **18g, exact-revision Wikidata lookup:** drop it. If it is wanted later it is rebuilt on `Library`.

## Checks

On the installer-removal commit before rebasing: format, clippy with `-D warnings`, `cargo test --workspace --locked` (1,818 passed), script tests and fixture provenance passed. No UniFFI export or desktop source changed. Exact-head CI had not been checked when this was written.

## CI (2026-12-23)

Exact head `e904d220cbaaab4a472420def9eed74a0a6aa4fa` (`4e73f506`, `66ef8c66`, this note), all passed:
- Rust workspace 51204129939;
- Android FFI bridge 51204129959;
- Android record codec probe 51204130088;
- Android Rust ABI qualification 51204129901;
- Pack inputs on Windows and macOS 51204129899;
- Platform shells 51204130013;
- Desktop Windows and macOS 51204128923, started by hand.

## Shard reader removal (2026-12-23)

Callers were checked again across the whole repository: only `tests/shard_io.rs` and the Windows/macOS workflow used `shard_io`. Format, clippy with `-D warnings`, `cargo test --workspace --locked`, the script tests and fixture provenance passed locally. Exact-head CI had not been checked when this was written.

**CI for the shard reader removal (2026-12-23).** Exact head `34dd8e8dc086645bd371fa60662b654469476cf5`, all passed:
- Rust workspace 51306783827;
- Android FFI bridge 51306783676;
- Android record codec probe 51306783922;
- Android Rust ABI qualification 51306783784;
- Pack inputs on Windows and macOS 51306783796;
- Platform shells 51306783869;
- Desktop Windows and macOS 51306806705, started by hand.

## Activation and Wikidata lookup removal (2026-12-23)

Callers were checked again across the whole repository before each removal. Outside the deleted files, `activation` was used only by `media_gc.rs` and one `user_state.rs` test, and no workflow named its test targets. `offline_reader` was used, besides `revision_lookup` and `activation`, only by the two integration tests under "Kept". For each code commit, format, clippy with `-D warnings`, `cargo test --workspace --locked` (1,775 passed after the first, 1,773 after the second; 10 ignored), the script tests and fixture provenance passed locally. No UniFFI export, desktop or Android source changed. Exact-head CI had not been checked when this was written.

**CI for the activation and Wikidata lookup removal (2026-12-23).** Exact head `c31d437fb97555fa6713531a5bc81cfee49cef9f` (`876924f7`, `8eba78a4`, `c31d437f`), all passed:
- Rust workspace 51371015785;
- Android FFI bridge 51371015784;
- Android record codec probe 51371015728;
- Android Rust ABI qualification 51371015786;
- Pack inputs on Windows and macOS 51371015740;
- Platform shells 51371015709;
- Desktop Windows and macOS 51371109101, started by hand.

**Coverage of the dropped reader checks.** `tests/offline_search.rs` lost its reader-level redirect, title and exact-revision assertions. The `Library` keeps its own: search through redirects (`library/tests.rs`, `bounded_search_answers_from_titles_first_and_still_finds_redirects`), titles resolved within a pack (`wiki-ffi/tests/android_library.rs`, `in_app_links_resolve_titles_within_the_pack`), redirects across the app interface (`wiki-ffi/tests/offline_matrix.rs`) and hostile titles (`wiki-ffi/tests/hostile_packs.rs`). Exact-revision lookup has no replacement by owner decision 18g.

## Status (2026-12-23)

Every removal that is not waiting on something else is done and has passed exact-head CI. The box stays open for one reason: its wording includes the superseded **media** code, and the media group (`media_gc`, `shared_media`, `media_lease`, `legacy_store`, and the `media-maintenance` / `media-owner-release` CLI) stays until STORE-002 closes, by the owner's earlier decision. Retiring it is the last step, after STORE-002.
