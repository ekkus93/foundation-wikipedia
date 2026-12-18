# REM-007.4 — Capstone qualification of converter/rebuild versioning across generations

Tested code: `master` at `b399345335c3e6d6413751cc627fb7294a65cd44`; `wiki-pack` and the nine library crates built and tested from that tree on 2026-12-17. This records [REM-007.4](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md) for [R-007](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-007): "Export/install a second-generation official update and explicitly approved custom rebuild; test changed images, key rotation, interrupted publication and registry reopen." R-007's acceptance: "two real or representative pinned source generations are built/converted, exported and installed as an authorized update. Test unchanged retries, changed articles/images, registry reopen, failed publication, custom replacement review and official rotation. Preserve byte-equivalent canonical records/images and attribution when converting v1; no re-download is required solely for format conversion."

**Outcome: qualified, no implementation change needed.** The converter-side versioning of REM-007.2/.3 and the installer-side replacement/rotation of REM-004 compose into every scenario R-007.4 names, through the production `convert` entrypoint and the public `Library`. Two capstone regression tests pin the full export→install loop across generations; the pieces they tie together were each already qualified by their own items. The supported repeated builds neither strand changed content at a conflicting family/version, nor re-download solely for format conversion, nor introduce an unauthorized replacement.

## What this qualifies

REM-007.4 is the capstone that the three prior sub-items and REM-004 were each building toward. It adds no new behaviour; it proves the existing primitives hold together end-to-end:

- **REM-007.2** gave the converter a carried registry that versions changed content one above the last published version and keeps unchanged retries idempotent.
- **REM-007.3** made that publication recoverable (resume by byte-comparison, refuse a differing pack) and kept a reused image volume's dependency resolvable.
- **REM-004** established that an official pack retires older versions of its own family, that a key rotation keeps the family, and that a custom pack replaces nothing except by an explicitly approved `install_replacing` naming the exact installed packs.

The capstone runs these together: a second generation is exported, installed as an authorized update, and exercised across the failure and rotation paths R-007's acceptance lists.

## Verification

### Permanent capstone tests

