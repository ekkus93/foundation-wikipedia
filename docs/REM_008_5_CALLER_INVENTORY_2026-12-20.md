# REM-008.5 inventory of superseded code (read-only, grep-verified at HEAD bd011b00, 2026-12-20)

Builds on docs/REM_008_5_CALLER_INVENTORY_2026-12-18.md (taken at f4c01cc2). Re-verified at HEAD. Changes since:
- Phase 1 of that doc is DONE: 7464381a removed the 10 wiki-pack-builder media-preflight modules + tests/media_inventory.rs (-3,598).
- afdae16c repointed wiki-ai/examples/local_answer_eval.rs to Library, so offline_reader has no example caller left.
- `pack_stamp` is already gone from source (no pack_stamp.rs; only docs mention it). Active-pack setting is gone from OfflineLibrary and from Kotlin code (only stale prose "active pack" in doc comments).
Not run: any build (grep/read only). "Uncertain" marks things I did not prove.

## 0. Gates
- Owner: media-maintenance CLI stays until STORE-002 closes (so media_objects, media_ownership, media_gc stay compiled too: the CLI uses them directly).
- REM-008.4 (mixed old/new qualification) is still unchecked: recent commits (82c798e4, 1e9c9711, 354ffd98, a8415db1) added kill/disk-full/removal-order tests but the item is open, plus device evidence.
- Policy (R-008): retire only after migration is qualified. At compile level the v1 stack is independent of the migration (see section 3).

## 1. What is still live (do NOT remove)
Production callers of old-layout code, all tied to dual-reading:
- `saved_articles` old-layout reader, used only while `Library::old_saves_remain()` (library/saved.rs:129):
  - crates/wiki-ffi/src/android.rs:951-952 (list), 1052-1057 (read_image: loops every old save per image miss = a file scan, only while old saves exist), 1147-1150 (open)
  - crates/wiki-ffi/src/saved_offline.rs:22 (import), 259 (SAVE_DOWNLOAD_PREFIX), 286-288 (`saved_article` + `remove_saved_article` after a new save replaces an old copy), 359-360 (remove), 367-368 (list), 389-390 (get)
  - The migration itself: wiki-store library/saved.rs:23,133,184-187,203,328,626-632,711-783 (`old_saves`, `saved_article`, `saved_image_index`, paths, `stage_save`), invoked at wiki-ffi android.rs:740 (`migrate_saved`).
- `legacy_store` (REM-001 cleanup of per-snapshot packs): android.rs:892 (`has_legacy_packs`), 905 (`remove_legacy_packs`); desktop/src-tauri/src/offline_packs.rs:660-667 (commands), 1145 (`legacy_store_bytes`). Kotlin: OfflinePacksSection.kt:244,583-628, rust/RustOfflineLibrary.kt:169-172. Desktop: lib.rs:1796,1800; SettingsPages.tsx:40-77; libraryChanges.ts:34. Keep: it is the supported way to free old-format packs.
- `shared_media` path helpers/lease (`shared_media_dir`, `legacy_media_dir`, `exclusive_lease`, `listed_in`): used by legacy_store.rs:29,135,196,201, saved_articles.rs:36,..., library/saved.rs:184,187, pack_media.rs:440, pack_install.rs:54. `media_lease` is live through shared_media.rs:55.
- `pack_media` (`PACK_IMAGE_CSP` etc.), `pack_svg`, `record_codec`, `user_state`, `online_cache`: live v2 pieces.
- `pack_install` helpers `create_private_dir` (:272), `prepare_root` (:293, used by saved_articles.rs:29), `sync_dir` (:316): live (library/saved.rs:836, legacy_store.rs:27, saved_articles.rs:29). `snapshot_pack_metadata` (:679): live via builder public_dump_pack.rs:1396.
- Builder `write_dump_pack` (public_dump_pack.rs:1342, from pack_build.rs:1047) still writes v1-shaped output (SnapshotCatalog + snapshot metadata) which `wiki-pack convert-v2` then reads (build_dump_pack.rs:520,556 say "not installable by itself"). So `catalog::SnapshotCatalog` write side + `snapshot_pack_metadata` stay until the builder emits v2 directly. Same for wiki-pack-format v1 (container, manifest, stage, export, objects, filesystem): used by convert_v2 and wiki-pack main.rs; keep.
- `convert_v2` (builder + tools/wiki-pack): required conversion utility; depends on none of the retiring modules (pack_media, record_codec, Library only).

