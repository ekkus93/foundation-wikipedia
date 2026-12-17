# REM-007.1 — The converter-version concern, reproduced across source generations

Tested code: `master` at `7ac518ba` (code head `274d7403`); `wiki-pack` rebuilt from that tree on 2026-12-17. This records [REM-007.1](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md) for [R-007](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-007).

**Outcome: the concern is reproduced, not disproved.** A changed second generation of an official family can never be published: the converter stamps every manifest `version: 1` and derives no family field from the generation, so the installer refuses the update as `Superseded` — the changed snapshot stranded as a different digest at the same conflicting family/version, which R-007 forbids. Unchanged retries remain idempotent, and the installer's version ordering itself works when a version is actually incremented; the gap is solely that the converter never increments.

## What the code does (static)

- `crates/wiki-pack-builder/src/convert_v2.rs`: `base_manifest` hardcodes `version: 1` (line ~610). The conversion registry is itself version 1 and refuses any other (`Registry::load`, lines ~141–153).
- Family identity carries no generation: `pack_id` is `enwiki-<subject>-<nn>`, article `lineage` is `enwiki/<subject>/<nn>`, image-volume lineage `enwiki/images/<subject>/<nn>`. The source generation flows only into the manifest's `snapshot` field (`Identity` is read from the v1 inputs and must agree across them).
- The published CLI exposes no naming or version override: `wiki-pack convert-v2 [--sign <key-file>] [--per-pack <n>] <out-dir> --subject <name> <v1.wpack>...`.
- The installer (`crates/wiki-store/src/library.rs`, the same `Library` the `wiki-pack library-install` CLI and both apps drive): an official family is `(project, kind, authority, lineage)`; the partial unique index `official_versions` excludes custom packs; `install_blocker` refuses an official pack when a `ready` pack of its family has `version >= incoming` (`Superseded`); `replaced_by` retires only strictly older versions.
- `crates/wiki-pack-builder/src/build_output.rs` already documents the gap: builds are "each build's own custom family … at version 1 … Rebuilds as updates wait for authenticated custom family identity (REM-004, REM-007)."

## Reproduction 1 — two real pinned sources (generation 2026-11-01)

Two pinned v1 job packs of the same subject, converted with the published CLI (unsigned, so custom):

| Input (build card) | SHA-256 | Conversion output | Article-pack digest |
| --- | --- | --- | --- |
| `jobs/enwiki-earthspace-050/pack.wpack` (456 articles) | `fd0583b024665608…3912` | `enwiki-earthspace-01`, lineage `enwiki/earthspace/01` | `f09f23c0c31d1554…8ecd` |
| `jobs/enwiki-earthspace-016/pack.wpack` (490 articles) | `29a837dc554cc5c6…3bbd` | `enwiki-earthspace-01`, lineage `enwiki/earthspace/01` | `b61a933fde6c6e16…9330977f26` |

- **Determinism:** re-converting the same input into a fresh output directory is byte-identical (`cmp` clean, same digests). Re-running into a used directory is refused: `already exists; convert into an empty directory`.
- **Install** (`wiki-pack library-install`, fresh empty library): generation A installed (`custom`); the unchanged retry reported `this pack is already installed` for both packs; generation B then **installed beside it** — custom packs are claims and block nothing. The library holds four `ready` packs of one family (two article, two image-volume), 946 articles, 946 FTS rows; these two slices share no titles, so the duplicate-title ambiguity does not surface here.
- **Same-version tie-break is arbitrary:** `lookup_title` orders `p.version DESC, t.pack ASC` — among equal versions the **digest order** decides which copy is served, which could be the older generation.

## Reproduction 2 — representative generations (pinned synthetic bytes)

R-007's acceptance allows "two real or representative pinned source generations" and states no re-download is required solely for format conversion. The representative pair: the same three articles, `Repro topic alpha` changed across generations (text and revision 1001→2001), beta/gamma unchanged, one shared image with identical bytes; snapshots `20261101` and `20261201`. The v1 inputs are pinned at `7553498a13f1567e…e6bf7a` and `959be0627581b9aa…703c1`. Both were converted with the same production entrypoint the CLI calls (`convert`), then installed with the public `Library`.

