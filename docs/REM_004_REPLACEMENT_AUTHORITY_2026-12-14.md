# REM-004 — Replacement is limited to an authenticated family (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-004 / F04 / TRUST-003, SEC-001, MOBPACK-002, UPD-002, ARCH-001. Requirement [R-004](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-004).

**Exact tested code SHA:** `874a65f72aa3ea5790482be21563319e560987be` (one commit). This document changes no code.

## Baseline failure and corrected behavior

The library keyed supersession on the lineage string alone:

- `(lineage, version)` was unique across every pack.
- An install removed every installed pack of the same lineage with a lower version.
- An install was refused if any pack of that lineage had an equal or higher version.

Lineage, version and definition ID are unsigned claims in a custom pack. So an unsigned pack could delete or permanently block an official family by claiming its lineage.

New regressions in `crates/wiki-store/src/library/tests.rs`, run against the baseline:

| Test | Baseline outcome |
| --- | --- |
| `a_custom_pack_cannot_replace_an_official_family` (official v1, then an unsigned custom v2 claiming its lineage) | panicked: `the official pack was deleted` |
| `a_custom_pack_cannot_version_block_an_official_family` (custom claiming version 2^63−1 first) | panicked: `the official pack was refused: Err(Superseded { installed: 9223372036854775807 })` |

Corrected behavior (`wiki_store::library`, used by both apps through `OfflineLibrary`):

- **Family identity.** A family is (project, kind, authority, lineage).
  - The authority is `official:<publisher>` for a pack whose embedded signature verified under a pinned key of that publisher, or `custom` for every unsigned pack.
  - It is stored per pack (`authority`, schema version 3).
  - One version per official family is enforced by a partial unique index. Custom packs, being claims, may share a lineage and version.
- **Official supersession** is unchanged within a family (ADR 0012). A verified newer version of the same publisher's family retires older versions once it is durably published. A rotated key keeps the publisher, and so the family. An equal or newer installed version of that family refuses an older one (`Superseded`).
- **Custom packs** neither block nor replace anything by version. A custom install sits beside every other pack.
  - A custom replacement needs `Library::install_replacing(…, replacing, approve)`. It names the exact installed digests to retire, and each must be a custom pack of the same project, kind and lineage. Otherwise nothing is installed (`InvalidReplacement`).
  - The approve callback's `PackSummary.replaces` lists what will be removed, so a review can bind the incoming digest to the exact installed data.
  - An official pack accepts no named replacement.
  - Ordinary installs (`install`, `install_file`, folder import, download) pass none. Generic file or folder consent therefore never authorizes a deletion.
- **Recovery.** Replacements are recorded (`replacements(new, old)`) in the transaction that stages the new pack. On open, recovery finishes only two kinds of replacement, and only once the new pack is ready:
  - recorded replacements;
  - older versions of an official family.

  A failed install's record goes with its staging row.
- **Migration.** A version 1 or 2 library is migrated by rebuilding the packs table in one transaction, with a foreign-key check. Each row keeps its data, and its authority comes from the publisher it recorded. Nothing is deleted. Earlier versions could not hold two packs with one `(lineage, version)`, so no stored collision is possible.
- **Image dependencies and removal.**
  - An article pack depends only on a volume of its own project and authority (`InstalledPack::uses_volume`). Only those keep a volume from removal, and only a newer volume of the volume's own family stands in for it.
  - The apps' "missing image volumes" uses the same rule, so a custom volume never satisfies an official pack, nor the reverse.
- **Official catalog.** Download plans count only the catalog publisher's verified volume of the same project. Update offers need the catalog publisher's verified pack of the same project, kind and lineage.

## Tests and environment

Library (`cargo test -p wiki-store --lib library::`, 37 run):

| Test | What it shows |
| --- | --- |
| `a_custom_pack_cannot_replace_an_official_family`, `a_custom_pack_cannot_version_block_an_official_family` | REM-004.1 regressions |
| `official_and_custom_families_never_cross_in_either_direction` | custom v7 first does not block official v1; official v2 retires official v1 only; a later custom v3 claim removes nothing |
| `publishers_do_not_replace_each_other_and_a_rotated_key_keeps_the_family` | two publishers on one lineage both stay (v5 and v9); after rotation a version signed by the new key retires the old-key version of its family, never the other publisher's |
| `another_project_or_kind_is_another_family` | an official image volume claiming an article pack's lineage, or another project, does not replace it |
| `two_custom_packs_claiming_one_identity_install_side_by_side` | same definition, lineage and version, different content: both install; the newer revision is read and searched; an older claimed version installs too |
| `a_custom_replacement_retires_only_the_custom_packs_it_names` | naming an official pack, another lineage or an unknown digest installs nothing; a valid named replacement shows `replaces` to the reviewer and removes exactly that pack; an official pack takes no named replacement; a declined replacement removes nothing |
| `an_interrupted_custom_replacement_is_finished_on_open` | a recorded replacement is finished on reopen; a bystander pack of the same lineage is kept |
| `a_volume_is_protected_only_by_its_own_authoritys_article_packs` | a custom pack naming an official volume does not protect it; an official article pack does |
| `a_superseded_version_left_by_an_interrupted_install_is_removed_on_open`, `a_rebuilt_pack_with_the_same_name_is_a_different_pack`, `a_newer_volume_replaces_the_older_one` (updated) | same-family official supersession, refusal of an older version and crash recovery still work |
| `a_schema_1_library_is_migrated_keeping_its_packs` (updated) | migration to schema 3 keeps every pack |