## 2. Retire-able items

Legend: P = production caller outside the item's own retiring group; T = tests/examples only.

### A. wiki-store v1 install/activation/reader family (per-snapshot / active-pack / file-scan)
| Item | Size (total/prod) | Callers | Replacement; used by both apps? | Verdict |
|---|---|---|---|---|
| `activation` (ActiveSnapshotStore = active-pack pointer) activation.rs | 2372 / ~572 | P: none outside group. pack_install.rs:46,854,1320 (safe_id, remove_installed_snapshot), media_gc.rs:10. T: tests/activation.rs, activation_kill_harness.rs:23, pack_install_kill_harness.rs:23, snapshot_state_isolation.rs:15, examples/pack_stream_probe.rs:24, user_state.rs:2580,4127 (inline tests) | `Library` (no active pointer). Yes, both apps | Remove after REM-008.4 (untangle pack_install first). user_state tests at :2580/:4127 need a small rewrite (they use ActiveSnapshotStore as fixture). |
| `pack_install` install family (`install_*_pack*`, `list_installed_snapshots*`, `remove_installed_snapshot`, `repair_installed_search_index`, `installed_*`, `collect_media_credits`, `reclaim_abandoned_staging`, `pack_header_names_installed`) | 2641 / 1274; ~1,100 prod removable | P: none. T: builder public_dump_pack.rs:2379,2513,3930,3977,4065,4667 (tests install a built pack to check it - need a replacement check, e.g. through Library), saved_articles.rs:908 test (reclaim_abandoned_staging), examples/pack_stream_probe.rs:27-129, tests/pack_install_kill_harness.rs:26 | `Library::install`. Yes | Remove after REM-008.4. Keep 4 helpers (section 1). Builder tests need re-pointing first (uncertain how many assert on installed catalog). |
| `offline_reader` (OfflineReader over SnapshotCatalog + OfflineSearchIndex) | 922 / 381 | P: none (activation.rs:55,239,266,1074, pack_install.rs:48, revision_lookup.rs:9 are all in the group). T: tests/offline_search.rs:9, fts_search_probe.rs:22, pack_install_kill_harness.rs:25, activation_kill_harness.rs:25, snapshot_state_isolation.rs:21, examples/pack_stream_probe.rs:26 | `Library::open_article`. Yes | Remove after REM-008.4. |
| `revision_lookup` (`OfflineReader::open_exact_wikidata_revision`) | 122 / 35 | None outside own tests | NONE. Library has a wikidata_id index (library.rs ~634-657) but no exact-revision lookup; was qualified in STORE_001_WIKIDATA_REVISION_QUALIFICATION_2026-10-22.md | Decision needed: drop the capability or port it. Don't remove silently. |
| `shard_io` | 187 / 105 | T only: tests/shard_io.rs:3 | Library record reads / record_codec | Remove with group. CI pin: .github/workflows/pack-inputs-windows-macos.yml:49 runs `--test offline_search --test catalog_persistence --test shard_io`; edit it in the same commit (a missing test target fails CI). |
| `catalog` (SnapshotCatalog) read side | 1790 / 833 | Write side live in builder (public_dump_pack.rs:61,1388). Other callers T: wiki-search/examples/retrieval_suite_runner.rs:32,200,212,1156; examples/pack_stream_probe.rs:25; tests catalog_persistence, catalog_manifest_audit, fts_search_probe, verified_search_rebuild, offline_search, snapshot_state_isolation, activation_kill_harness; builder tests public_dump_pack.rs:2387,2522,4074,4081,4675,4682 | library.sqlite | Keep until `build-dump-pack` emits v2. retrieval_suite_runner example (an RAG-gate-style tool; CI may run it - uncertain, check rust.yml before touching) depends on it. |
| `search_index::OfflineSearchIndex` catalog-based half (`replace_persisted_from_catalog`, `rebuild_from_catalog`, `verify_catalog_membership`, `resolve_hit`, `search_verified*`) | part of 1922 | T: offline_reader.rs:13,310-329, revision_lookup.rs:41,90, pack_install.rs:53, tests (offline_search, fts_search_probe, private_index_permissions.rs:7, verified_search_rebuild, snapshot_state_isolation:23, activation_kill_harness:27); wiki-ffi/examples/scale_probe.rs:31, official_packs/tests.rs:269, builder convert_v2/tests.rs:19, public_dump_pack.rs:2021 use something from search_index (uncertain which half; check before splitting) | Library FTS. Yes | Split after catalog decision. Shared half (android.rs:26,733, library.rs:52-55: `TermMatch`, `SearchHit`, `SearchError`, free fns) stays. |

