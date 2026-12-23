# REM-008.5 — retirement of superseded store code (2026-12-22, in progress)

**Remediation ID / requirement:** REM-008.5 / [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008). Inventories: [2026-12-18](REM_008_5_CALLER_INVENTORY_2026-12-18.md), [2026-12-20](REM_008_5_CALLER_INVENTORY_2026-12-20.md). No checklist box is ticked by this document.

Work stopped at a checkpoint part-way through. Everything listed as removed is on `master`; nothing is held back on a branch.

## Removed

| Commit | What | Lines |
| --- | --- | --- |
| `test(rem-008): check built packs and lay out old packs without the old installer` | Builder tests stage a built pack and check it directly; `wiki-ffi/tests/mixed_library.rs` lays out the old installed pack itself. | preparation |
| `refactor(rem-008): remove the v1 pack installer` | `wiki-store/src/pack_install.rs` (2,641), `tests/pack_install_kill_harness.rs` (242), `examples/pack_stream_probe.rs` (229) and its steps in `android-codec-probe.yml`; one reclaim test in `saved_articles.rs`. | about 3,160 deleted, 400 added |
| `refactor(rem-008): remove the v1 shard reader` (2026-12-23) | `wiki-store/src/shard_io.rs` (187), `tests/shard_io.rs` (29), `--test shard_io` in `pack-inputs-windows-macos.yml`. Its corrupted-magic check moved to the `record_codec` tests. | 216 deleted |

Kept from the installer: `create_private_dir`, `prepare_root`, `sync_dir` (now `private_dirs.rs`), `snapshot_pack_metadata` and its constants (now `snapshot_metadata.rs`, used by the dump builder), the display-limit refusal test, and the altered-catalog-schema test (now in `catalog.rs`).

The old installer's directory tree was compared once with the hand-laid one in `mixed_library.rs`. The hand-laid tree leaves out `search.sqlite`, `.media-lease.sqlite` and an empty `staging/`, and writes `{}` as the installer record; nothing reads any of these from an old pack before removing it.

## Left to do

`saved_articles::saved_image_digests`, listed here before, was already gone: `75196eb1` removed it.

Callers below were checked on 2026-12-22; check again before deleting.

1. `activation.rs` (2,372) with `tests/activation.rs`, `tests/activation_kill_harness.rs` and `tests/snapshot_state_isolation.rs`; rewrite the `user_state.rs` test that switches snapshots. `media_gc.rs` imports it for one function, `release_inactive_snapshot_pack_and_reclaim_media` (active-pack only, not used by the CLI), which has to go with it. That edits the media group, and the STORE-002 progress notes of 2026-10-27 cite the function, so say so to the owner.

## Kept

- The media group and the `media-maintenance` / `media-owner-release` CLI (owner: until STORE-002 closes), and `shared_media`, `media_lease`, `legacy_store`.
- The old-layout saved reader and writer in `saved_articles` (migration source and its test fixtures).
- `catalog`, `search_index`, `pack_media`: used by the dump builder, the library and the conversion.
- `convert_v2` and `write_dump_pack`.

## Owner decision needed

- **Exact-revision Wikidata lookup** (`revision_lookup.rs`, on `offline_reader.rs`): no app or CLI calls it, and `Library` has no replacement. Drop the capability, or port it first? Both modules stay until this is decided.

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