FFI: `a_custom_claim_never_replaces_or_hides_an_official_family` (`crates/wiki-ffi/src/android.rs`):

1. Installs the official science pack and volume, plus a custom claim of the same lineage at version 2, through `install_pack_file` (the apps' file and folder path).
2. Checks that both article packs are listed, that the official pack has its volume, and that the custom claim reports the official volume as not its own.
3. Checks that the signed catalog still offers the official update.
4. Downloads the update, which retires official v1 only.

## CI

Local, at the tested SHA:
- `cargo fmt --all -- --check`, clippy (`-D warnings`) and `cargo test --workspace --locked --no-fail-fast` (117 test binaries, none failing).
- Desktop: `cargo +1.90.0 test --locked` (68 passed).

One existing FFI integration test asserted the old behaviour, a custom version 2 deleting version 1. It is now `a_custom_rebuild_installs_beside_the_earlier_one_and_its_newer_revision_reads`.

Exact-head CI for `874a65f72aa3ea5790482be21563319e560987be`, all passed. The desktop workflows were not triggered, because no desktop files changed.

| Workflow | Run |
| --- | --- |
| Rust workspace | 49433861081 |
| Platform shells | 49433860912 |
| Android FFI bridge | 49433860996 |
| Android Rust ABI qualification | 49433861024 |
| Android record codec probe | 49433861109 |
| Pack inputs on Windows and macOS | 49433860883 |

REM-004.1–.4 are qualified by this evidence. REM-004.5 stays open for one gap: the folder-import path was exercised only through `install_pack_file` (the same library call the folder import makes per file), not through the Android folder import itself.

## Remaining gaps

- **No UI for a custom replacement yet.** Explicit replacement is a library API with tests, and no app screen offers it. The apps install custom packs side by side, which is never destructive. REM-002 already gives each build its own lineage.
- **Reading precedence.** When an official and a custom pack hold the same article, the copy with the newer revision is read, whatever its authority. Its pack is listed with its own trust label. Authority-aware reading precedence is not part of R-004.
- **Interrupted official update on device.** This was exercised only with library-level crash simulation, not on a device.

## Update (2026-12-20): folder import on a device (REM-004.5)

The gap above was that the folder import was exercised only through `install_pack_file`, never through the Android folder import itself. Commit `27f46162` closes it, with exact-head CI 6/6:
- Rust workspace
- Platform shells
- Android FFI bridge (CI requires exactly `OK (89 tests)`)
- Android Rust ABI qualification
- Android install smoke
- Pack inputs on Windows and macOS

**Fixture.** `fixtures/synthetic/wpack/android-sample-v2.wpack` is version 2 of the custom Android sample: the same lineage `enwiki/android-sample`, with revisions 8001 and 8002. It is pinned by `committed_android_v2_fixture_matches_the_builder` (deterministic, differs from version 1) and has a provenance sidecar.

**Device test.** `PackFolderImportLibraryTest.twoCustomBuildsOfOneLineageInstallSideBySideFromAFolder` runs `importPackFolder`, the code `FolderImportWorker` runs, on a folder of version 1, a damaged copy of version 2, and version 2. It shows:
- Both custom builds install side by side, `CUSTOM_INTEGRITY_VERIFIED`, and the newer revision (8001) is read.
- The damaged copy is refused.
- Running the folder again reports both builds `AlreadyInstalled` and changes nothing.
- After reopening the library, the state is the same. Removing version 2 falls back to version 1 (revision 7001).
- No holding copy remains.

Run on the A54 (`.remtest` build): `PackFolderImportLibraryTest` passed 6 out of 6 tests, 3 runs out of 3.

**Limit.** The official direction is not exercised on the device: the app trusts only the pinned publisher key, and test packs are not signed with it. Official-versus-custom authority is decided in `Library` and is covered by the library and FFI tests above, which go through `install_pack_file`, the same call the folder import makes.

This qualifies REM-004.5.
