# REM-002 — Normal builds finish as installable current-format sets (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-002 / F02 / PACK-004, PACK-006, PUI-004, UPD-003, MOBPACK-002, REL-001/003. Requirement [R-002](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-002).

**Exact tested code SHA:** `325513b0733c6ec394bbe3bc46e77daac52d46de` (one commit). This document changes no code.

## Baseline failure and corrected behavior

Every normal build — a desktop Pack Builder job, `wiki-pack job|workspace build`, and the CLI's direct `wiki-pack build` — finished with one `FWPACK01` file (`BuildJob::artifact`, `build_pack_with`). The current library both apps install through (`wiki_store::library::Library`, wrapped by `wiki_ffi::OfflineLibrary`) reads only `FWPACK02`, so the job said "succeeded" and offered a pack nothing could install.

The new regression `a_finished_build_jobs_output_installs_in_the_current_library` (in `crates/wiki-pack-builder/src/public_dump_pack.rs`) runs a real `BuildJob` on the pinned geometry fixture and installs what the job offers through `Library::install`. Against the baseline (with the job's then single `artifact()` path) it failed at install:

```
the job's output installs: Container(UnsupportedFormat { newer: false })
```

No conversion step was added to the test: it installs exactly what the job offers.

Corrected behavior:

- **One completion step.** New module `wiki_pack_builder::build_output`. `complete(definition, built, destination)` converts the verified built pack into the `FWPACK02` article pack(s) and the image volume(s) they need. It writes them into `.<name>.part`, checks that every file is listed, has its recorded size and digest and verifies in full, syncs, then renames the folder into place. It refuses if any image an article uses is missing. Build jobs and the CLI's direct build both finish through it.
- **Custom identity.** Each build is its own custom family: lineage `<project>/custom/<definition_id>/<YYYYMMDD>/NN` (volumes `…/images/NN`), pack IDs `<pack_id>-NN` / `<pack_id>-images-NN`, origin `Custom { definition_id }`, version 1, unsigned.
  - A build can never share a lineage with an official family (`<project>/<subject>/NN`), so it cannot replace or version-block official content (the F04 hazard).
  - A rebuild installs beside the earlier one, as `FWPACK01` builds did. Rebuild-as-update needs the authenticated custom family identity of REM-004 and REM-007.
- **Jobs.**
  - `job.json` lists the set (`outputs`: file, pack ID, kind, lineage, digest, bytes, counts).
  - `BuildJob::artifacts()` returns the set, image volumes first, only when the job succeeded and every file has its size and digest and verifies.
  - The built pack is kept as `pack.wpack` until the conversion succeeds, with its report in `built`. A run stopped during conversion, or a job an earlier builder finished with only an `FWPACK01` pack, only converts on the next run; nothing is fetched or rendered again.
  - `pack_bytes` and the workspace estimate count the whole set. Working space covers the conversion peak: downloads + set + max(tree, set).
- **Series-input jobs.** The official series runs about 165 ordinary jobs whose `FWPACK01` packs one signed `convert-v2` run merges. `job create --series-input` (`BuildJob::create_series_input`) makes a job that stops at the verified built pack. It succeeds with no artifacts, and `series_input_pack()` names the pack only as conversion input. `job status --json` reports `artifacts` and `series_input_pack`.
- **Export.** `Workspace::export_job(job, new_folder)` copies the whole set into a new folder (staged as `.<name>.part`, each copy verified with the recorded digest, then renamed). It refuses an existing folder.
  - Desktop: "Export packs to a folder…" (a folder named for the pack, inside the folder chosen).
  - CLI: `workspace … export <job-id> <new-folder>`.
- **Desktop install.**
  - The single-pack review and install commands are replaced by set commands: `review_offline_packs`, which reviews headers, puts volumes first and skips installed packs, and `install_offline_packs`, which installs exactly the reviewed digests in order.
  - Pack Builder "Inspect and install…" reviews the job's whole set (`builder_job_packs`).
  - Settings gains "Import a folder of packs", the desktop counterpart of Android's folder import.
- **CLI.**
  - `wiki-pack build` and `build-public-dump-pack` now take an output folder.
  - `verify`/`inspect` check `FWPACK02` packs in full, including embedded signatures against the pinned keys, and print kind, lineage, version, counts and the image volumes needed (JSON too).
  - `sign-pack` and `verify-pack-signature` refuse `FWPACK02` packs, whose signatures are embedded. Official packs are signed by `convert-v2 --sign`; a custom build stays custom.
- **Rebuild comparison** (`compare_jobs`, UPD-003) reads both jobs' v2 sets, verifying every object as it streams; nothing is unpacked.

## Tests and environment

Builder tests (`cargo test -p wiki-pack-builder --lib`, 246 run):

| Test | What it shows |
| --- | --- |
| `a_finished_build_jobs_output_installs_in_the_current_library` | REM-002.1: a job's set installs through `Library::install` with custom trust and stays in the job. Reopened as after a restart: 2 packs, no publisher, lineage names the definition, the article reads with its 3 images, and search finds it |
| `an_interrupted_build_job_resumes_and_never_offers_a_partial_pack` | crash mid-download offers nothing; the resumed run fetches only the missing image. The set is an article pack + volume and installs. A garbage file, one flipped byte in the volume, or a missing volume each withdraw the set; restoring the file restores it |
| `a_built_but_unconverted_job_only_converts_when_run_again` | both a crash during conversion (with a stray half-written `.output.part`) and a legacy succeeded job reconvert with an offline transport and a progress callback that panics if anything is built; the identical set results |
| `a_series_input_job_keeps_its_built_pack_for_conversion_only` | succeeds with no artifacts; its built pack converts with the official naming; it cannot run again; a damaged built pack is not named |
| `a_cancelled_build_job_keeps_nothing_half_written_and_can_run_again` | cancel and failure offer nothing; a re-run reuses downloads and offers a set |
| `a_build_started_from_the_workspace_is_followed_and_its_pack_kept` | listing shows no set while running and the verified set after; `artifact_bytes` = `pack_bytes` = on-disk total; estimates use the new working-space formula; export copies every file byte-identically and refuses an existing folder, hidden name, missing parent, root and unknown job, leaving no `.part` |
| `a_definition_is_rebuilt_from_a_newer_dump_and_compared_with_its_earlier_pack` | v2 set comparison through absolute and relative workspace paths. Both generations export to folders and install side by side as 4 custom packs over snapshots 20261101 and 20261201 |
| `the_cli_and_the_app_build_the_same_verified_pack` | REM-002.5 equivalence: CLI direct build + `complete` and a workspace job produce identical file lists, names, digests and bytes and identical reports; the set installs; a bad member fails both with the same text |

CLI tests (`cargo test -p wiki-pack`):

| Test | What it shows |
| --- | --- |
| `verify_and_inspect_check_a_current_format_pack_and_its_signatures` | custom v2 verifies (text and JSON); a pack signed by an unpinned key is refused; one flipped byte fails integrity; `sign-pack` refuses and writes no `.sig` |
| `pack_build_cli` job-status and workspace tests | `job status --json` names neither `artifacts` nor `series_input_pack` for unfinished work; the export error text matches the library's |

Desktop: `cargo +1.90.0 test --locked` (68 passed); `npm run lint`; `npm test` (168 passed; job parsing and status text updated for sets).

Local, at the tested SHA: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (all passed). Python unit tests: 672 run, at the known baseline of 3 failures and 26 errors. `verify_fixture_provenance.py` passed. Linux, Rust 1.85.1 (desktop 1.90.0).

## CI

Exact-head CI for `325513b0733c6ec394bbe3bc46e77daac52d46de`, all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 49420545854 |
| Platform shells | 49420545742 |
| Android FFI bridge | 49420545787 |
| Android Rust ABI qualification | 49420545713 |
| Desktop Windows and macOS | 49420545786 |
| Desktop launch smoke | 49420545761 |
| Pack inputs on Windows and macOS | 49420545868 |

REM-002.1–.4 are qualified by this evidence. REM-002.5 stays open for the device-level and multi-article-pack gaps below.

## Remaining gaps

- **REM-002.5, device level.** Install, restart and render were exercised through `wiki_store::library::Library`, the library both apps' FFI wraps, not through the desktop Tauri commands or the Android folder import on a device.
- **Multiple article packs.** A set with several article packs comes from the shared converter's bucketing (covered by its own tests) once a build passes 5,000 articles. No build-job test makes one.
- **Rebuild as an update.** It waits for REM-004/REM-007, as noted above.
- **Series scripts.** Series scripts written before this change must use `job create --series-input` and check `series_input_pack`. The card's earth-and-space template was updated.