Both live in `crates/wiki-pack-builder/src/convert_v2/tests.rs` and drive the production `convert` entrypoint and the public `Library` (no internals), with the throwaway `[7; 32]` key and matching keyring — the sanctioned pattern from `signed_conversions_install_as_official_packs` and the REM-007.2 test. A new `v1_pack_at` fixture presents two generations at different snapshot dates (a key's validity window is checked against the pack snapshot), and a `rotated_keyring` helper models a publisher that rotated to a second key while keeping the first pinned.

- `an_official_update_with_changed_images_and_a_rotated_key_survives_an_interrupted_publication` — the official path, covering changed images, key rotation, interrupted publication and registry reopen in one loop:
  - generation 1 (snapshot 2026-11-01) publishes at version 1 and installs under the first key;
  - the publisher rotates to a second key and the library reopens under the rotated keyring — generation 1 stays trusted (its snapshot is inside the first key's now-retired window);
  - generation 2 (snapshot 2026-12-01) changes page 1's revision and text and gains a fresh image while page 2 is unchanged: it versions the whole subject to 2, reuses the two unchanged images, and ships only the fresh image in a new volume (`enwiki/images/capstone/02`) of the same family;
  - an **interrupted publication** is reconstructed exactly as a crash between the per-volume registry save and the end-of-subject save leaves it (volume landed and recorded, article packs never published, version not yet recorded); the resume re-versions to 2, ships no volume again, and restores the registry the uninterrupted run recorded;
  - the changed generation installs as an authorized update: the rotated key verifies it, its higher version retires version 1, the earlier volume stays because the update still names it, and search serves the changed revision;
  - across library and **registry reopen**, the update persists, the registry still reads version 2, and an **unchanged retry** reproduces the same bytes, consumes no version, and `is_installed` recognises it as already installed — nothing is re-downloaded or re-imported merely because the conversion ran again.
- `an_explicitly_approved_custom_rebuild_replaces_only_the_generations_it_names` — the custom path, covering the custom-replacement review:
  - three generations of one definition (page 1 changes gen1→gen2, page 2 changes gen2→gen3, images never change) version up 1→2→3 under the carried registry, keeping the family identity and shipping no new volume;
  - a bare install of the changed rebuild installs beside version 1 and retires nothing — a custom version claim alone is no replacement;
  - a replacement naming a pack of another family is refused (`InvalidReplacement`); a declined approval installs and retires nothing (`Declined`);
  - the explicitly approved `install_replacing` retires exactly the generations it names (the approval callback saw precisely those digests), leaves the volume the rebuild still depends on in place, and touches neither an official bystander pack nor another definition's custom family; the library then serves the third generation's revisions and the unchanged images.

Together these exercise every case R-007's acceptance names: unchanged retries, changed articles and images, registry reopen, failed/interrupted publication, the custom replacement review, and official key rotation — with byte-equivalent canonical records and images (the resume reproduces the uninterrupted run's bytes; the retry is byte-identical) and no re-download.

`cargo test -p wiki-pack-builder --lib convert_v2` → 11 passed, 0 failed. Full workspace `cargo test --workspace --locked` → 1748 passed, 0 failed. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` clean. `python3 -m unittest discover -s scripts` → 672 OK and `scripts/verify_fixture_provenance.py` verified (the Python suite requires `jsonschema==4.23.0` from `scripts/requirements-rag003.txt`; it passes under an interpreter with that dependency, as CI provides).

## Exact supported workflows recorded

- Export a second-generation official update: `wiki-pack convert-v2 --sign <publisher-key-file> --registry <dir> <out-dir> --subject <name> <v1.wpack>...`, where `<dir>` carries the published versions, buckets and image volumes across generations and `<out-dir>` stays fresh. The changed generation exports one version above the last and the installer accepts it as an authorized update, retiring the older version once the new pack is in place.
- Key rotation keeps the family: a generation signed by the publisher's new key still supersedes the version signed by the old key, because family identity is (project, kind, publisher, lineage) and both keys stay pinned. Installed packs of either key remain trusted across the rotation.
- Interrupted publication recovers by re-running the same conversion into the same output directory and registry (REM-007.3): a published pack is verified byte-for-byte and kept, a missing one is published, a differing one is refused.
- An explicitly approved custom rebuild: the converter versions the rebuild under the carried registry, and the app installs it with `Library::install_replacing` naming exactly the installed custom generations to retire, after the person confirmed those packs. A custom version alone never replaces; a declined approval installs nothing.
- No re-download is required: every step above works from the local v1 inputs and the carried registry, exactly as a normal conversion does; an unchanged retry is recognised as already installed.

## Limitations

- The official end-to-end path is exercised with the throwaway `[7; 32]` key and a matching test keyring, as in REM-007.1/.2. The CLI's `convert-v2 --sign` only accepts a key pinned in the app (`OFFICIAL_KEYS`), and `library-install` verifies against those pinned keys, so a real-source official second-generation export/install with the production publisher key remains an owner-gated step over this same qualified code path; it is not checked off here.
- Custom builds through `build_output.rs` still publish self-contained version-1 families with no carried registry (each build is its own family and removes the registry). Turning a build-job artifact into a versioned update artifact — and wiring the app's replacement-approval UI to call `install_replacing` on it — is a build-job integration step beyond this qualification item; R-007's acceptance is met without it, because a self-contained version-1 custom family neither strands content (custom versions block nothing) nor replaces anything without explicit approval. The converter path qualified here (`convert-v2 --registry`, and the `convert` entrypoint the build job and apps call) is the rebuild/conversion service R-007 governs.
- The version is per subject, not per image volume or bucket (REM-007.2's limitation, unchanged): any change versions the whole subject up one.

## Evidence

The permanent capstone tests live in the tree at `crates/wiki-pack-builder/src/convert_v2/tests.rs` (`an_official_update_with_changed_images_and_a_rotated_key_survives_an_interrupted_publication` and `an_explicitly_approved_custom_rebuild_replaces_only_the_generations_it_names`). No external build card is referenced; the evidence is the committed tests plus the exact-head CI below.

## CI

Exact-head CI for the pushed code head `b399345335c3e6d6413751cc627fb7294a65cd44`, read from GitHub after the push so the committed evidence is self-contained. A code head runs all three workflows; all passed:

| Workflow | Run | Conclusion |
| --- | --- | --- |
| Rust workspace | 50227977521 | success |
| Android FFI bridge | 50227977512 | success |
| Platform shells | 50227977516 | success |