# REM-007.3 — Recoverable registry/output publication and resolvable reused-volume dependencies

Tested code: `master` at `a72ccaee0346e94215a101590458156810b805f8`; `wiki-pack` rebuilt from that tree on 2026-12-17. This records [REM-007.3](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md) for [R-007](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-007): "Registry state and outputs MUST be consistent after interruption and resumed publication. Reusing an image from an earlier volume MUST retain a resolvable dependency."

**Outcome: implemented and verified.** Conversion publication is now recoverable. Each pack still lands through a partial file and a rename, but the registry is now saved *as each image volume publishes* (previously only after each whole subject), so an interrupted run never leaves the registry naming a volume the output does not hold, nor a published volume the registry does not name. Re-running the same conversion into the same directory now *resumes* it: a pack the earlier run already published is verified byte-for-byte against what this run would publish and kept, while any existing pack that differs is refused rather than overwritten. The resumed run converges to exactly the bytes an uninterrupted run produces. A reused image's dependency stays resolvable, and the conversion preserves the image bytes and each article's attribution (creator/attribution) from the v1 source.

## What changed

All in `crates/wiki-pack-builder/src/convert_v2.rs` and its tests:

- **`publish()` resume.** The pre-flight refusal of an existing `<pack_id>.wpack` ("convert into an empty directory") is replaced. The pack is still written to `<pack_id>.wpack.part` and synced; if the final path already exists the partial file is compared against it in chunks (`same_file_bytes`, so a large pack is never held twice in memory). Identical → the partial file is removed and the existing pack kept (the run resumes past it). Different → the partial file is removed and the run fails closed with "already exists and differs from this conversion; delete it or convert into an empty directory". This is sound because conversion is deterministic: the same inputs and registry produce byte-identical packs, and `write_pack` plus the Ed25519 signature embed no timestamp or nonce.
- **Per-volume registry save.** `convert_subject` now takes the registry directory and calls `registry.save()` immediately after each volume's `sha → lineage` mappings are recorded, before the next volume or any article pack is written. The registry on disk therefore always names exactly the volumes the output directory already holds. The end-of-subject save (which records the subject's version and content hash for the next generation) is unchanged.
- **No format or installer change.** The pack format, registry format, and installer are untouched; this is purely a publication-protocol change inside the converter.

Credits and bytes were already preserved by the existing design and are now pinned by tests rather than changed: article frames are copied unchanged from the v1 input and re-checked against their recorded SHA-256 as they are read, and the media index carries `sha256`/`mime`/`bytes` only, with each article's `MediaAsset` keeping its `creator` and `attribution`.

## Verification

### Permanent regression tests

In `crates/wiki-pack-builder/src/convert_v2/tests.rs`:

- `publication_resumes_after_an_interrupted_run` — builds the post-crash state two ways and shows a resume converges. First: the image volume landed but the registry was never saved and no article pack published; the resume re-plans the volume (finds the file, verifies it byte-for-byte, keeps it), publishes the missing article packs, and the output directory and registry end up byte-identical to an uninterrupted reference run. Second: the registry named the volume and versions but one article pack never landed; the resume ships no volume again (the images are already published) and still converges byte-for-byte.
- `an_existing_pack_that_differs_is_refused` — damages a published pack, re-runs the conversion, and asserts the run fails with a "differs" error, the damaged file is left untouched, and no `.part` file remains.
- `reused_image_dependency_stays_resolvable_and_credits_survive` — converts two generations of one subject through a shared registry so the second reuses the first's image volume, installs the first generation's volume with the second generation's article pack, and asserts: the reused images resolve to their original bytes through the earlier volume; the second-generation article pack names the earlier volume's lineage in `image_volumes`; the served articles are the changed second revision; and each image's `creator`/`attribution` carried through the conversion from the v1 source.
- `a_later_build_reuses_published_images_and_bucket_counts` — updated: its old assertion that re-converting a subject into the same directory is *refused* is inverted to the new contract (the resume keeps the published volume byte-for-byte and ships no image twice). The refusal-on-difference case is covered by `an_existing_pack_that_differs_is_refused`.

`cargo test -p wiki-pack-builder --lib convert_v2` → 9 passed, 0 failed. Full workspace `cargo test --workspace --locked` → 1746 passed, 0 failed. `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` clean.

### End-to-end through the published CLI (real pinned source)

The pinned 2026-11-01 `enwiki-earthspace-050` selection (456 articles, 216 images), converted with the published CLI (unsigned, so custom):

| Demo | What it shows | Result |
| --- | --- | --- |
| A | A retry into a directory that already holds the output | Previously refused ("convert into an empty directory"); now **resumes**, reproducing article digest `f09f23c0c31d1554…8ecd` and reusing the 216 images (no volume republished). |
| B | An interrupted run (volume kept; article pack and registry dropped), then a resume | The resume re-plans the volume, verifies the existing file, publishes the missing article pack, and the output is **byte-identical** to an uninterrupted reference run (`cmp`-equal for both packs). |
| C | A pack that differs (one byte flipped), then a retry | **Refused** with "already exists and differs from this conversion"; the damaged file is unchanged and no partial file is left. |

Verbatim output is preserved on the build card (below), together with the reference and resumed output directories so the byte-identity can be re-checked.

## Exact supported workflows recorded

- Resume an interrupted conversion: re-run the *same* command into the *same* output directory and registry, e.g. `wiki-pack convert-v2 --registry <dir> <out-dir> --subject <name> <v1.wpack>...`. Packs already published are verified and kept; missing ones are published; a pack that differs is refused rather than overwritten, so the operator deletes it (or uses a fresh directory) before retrying.
- The registry stays consistent with the output throughout: it is saved as each volume publishes, so at every instant it names exactly the volumes present and no volume the registry does not name.
- No re-download is required: recovery works from the v1 inputs and the carried registry, exactly as a normal conversion does.

## Limitations

- Recovery is **deterministic resume**, not journaling: it relies on the same inputs and registry reproducing the same bytes, so it resumes an interrupted run only when nothing about the conversion (inputs, registry, options) has changed between attempts. A pack that differs is refused, never merged or overwritten — the operator resolves it by deletion or a fresh directory.
- The resume check re-writes each candidate pack to a partial file before comparing, so a resume of a large directory re-reads the inputs; it is correctness-first, not speed-first. A fully published directory resume still verifies every pack.
- This addresses interruption of *conversion publication*. Export/install of a second-generation official update, key rotation, and the custom-replacement review remain REM-007.4 scope.

## Evidence

Build card `scratch/rem-007-3/`: `demo-a.txt`, `demo-b.txt`, `demo-c.txt` (the verbatim three-demo CLI run above), `reg-ref/registry.json` (the carried-forward registry), `ref/` (the uninterrupted reference output) and `out-b/` (the resumed output, `cmp`-equal to `ref/`), and `input-SHA256SUMS`. The permanent regression tests live in the tree at `crates/wiki-pack-builder/src/convert_v2/tests.rs`.

## CI

Exact-head CI for the pushed head `4ff07867fa0e29814fa87efda98ab151f47c45b4` (code head `a72ccaee0346e94215a101590458156810b805f8` plus this record). The push range included the code head, so all three workflows ran on that head; all passed. The run IDs were read from GitHub after the push and are recorded here so the committed evidence is self-contained:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50196114391 |
| Android FFI bridge | 50196114472 |
| Platform shells | 50196114533 |