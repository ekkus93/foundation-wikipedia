# REM-008.5 caller inventory of superseded store code (2026-12-18)

Inventory only. No Rust code was deleted or changed. Taken at `f4c01cc2`
(after the saved-article move into the library, `13550643`).

Requirement: [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). Design and
retirement outline: [REM_008_SAVED_STORE_DESIGN_2026-12-18.md](REM_008_SAVED_STORE_DESIGN_2026-12-18.md)
("Retirement"). ADR: [0012](adr/0012-library-store-and-pack-format-v2.md).

## Method

- `grep` for every `wiki_store::<module>` / `crate::<module>` use under
  `crates/`, `tools/`, `desktop/src-tauri/`, split into non-test code
  (everything before a file's `#[cfg(test)]`) and tests/examples.
- Deadness checked with `cargo check --workspace --lib --bins --locked --offline`
  with `pub mod` lines commented out, then reverted (`git checkout`):
  - Commenting out the ten `wiki-pack-builder` media-preflight modules
    (below): **compiles clean**, so they are dead on every non-test path.
  - Commenting out `media_gc`, `media_install`, `media_manifest_install`,
    `media_inventory` in `wiki-store`: fails only at `activation.rs:16-17`.
  - Also commenting out `activation`, `media_lease`, `media_objects`,
    `media_ownership`: fails at `pack_install.rs:46,854` (`safe_id`,
    `ActiveSnapshotStore` in `remove_installed_snapshot`) and
    `shared_media.rs:55` (`media_lease`).
- Live product paths are: `wiki-ffi` (`android.rs`, `saved_offline.rs`,
  `official_packs.rs`, `online_reader.rs`, `reader_state.rs`,
  `article_chat.rs`), `desktop/src-tauri` (`offline_packs.rs`, `lib.rs`,
  `local_ai*.rs`), and the `wiki-pack` CLI (including `convert-v2`,
  `build-dump-pack`, `media-maintenance`, `media-owner-release`).
- "Lines" are the file's total; "prod" is the part before its
  `#[cfg(test)]` module (inline tests are the rest).

## What the live paths use today

- **`wiki-ffi` / desktop**: `library::Library` (v2), `search_index::{SearchHit,
  TermMatch}`, `user_state`, `online_cache`, `legacy_store::{legacy_store_present,
  remove_legacy_store, legacy_store_bytes}` (REM-001), `pack_media::PACK_IMAGE_CSP`,
  and the old-layout saved reader `saved_articles::{list_saved_articles,
  saved_article, open_saved_article, read_saved_image, remove_saved_article,
  SAVE_DOWNLOAD_PREFIX, SAVE_STAGING_PREFIXES}` (only while
  `Library::old_saves_remain()`; `android.rs:757,860-862,939`,
  `saved_offline.rs:258,285-287,359,367,389`).
- **`wiki-pack` CLI**: `convert_v2` uses `pack_media`, `record_codec` and
  `Library::open`; `build-dump-pack` still writes **v1-shaped** packs, so
  `public_dump_pack::write_dump_pack` (`public_dump_pack.rs:1237,1245`, called
  from `pack_build.rs:1008`) needs `catalog::SnapshotCatalog` and
  `pack_install::snapshot_pack_metadata`. `media-maintenance` /
  `media-owner-release` (`main.rs:1074-1165`) use `media_gc`, `media_objects`,
  `media_ownership`.
- **`library` itself** (`library.rs`, `library/saved.rs`) uses `pack_media`,
  `pack_svg`, `record_codec`, `search_index` free functions
  (`canonical_search_text`, `query_expression_matching`, `segment_text`,
  `TermMatch`, `SearchHit`, `SearchError`), `pack_install::{sync_dir,
  create_private_dir}`, and for the old-layout migration source
  `saved_articles::{old_saves, saved_article, saved_image_index,
  saved_image_path, saved_record_path, saved_article_dir, SAVED_DIR,
  stage_save}` and `shared_media::{shared_media_dir, legacy_media_dir}`
  (`saved.rs:23,133,184-187,203,310,385,434-437,608-614,686-764,817`).

## Table: wiki-store modules

| Module (lines / prod) | Non-test callers (file:line) | Path | Replacement | Verdict |
|---|---|---|---|---|
| `media_objects` (808 / 456) | `media_lease.rs:157,173` are tests; `media_gc.rs:12`, `media_install.rs:10`, `media_manifest_install.rs:15`, `media_inventory.rs:6`, `activation.rs:19`; `tools/wiki-pack/src/media_maintenance.rs:11`; builder preflights (dead, below) | v1 stack; CLI-only | `Library` image volumes + saved store | Retire with the v1 stack (phase 3) |
| `media_ownership` (2490 / 1406) | `media_lease.rs:10` (`prepare_registry_path`, `MediaRegistryError`), `activation.rs:20,875+`, `media_gc.rs:13`, `media_install.rs:11`, `media_manifest_install.rs:16`; `media_maintenance.rs:12,326`; builder preflights (dead) | v1 stack; CLI-only | `Library` ownership (REM-008.3) | Retire (phase 3), **after moving the two items `media_lease` needs** |
| `media_gc` (2920 / 938) | `activation.rs:1850,1930` (tests); `media_maintenance.rs:6,286-302` | CLI-only | `Library` GC | Retire with the CLI (phase 2) then stack (phase 3) |
| `media_install` (1152 / 383) | `activation.rs:16,873,1019,…` (v1 activation), `media_manifest_install.rs:9,210,379,729` | v1 stack, no app caller | `Library::install` | Retire (phase 3) with `activation` |
| `media_manifest_install` (863 / 206) | none outside own file and tests | dead | `Library::install` | Retire (phase 3) |
| `media_inventory` (263 / 94) | `activation.rs:17`, `media_install.rs:8,387`, `media_manifest_install.rs:13`; builder `media_inventory.rs:9`, `rendered_*` (dead) | v1 stack | none needed | Retire (phase 3) |
| `media_lease` (212 / 87) | `shared_media.rs:55` (exclusive lease for save/legacy removal); `activation`, `media_gc`, `media_install`, `media_manifest_install`, `media_inventory` | **live** via `shared_media` → `legacy_store` | — | **Keep** while `legacy_store` (REM-001) stays; move `prepare_registry_path`/`MediaRegistryError` into it so `media_ownership` can go |
| `shared_media` (705 / 499) | `legacy_store.rs:29,135,196,201`; `saved_articles.rs:36,321,505`; `library/saved.rs:184,187`; `pack_install.rs:54,358,409-435,875`; `pack_media.rs:440` | live (REM-001 cleanup, old-layout reader, migration paths) | — | **Keep** the path helpers, `listed_in`, lease, and what `legacy_store` uses. Owed-collection sweep (`collection_owed`, `owe_collection`, `settle_collection`, `collect_unlisted_media`, `share_staged_media`, `migrate_legacy_media`) goes after migration qualification, when only migration reads `media/` (phase 4) |
| `pack_media` (744 / 451) | `library.rs:48`; `library/saved.rs:385`; `desktop/.../offline_packs.rs:734,809` (`PACK_IMAGE_CSP`); `v2_pack.rs:22`, `convert_v2.rs:56`, `pack_build.rs:40`, `public_dump_pack.rs:60`; `pack_install.rs:49` | **live** | — | **Keep**. `read_pack_image`, `check_pack_media` have only v1-install/test callers (`saved_offline.rs:712` and `public_dump_pack.rs` tests); trim in phase 3 |
| `pack_svg` (1037 / 682) | `library.rs:526`, `pack_media.rs:225-227`, `public_dump_pack.rs:64,3852`, `map_render.rs:984`, `wiki-source/media_download.rs:12` | **live** | — | **Keep** |
| `pack_install` (2640 / 1274) | Live: `library/saved.rs:434-437,686-695,817` and `legacy_store.rs:27` use `sync_dir`, `create_private_dir`; `public_dump_pack.rs:59,1245` uses `snapshot_pack_metadata`. Everything else (`install_*_pack*`, `list_installed_snapshots*`, `remove_installed_snapshot`, `repair_installed_search_index`, `installed_*`, `collect_media_credits`, `reclaim_abandoned_staging`, `pack_header_names_installed`): tests and examples only (`public_dump_pack.rs` tests 2153+, `wiki-ai/examples/local_answer_eval.rs:167`, `wiki-store/examples/pack_stream_probe.rs`, `tests/pack_install_kill_harness.rs`, `saved_articles.rs:906` test) | helpers live; install family dead | `Library::install` | **Keep** `sync_dir`, `create_private_dir`, `snapshot_pack_metadata` (≈150 lines; move to a small `fsutil`/builder module). Retire the rest (≈1,100 prod) in phase 3 |
| `activation` (2371 / 572) | `pack_install.rs:46,854` (`safe_id`, `ActiveSnapshotStore` in `remove_installed_snapshot`); `media_gc.rs:10`; no app/CLI caller | v1 active-pack; dead on product paths | `Library` (no active pointer) | Retire (phase 3), after untangling `pack_install` |
| `catalog` (1789 / 833) | `search_index.rs:4`, `offline_reader.rs:12`, `pack_install`, `public_dump_pack.rs:58,1237` (`write_dump_pack`, live CLI), `wiki-search/examples/retrieval_suite_runner.rs:32` | write side **live in the builder**; read side v1 | `library.sqlite` (v2) | **Keep until `build-dump-pack` emits v2 directly** (follow-up) |
| `search_index` (1902 / 968) | Live: `android.rs:26,733`, `library.rs:52` (free functions, `TermMatch`, `SearchHit`, `SearchError`). `OfflineSearchIndex` methods built on `SnapshotCatalog` (`replace_persisted_from_catalog`, `rebuild_from_catalog`, `verify_catalog_membership`, `resolve_hit`, `search_verified*`): `offline_reader.rs`, tests, examples only | partly live | `Library` search | **Keep** the shared parts; split the catalog-based half out (needs `catalog` decision) |
| `offline_reader` (921 / 381) | `pack_install.rs:48`, `activation.rs:55,239,266,1073`, `revision_lookup.rs:9`; `wiki-ai/examples/local_answer_eval.rs:170`; tests | v1 reader; dead on product paths | `Library::open_article` | Retire (phase 3); first repoint the example to `Library` |
| `revision_lookup` (121 / 35) | none (`OfflineReader::open_exact_wikidata_revision` has only its own tests; qualified in `STORE_001_WIKIDATA_REVISION_QUALIFICATION_2026-10-22.md`) | dead | **none**: `Library` has a `wikidata_id` index (`library.rs:634-657`) but no exact-revision lookup | Retire (phase 3), but **note the missing replacement**: Wikidata exact-revision navigation has no v2 API yet |
| `legacy_store` (225 / 225) | `android.rs:698,711`; `saved_offline.rs:829,870` (tests); `desktop/offline_packs.rs:993` | **live** (REM-001) | — | **Keep** (legacy-pack cleanup) |
| `saved_articles` (912 / 562) | Old-layout reader: see "live paths". `stage_save` also used by the new store (`library/saved.rs:365`). `save_article` (`:288`, ≈66 lines): tests only (`saved_offline.rs:642,770`, `library/tests.rs:2636`, own tests). `saved_image_digests` (`:545`, ≈18 lines): no callers | reader live; old writer test-only; one fn dead | `Library::save_article` | **Keep** the reader, `stage_save`, constants (migration source). Retire `save_article`, `saved_image_digests` (phase 4) after re-pointing three test fixtures to a test-only helper |
| `shard_io` (187 / 105) | none outside `tests/shard_io.rs` | dead | `Library` record reads | Retire (phase 3) |
| `record_codec`, `user_state`, `online_cache` | `library`, builder, `wiki-ffi`, desktop | live | — | Keep (not in scope) |

## Table: other crates

| Item (lines) | Callers | Path | Verdict |
|---|---|---|---|
| `wiki-pack-builder` `gif_preflight` (303), `jpeg_preflight` (539), `png_crc` (125), `png_preflight` (682), `raster_preflight` (74), `webp_preflight` (424), `rendered_objects` (266), `rendered_local_urls` (612), `media_inventory` (141), `rendered_dependencies` (239) = **3,405** | Only each other, plus `crates/wiki-pack-builder/tests/media_inventory.rs` (193). No `wiki-ffi`, desktop or `wiki-pack` caller. They use `wiki_store::{media_objects, media_ownership, media_inventory}`. Verified by commenting out the `pub mod` lines: workspace `--lib --bins` check passes | **dead** | **Retire now**, with `tests/media_inventory.rs`. Not assessed: `wiki-pack-builder/src/media.rs` (351) |
| `tools/wiki-pack/src/media_maintenance.rs` (465), `main.rs:1074-1165` arms and usage lines, `tests/media_maintenance_cli.rs` (417), `systemd/*media-maintenance*` (3 files), `wiki-store/tests/media_owner_release.rs` (32), `tests/media_ownership_persistence.rs` (52) | CLI subcommands `media-maintenance`, `media-owner-release` over the v1 media registry | CLI-only; operates on v1 registries the apps no longer create | Retire with the v1 stack, but it is STORE-002 qualified work and STORE-002 is held open by the owner. **Owner decision** |
| `wiki-ffi` `saved_offline.rs`, `android.rs` old-save fallbacks (`old_saves_remain()` branches) | `saved_offline.rs:285-287,359,367,389`, `android.rs:757,860-862,939` | live until migration completes | Keep until REM-008.4 qualifies; then delete the fallbacks and the `saved_articles` reader surface they use |
| `convert_v2` (`crates/wiki-pack-builder`, `tools/wiki-pack`) | uses `pack_media`, `record_codec`, `Library` only | live | **Keep**: required v1→v2 conversion. It does not depend on any retiring module |

## Dependency facts that set the order

1. The v1 media stack has no caller from the saved migration, `legacy_store`,
   or `convert_v2`. It is independent of REM-008 at compile level; the TODO
   gates it on REM-008 qualification by policy, not by dependency.
2. `activation` ← `pack_install::remove_installed_snapshot` and
   `safe_id` (`pack_install.rs:46,854`): retire `pack_install`'s v1 half first,
   or together.
3. `media_lease` is used by `shared_media`, which `legacy_store` (REM-001)
   needs, and `media_lease` uses two items from `media_ownership`
   (`prepare_registry_path`, `MediaRegistryError`). Move those, then
   `media_ownership` can go.
4. `catalog` and `search_index` stay while `build-dump-pack` writes v1 packs
   and while `search_index` carries both halves.

## Proposed retirement order

| Phase | What | Gate | Source lines removed |
|---|---|---|---|
| 1. Now | Ten `wiki-pack-builder` media-preflight modules, plus `tests/media_inventory.rs` | none; compile-verified dead | 3,405 + 193 = **3,598** |
| 2. With owner OK | `media-maintenance` / `media-owner-release` CLI, systemd units, their tests | owner (STORE-002 is held open) | ≈ 465 + 92 + 417 + 84 = **≈ 1,060** (plus 3 unit files) |
| 3. After REM-008.4 qualification (migration + device evidence) | `activation` 2,371; `media_gc` 2,920; `media_install` 1,152; `media_manifest_install` 863; `media_inventory` 263; `media_objects` 808; `media_ownership` ≈ 2,350 (after moving 2 items to `media_lease`); `offline_reader` 921; `revision_lookup` 121; `shard_io` 187; `pack_install` v1 half ≈ 1,100 prod (+ ≈ 1,365 inline tests); examples `pack_stream_probe` 228 and tests `activation`, `activation_kill_harness`, `snapshot_state_isolation`, `pack_install_kill_harness` (925). First repoint `wiki-ai/examples/local_answer_eval.rs` to `Library` and decide the Wikidata exact-revision replacement | REM-008.4 + owner | ≈ 13,050 prod + ≈ 1,365 inline tests + ≈ 1,150 integration/example = **≈ 15,600** |
| 4. After migration is complete on devices | `saved_articles::save_article`, `saved_image_digests` (≈ 85); `shared_media` owed-collection sweep and `share_staged_media`/`migrate_legacy_media` (≈ 200 est.); `old_saves_remain()` fallbacks in `wiki-ffi` | REM-008.4, then a release or two of dual-reading | **≈ 300** |
| Later | `catalog` write side, `search_index` catalog half | `build-dump-pack` emits v2 directly (not yet planned in the TODO) | not counted |

Total retirable: **≈ 3.6k now, ≈ 1.1k with owner OK, ≈ 15.6k gated, ≈ 0.3k
later — about 20.6k lines** (the ADR's "about 8,000" covers only the five
media modules, which are 8,233 here).

## Must stay

`library` (+ `library/saved`), `pack_media`, `pack_svg`, `record_codec`,
`user_state`, `online_cache`, `legacy_store`, `media_lease`, `shared_media`
(path helpers, `listed_in`, lease), the old-layout reader half of
`saved_articles` (+ `stage_save`), the three `pack_install` helpers,
`catalog` and the shared half of `search_index` (for now), and
`convert_v2` with the v1 reading it needs.