Custom (unsigned) conversions — same `pack_id`/lineage, both `version 1`:

| Generation | Article digest | Image-volume digest |
| --- | --- | --- |
| 20261101 | `9b317ebee3f15f87…f4` | `4ae1a2615cb8a2ce…19` |
| 20261201 | `92d9c5d3640738a0…6d` | `5058552a48af229c…4f` |

Both installed. The changed title resolved to revision 2001 **only because generation 2's digest sorts first** (`92d9…` < `9b31…`); search returned the single winning copy. The unchanged image stayed resolvable.

Official conversions — signed with the throwaway test key (`[7; 32]`, the same pattern as the builder's `signed_conversions_install_as_official_packs`) and opened with a matching keyring, i.e. the same public `Library` code path the production pinned keyring drives:

```text
== installing generation 20261101 (official):
  INSTALLED enwiki-images-reprosynth-01.wpack: publisher=Some("repro-publisher") snapshot=20261101 lineage=enwiki/images/reprosynth/01 version=1 …
  INSTALLED enwiki-reprosynth-01.wpack: publisher=Some("repro-publisher") snapshot=20261101 lineage=enwiki/reprosynth/01 version=1 …

== unchanged retry of generation 20261101 (official):
  retry of enwiki-images-reprosynth-01.wpack: this pack is already installed
  retry of enwiki-reprosynth-01.wpack: this pack is already installed

== installing generation 20261201 (official, changed content, same family):
  REFUSED enwiki-images-reprosynth-01.wpack: a newer version (1) of this pack is installed
  REFUSED enwiki-reprosynth-01.wpack: a newer version (1) of this pack is installed

== library state after the refused update:   (unchanged, fail-closed)
  74022dd4… snapshot=20261101 version=1 publisher=Some("repro-publisher")
  6b3de7cc… snapshot=20261101 version=1 publisher=Some("repro-publisher")
```

The changed generation is stranded behind a misleading refusal — nothing newer is installed; the update simply cannot be expressed.

## Exact supported workflows recorded

- Convert: `wiki-pack convert-v2 [--sign <publisher-key-file>] <out-dir> --subject <name> <v1.wpack>...` (each conversion into a fresh directory; the publisher key file is passed to `--sign` only, per the handoff rule that packs are signed only through `wiki-pack`).
- Install: `wiki-pack library-install <library-dir> <pack.wpack>...` (the apps drive the same `Library` through FFI; Android folder import uses `Library::install` per file).
- Official-family ordering: an update installs only with a **strictly higher** `version`, after which the publisher's older versions are retired (`replaced_by`); wiki-store tests already cover that ordering (`a_superseded_version_left_by_an_interrupted_install_is_removed_on_open`, the publisher-rotation tests). The converter never produces such a version.

## Limitations

- No second *real* dump generation exists on this machine (only 2026-11-01 is pinned); the representative pair covers the changed-snapshot mechanism, and because no family field (`pack_id`, `lineage`, `version`, the unique index, the `Superseded` query) contains any generation component, the observed behaviour is generation-independent by construction.
- The official variant uses the throwaway key; production signs with the pinned publisher key (the ARCH-001 series and the 75 official packs installed on the A54 run the same code path).
- Interrupted publication, registry-reopen-after-failure and the custom-replacement review are REM-007.3/.4 scope and are not exercised here.

## Evidence

Build card `scratch/rem-007-1/`: input `SHA256SUMS`, per-generation converter reports, `install-sequence.log` (verbatim CLI output), `lib-a` (real-pack library DB: four ready packs of one family), `synth-custom/` and `synth-official/` (pinned v1 inputs, conversions, libraries), `rem-007-1-record.txt` (full test run, both variants) and `rem_007_1_generations_repro.rs` (the complete temporary reproduction test; removed from the tree after recording — a permanent regression test belongs to REM-007.2, where the official variant's assertions invert).

## CI

Docs-only head; the path-unfiltered workflows (Rust workspace, Platform shells) are the ones that run. Run IDs are recorded in the session report; both passed on the recorded head before this box was ticked.