### B. wiki-store v1 media store (media store)
| Item | Size | Callers | Verdict |
|---|---|---|---|
| `media_manifest_install` | 863 | none outside own file (grep for `media_manifest_install` finds nothing external) | Dead. Remove after REM-008.4. (Could go now, but policy says wait; compile-wise safe.) |
| `media_install` | 1152 | activation.rs:16,873,1020,1193,1298,1854,1934; media_gc.rs:970,1133 (tests); media_manifest_install.rs; T snapshot_state_isolation.rs:17 | Remove with activation. |
| `media_inventory` | 263 | activation.rs:17, media_install.rs:8,387, media_manifest_install.rs:13, media_gc.rs:971,1134 (tests); T snapshot_state_isolation.rs:18 | Remove with the group. |
| `media_gc` | 2920 | P(CLI): tools/wiki-pack/src/media_maintenance.rs:6,286,296,302. Else activation.rs:1851,1931 (tests) | KEEP until STORE-002 closes (owner). |
| `media_objects` | 808 | P(CLI): media_maintenance.rs:11; group: media_gc.rs:12, media_install.rs:10, activation.rs:19, media_inventory.rs:6, media_lease.rs:157,173 (tests). T: tools/wiki-pack/tests/media_maintenance_cli.rs:8, snapshot_state_isolation.rs:19 | KEEP until STORE-002 closes. |
| `media_ownership` | 2490 | P(CLI): media_maintenance.rs:12,326. `media_lease.rs:10` imports `prepare_registry_path`, `MediaRegistryError`. T: tests/media_owner_release.rs, media_ownership_persistence.rs, media_maintenance_cli.rs:9 | KEEP until STORE-002 closes; then move those two items into media_lease/legacy_store, then delete. |
| `media_lease` | 212 | live via shared_media.rs:55 -> legacy_store | KEEP. |
| `shared_media` owed-collection sweep: `collection_owed` (:136), `owe_collection` (:146), `settle_collection` (:162), `share_staged_media` (:230), `collect_unlisted_media*` (:317,327), `migrate_legacy_media` (:411) | ~200 est. | `owe_collection`: saved_articles.rs:320,466, pack_install.rs:410,877, legacy_store.rs:115 (P: legacy removal uses it). `settle_collection`: saved_articles.rs:341, pack_install.rs:435. `collection_owed`/`collect_unlisted_media`: pack_install.rs:358-359, saved_articles.rs:743,749 (the latter probably tests - uncertain). `migrate_legacy_media`: no callers outside shared_media.rs | `migrate_legacy_media` looks dead now (uncertain: check its own tests only). Remove sweep pieces after old saves are gone on devices and the old save writer is retired. legacy_store still uses owe_collection: keep that one until legacy_store goes. |

### C. Old save layout (legacy saved-article folders)
- `saved_articles::save_article` (:289, ~66 lines): P none. T: wiki-ffi saved_offline.rs:643,951 (fixtures that build an old-layout save for migration tests), library/tests.rs:2660.., library/tests/faults.rs:293.., kill.rs:507,524 (migration fixtures). Remove after REM-008.4 only if the fixtures get a test-only helper (it is the old-layout writer the migration tests need; do not delete without that).
- `saved_articles::saved_image_digests` (:546, ~18 lines): zero callers. Remove now (safe, tiny).
- `Library::old_saves_remain` branches in wiki-ffi (android.rs:951,1052,1149; saved_offline.rs:359,367,389) and the `saved_articles` reader/`stage_save`/constants: needed until every installed copy has migrated (migration runs at open, android.rs:740, with a time budget, so a big library may take several opens). Remove after REM-008.4 plus one or two releases of dual reading. Note: image-miss file scan in android.rs:1055-1060 vanishes with it.
- Desktop: desktop/src-tauri/src/saved_offline.rs does not call saved_articles directly (grep: only list through Library, :228); desktop gets old-save reading through wiki-ffi's `OfflineLibrary`/library functions. (Uncertain whether the desktop opens saved items via the wiki-ffi saved_offline.rs path - no direct wiki_store::saved_articles import found in desktop/src-tauri/src.)

