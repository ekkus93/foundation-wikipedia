# REM-007.2 — Stable family partitions and durable monotonic conversion versions

Tested code: `master` at `e2e149bd25b3e3d1c2d4bfe5775914b9e0511986`; `wiki-pack` rebuilt from that tree on 2026-12-17. This records [REM-007.2](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md) for [R-007](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-007), the correction the [REM-007.1 reproduction](REM_007_1_GENERATION_IDENTITY_2026-12-17.md) showed to be necessary.

**Outcome: implemented and verified.** The converter no longer stamps every manifest `version: 1`. The conversion registry now records, per subject, the manifest version its last published packs carry and a SHA-256 of the content they hold. A conversion whose content matches that hash reuses the version, so an unchanged retry neither consumes a version nor changes the artifact digest; changed content publishes one version above what the registry last published, so the installer accepts it as an update to the same family instead of stranding it as `Superseded`. Family partitions (`pack_id`, `lineage`, bucket assignment) are unchanged and remain stable across generations.

## What changed

All in `crates/wiki-pack-builder/src/convert_v2.rs` and the `wiki-pack convert-v2` CLI:

- **`Registry`** gains two `#[serde(default)]` maps, `versions` (subject → last published manifest version) and `content_hashes` (subject → SHA-256 of the content that version holds). The registry format bumps to version 2; version-1 registries still load (the new fields deserialize empty), and only a registry newer than 2 is refused.
- **Content hash.** `convert_subject` hashes, over the subject's merged inputs, every page's `(page_id, revision_id, frame_sha256)` plus every image SHA the articles actually use. It is deterministic for the same inputs and changes when an article, revision or used image changes.
- **Version decision.** If the registry's stored content hash equals the new one, the conversion reuses the stored version; otherwise it publishes `stored + 1` (first publication is 1). The chosen version and hash are written back to the registry after the subject's packs are published.
- **`ConvertOptions::registry_dir`.** `None` keeps the registry in the output directory, as before. Pointing it at a directory that survives the output lets each generation's output directory stay fresh (the converter still refuses a used output directory) while the registry carries the published versions, buckets and image volumes across generations. The CLI exposes it as `--registry <dir>`.
- **`base_manifest` / writers / `OutputPack`.** The version is threaded from the decision into every manifest; `OutputPack` now reports it, and the CLI prints it (`… lineage v<version> … bytes …`).

No installer change was needed: `install_blocker` already accepts an official pack whose `version` is strictly greater and `replaced_by` already retires the older versions — REM-007.1 showed the only missing piece was a converter that ever produces such a version.

## Verification

### Permanent regression test (official path)

`crates/wiki-pack-builder/src/convert_v2/tests.rs::a_changed_generation_versions_above_the_published_one_and_installs_as_an_update` inverts the REM-007.1 official-variant assertions. It builds two representative generations of one subject (page 1 changed across them: revision 1001→2001 and new text; page 2 unchanged; one shared image), converts them through the production `convert` entrypoint against one persistent registry, and installs through the public `Library` with the throwaway `[7; 32]` key and matching keyring (the same sanctioned pattern as `signed_conversions_install_as_official_packs`). It asserts:

- generation 1 publishes at **version 1**;
- an unchanged retry reuses **version 1** and is **byte-identical** (same digest, `cmp`-equal files), consuming no version;
- the changed generation publishes at **version 2** and keeps generation 1's `pack_id`/`lineage` (stable family identity);
- the installer **accepts** the changed official generation (no `Superseded`), the library then serves **revision 2001**, and the superseded version-1 packs are **retired**.

`cargo test -p wiki-pack-builder --lib convert_v2` → 6 passed, 0 failed. Full workspace `cargo test --locked` → 1743 passed, 0 failed. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` clean.

### End-to-end through the published CLI (real pinned sources)

Two pinned v1 job packs of the same subject from the 2026-11-01 generation, converted with the published CLI against one `--registry` directory (unsigned, so custom):

| Step | Input | Article pack | Version | Article digest |
| --- | --- | --- | --- | --- |
| first | `jobs/enwiki-earthspace-050/pack.wpack` (456 articles) | `enwiki-earthspace-01`, `enwiki/earthspace/01` | **v1** | `f09f23c0c31d1554…8ecd` |
| unchanged retry | same input | `enwiki-earthspace-01` | **v1** | `f09f23c0c31d1554…8ecd` (identical) |
| changed content | `jobs/enwiki-earthspace-016/pack.wpack` (490 articles) | `enwiki-earthspace-01` | **v2** | `355d16ffb61ab314…77d88e` |

The retry republished the same digest with the images already in the registry (`images reused 216`, no new volume); the changed content produced a new digest and a new image volume (`enwiki-images-earthspace-02`, `images reused 1`). The final registry reads `versions: {earthspace: 2}`, `content_hashes: {earthspace: be2428d58c497906…34c}`, 418 images. Verbatim output is preserved on the build card (below).

Because these CLI packs are unsigned, `library-install` treats them as custom claims and would place both versions side by side; the official update-replaces path (strictly-higher version retires the older) is the regression test above and the wiki-store ordering tests it reuses.

## Exact supported workflows recorded

- Convert with a carried-forward registry: `wiki-pack convert-v2 [--sign <publisher-key-file>] --registry <dir> <out-dir> --subject <name> <v1.wpack>...`. Each `<out-dir>` is still fresh; `<dir>` holds `registry.json` across generations. Without `--registry` the registry lives in `<out-dir>` (the previous behaviour).
- The publisher key file is passed to `--sign` only, per the handoff rule that packs are signed only through `wiki-pack`; the key must be one pinned in the app.
- Install: `wiki-pack library-install <library-dir> <pack.wpack>...` (the apps drive the same `Library` through FFI). An official changed generation now installs as an update; its family's older versions are retired once the new pack is in place.

## Limitations

- The version is **per subject**, not per image volume or per bucket: any change to a subject's published content versions the whole subject up one. A generation that ships no new image volume simply re-lists the existing one; the article pack still versions up. This is monotonic and family-stable, which is what R-007 requires, but it is coarser than per-volume versioning.
- Custom builds through `build_output.rs` still publish at version 1 with no carried registry (each build is self-contained and removes the registry). Rebuilds-as-updates for custom families remain gated on authenticated custom family identity (REM-004, REM-007.4); this change does not alter that.
- The official end-to-end path is exercised with the throwaway key, as in REM-007.1; production signs with the pinned publisher key over the same code path.
- Interrupted publication, registry-reopen-after-failure and the custom-replacement review are REM-007.3/.4 scope and are not exercised here.

## Evidence

Build card `scratch/rem-007-2/`: `cli-report.txt` (the verbatim three-step CLI run above), `registry.json` (the carried-forward registry with `versions`/`content_hashes`), and the three output directories. The permanent regression test lives in the tree at `crates/wiki-pack-builder/src/convert_v2/tests.rs`.

## CI

Exact-head CI for the pushed head `32041502e409241d8a2aa13969fdfdb24a53534e` (code head `e2e149bd25b3e3d1c2d4bfe5775914b9e0511986` plus this record). The push range included the code head, so all three workflows ran on that head; all passed. The run IDs were read from GitHub after the push and are recorded here so the committed evidence is self-contained:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50187907506 |
| Android FFI bridge | 50187907611 |
| Platform shells | 50187907620 |