### D. Builder / CLI
- `tools/wiki-pack/src/media_maintenance.rs` (465), main.rs:1074-1165 arms and usage lines 51-53, `tools/wiki-pack/tests/media_maintenance_cli.rs` (417), `tools/wiki-pack/systemd/` (3 files), wiki-store tests `media_owner_release.rs` (32), `media_ownership_persistence.rs` (52): OWNER decision, kept until STORE-002 closes. No CI workflow references them (grep of .github, scripts found no media-maintenance), but `cargo test --workspace` runs the tests.
- `crates/wiki-pack-builder/src/media.rs` (351, `check_media_completeness`): only caller is tests/media_completeness.rs (T). Not an old-design piece per se (visual-completeness check); not assessed as superseded. Uncertain: leave unless the owner says the declared-inventory check is obsolete (it also pulls wiki_pack_format::{manifest, objects, export}).

### E. UniFFI / Kotlin / desktop surface
- No exported UniFFI function belongs to a retiring design except `has_legacy_packs` / `remove_legacy_packs` (android.rs:891,900), which are live (REM-001). So removing sections A-D requires NO UniFFI export change and no Kotlin regeneration.
- Stale prose only: "active pack" in doc comments at crates/wiki-ffi/src/android.rs:1538,1686,2906,2961. These flow into android/app/src/main/java/uniffi/wiki_ffi/wiki_ffi.kt (lines 4568,4582,5023,5061,7506,7749), which CI regenerates and diffs (`.github/workflows/android-ffi-bridge.yml:54-55`, `git diff --exit-code`). Fixing the comments means regenerating the Kotlin file (android/scripts/generate-uniffi-kotlin.sh) in the same commit. Also stale Kotlin comments mentioning "active pack": ArticleReader.kt:108,113; ReaderLinks.kt:218,237,252 (plain comments, no regeneration). Androidtest comments in CrossPackSearchTest.kt, PackImagesUiTest.kt, AppAccessibilityUiTest.kt (not examined in detail).
- Desktop TS/Tauri: no active-pack/stamp/media-store code. Only the legacy-pack removal commands (live). desktop `read_dir` at offline_packs.rs:244 is a user-picked import folder scan, and :1113 a bounded size walk for the usage display: not superseded.
- File-scan paths remaining: library.rs:963,993 (incoming/ import dir, v2, fine); old-layout scans in saved_articles.rs:390,512,692 and shared_media.rs:284,350,369,427 and legacy_store.rs (cleanup); activation/pack_install scans (retire with group). The only scan on a hot path is android.rs:1055 (only while old saves remain).

## 3. Dependency facts that set the order
1. v1 media stack is independent of the migration at compile level (nothing in library/saved.rs or legacy_store uses media_objects/ownership/gc/install/inventory/manifest_install); media_lease uses 2 items from media_ownership.
2. `activation` is referenced by `pack_install.rs:46,854,1320` and `media_gc.rs:10`: retire activation + pack_install v1 half + media_install/inventory/manifest_install together. media_gc and the CLI must stay compiling until STORE-002 closes, and media_gc imports activation (media_gc.rs:10) and media_install (media_gc.rs:970,1133 tests): so while the CLI stays, either keep activation/media_install/inventory too or cut those imports from media_gc first (they are in its tests at 1851/1931/970/971/1133/1134; verify; media_gc.rs:10 is the non-test `use`). This makes "retire v1 stack now, keep CLI" non-trivial: STORE-002 close is effectively the gate for the whole media group.
3. `pack_install` helpers and `shared_media` are needed by live legacy_store/saved code.
4. `catalog`, builder `write_dump_pack`, `snapshot_pack_metadata` stay while `build-dump-pack` writes v1.

## 4. Proposed removal order (small commits; each: cargo fmt/clippy/test as in CLAUDE.md)
Already done: builder media-preflight modules (-3,598); eval example repointed.
1. Now (no gate, trivial): delete `saved_articles::saved_image_digests` (~18). `refactor(rem-008): remove an unused saved-image digest scan`.
2. Now (docs only): fix stale "active pack" wording: Kotlin comments (no regen) in one commit; the Rust doc comments in android.rs plus regenerated wiki_ffi.kt in another (so the CI diff passes).
3. Decision commit (docs): owner decides (a) Wikidata exact-revision lookup: port to Library or drop; (b) whether STORE-002 closes, which gates group B and the CLI.
4. After REM-008.4: re-point fixtures. Add a test-only old-layout save writer to replace `saved_articles::save_article` in saved_offline.rs:643,951 and library tests; re-point builder public_dump_pack tests (2379..4667) that call install_custom_pack/installed_shard_inventory to check the dump pack without the v1 install path; rewrite user_state.rs:2580,4127 tests off ActiveSnapshotStore.
5. After 4: remove v1 reader + install stack as one or two commits: `offline_reader`, `revision_lookup` (per decision), `shard_io`, `activation`, `pack_install` v1 half, wiki-store tests activation*, snapshot_state_isolation, pack_install_kill_harness, offline_search, fts_search_probe, verified_search_rebuild, example pack_stream_probe, and edit .github/workflows/pack-inputs-windows-macos.yml:49 (drops offline_search, shard_io; catalog_persistence stays while catalog stays). Blocked in part by item 2 of section 3 if the CLI is still present: do `media_install`/`media_inventory`/`media_manifest_install` + the activation import in media_gc together, or wait for STORE-002.
6. After STORE-002 closes (owner): remove CLI arms, media_maintenance.rs, its tests + systemd files, then `media_gc`, `media_objects`, `media_ownership` (first moving `prepare_registry_path`/`MediaRegistryError` into media_lease), `media_install`, `media_inventory`, `media_manifest_install`.
7. After devices are migrated + one or two releases: remove old-save fallbacks (`old_saves_remain` branches, `saved_articles` reader, `save_article`), owed-collection sweep and `migrate_legacy_media` in shared_media, then (if REM-001 cleanup is retired too) `legacy_store`, `media_lease`, rest of `shared_media`.
8. Later: when `build-dump-pack` emits v2 directly: `catalog`, `OfflineSearchIndex` catalog half, `write_dump_pack` v1 shape, `snapshot_pack_metadata`, wiki-pack-format v1 pieces and the retrieval_suite_runner/pack_stream_probe-type examples (not counted).

## 5. Estimated lines removed (source lines, from file totals; estimates marked ~)
| Step | Lines |
|---|---|
| done: builder preflights + test | 3,598 |
| 1 saved_image_digests | ~18 |
| 5 (v1 reader/install, excluding media group): activation 2,372 + offline_reader 922 + shard_io 187 + revision_lookup 122 (if dropped) + pack_install v1 half ~1,100 prod (+~1,365 inline tests) + tests activation 109, activation_kill_harness 272, pack_install_kill_harness 242, snapshot_state_isolation 305, offline_search 711, fts_search_probe 215, verified_search_rebuild 130, shard_io 29 + example pack_stream_probe 229 | ~8,300 (incl. inline tests)|
| 6 media group + CLI: media_gc 2,920 + media_install 1,152 + media_inventory 263 + media_manifest_install 863 + media_objects 808 + media_ownership 2,490 + CLI 465 + CLI tests 417 + wiki-store media tests 84 + systemd/main.rs arms ~100 | ~9,560 |
| 7 old-save fallbacks + shared_media sweep + save_article | ~300 (+ legacy_store 225, media_lease 212 later) |
| 8 later (catalog 1,790 + search_index half, v1 format) | not counted |
Remaining retirable at HEAD, excluding "later": ~18,200 lines (about 6,300 of them in step 6 media files that are gated by the owner). Previous doc's 20.6k total minus the 3.6k already done is ~17k; my figure is higher because it now counts the inline tests of pack_install and the integration tests; treat all as +-15%.

## 6. Risks
- CI pins: pack-inputs-windows-macos.yml:49 names three wiki-store test targets; deleting a test file without editing this fails CI. android-ffi-bridge.yml:54-55 diffs generated Kotlin: any doc-comment edit to an exported item needs regeneration. `cargo test --workspace` runs every integration test/example build; examples count (`cargo clippy --all-targets`), so deleting a module requires deleting/re-pointing its examples in the same commit.
- Tests that pin the retiring code also pin migration fixtures (saved_offline.rs, library/tests*, faults.rs, kill.rs build old-layout saves with `saved_articles::save_article`); removal must not hide a failing migration case (R-008).
- Wikidata exact-revision navigation has no v2 replacement.
- `media_gc` imports activation/media_install: STORE-002 (kept open by owner) effectively keeps the v1 media group compiling.
- CLAUDE.md/ADR text mentions (ADR 0012 section 6 "Removed when this lands", implementation-status paragraph at line 27; spec table lines 292/295/303 in remediation TODO) should be updated in the same docs commit as each removal; TODO REM-008.5 stays unchecked until exact-head CI evidence is committed.
