# REM-013.3 — Image-cache cleanup: review, gap and reporting (2026-12-21)

Follows `REM_013_3_JOB_IMAGE_CACHE_CLEANUP_2026-12-18.md`, which implemented
owner decision 12 in the shared builder (`BuildJob::clean_images`, called by
`Workspace::export_job`, `wiki-pack job clean` and the desktop Pack Builder's
export). This note re-checks that policy against the job layout, records the
one remaining gap and measures the space reclaimed.

## What lives where (re-checked)

| Bytes | Owner | Needed by | Cleanup |
| --- | --- | --- | --- |
| `<job>/images/` (verified originals, `downloads.json`) | this job only | retry/resume of this job's build | removed once the job succeeded, its packs verify and were exported or `job clean` was run |
| `<job>/resume/` (`selection.json`, `articles/*.json`, `.notices.json`) | this job | resume | already removed when the pack is built and verified (not part of this task) |
| `<job>/output/*.wpack`, `pack.wpack` of a series-input job | the artifact | install, export, `convert-v2` | never touched |
| `registry.json` and `--registry-dir` | all jobs of a series | dedup of later conversions | never touched; it never points into `images/` |
| hard-linked or symlinked entries inside `images/` | someone else | — | unlinked here, bytes kept, counted as `shared_entries_kept`, not as reclaimed |

## Policy (unchanged)

Only a `Succeeded` job whose packs verify is cleaned, only on an explicit
`job clean` or after a verified export, never when marked keep. Failed,
cancelled, queued and running jobs keep everything. The cleanup is
crash-safe: measure and save the receipt, rename `images/` to
`.images.removing/`, delete; a repeat call finishes it.

## Gap found

The shared code saved the receipt (`ImageCleanup.reclaimed_bytes`) in
`job.json`, and the CLI printed it, but the desktop Pack Builder's export
message did not say that the job's image cache had been freed, so the
reclaimed space was invisible in the desktop app.

## Change

The desktop export result names the freed space ("Freed 12.3 MB of downloaded
images"), or says the cache was kept, from the job's saved receipt. Tests
(desktop, `export_message_reports_the_freed_image_cache`) were committed first and failed to compile (`export_message` unresolved); with the change `cargo +1.90.0 test --locked pack_builder` passes (4 tests). The shared builder code is unchanged; its tests are listed in the 2026-12-18 note.

## Not done (still open)

A series-input job has no export step, so it was cleaned only by
`wiki-pack job clean`. See the design below: `convert-v2` now cleans the jobs
it consumed.

## Design: convert-v2 cleans the jobs it consumed

`convert_v2::convert` (shared by `wiki-pack convert-v2` and any desktop
caller) cleans the image cache of the series-input jobs whose built packs it
just converted. Rules:

* **Identification.** An input counts as a job's pack only when it is named
  `pack.wpack`, its directory holds a readable `job.json`
  (`BuildJob::open`), and that record says `series_input`. A bare `.wpack`
  anywhere else, a job's `output/*.wpack`, or a non-series job's `pack.wpack`
  (the build-output path converts that one mid-job) is not attributed and is
  never touched. Jobs are de-duplicated by directory.
* **When.** Only after every subject converted, the registry was saved and
  every v2 pack in the report re-verifies in full (`verify_container`). Any
  error returns before this step, so a failed or cancelled convert cleans
  nothing.
* **How.** Each attributed job goes through the existing
  `BuildJob::clean_images`: it skips a job marked keep, a job that is not
  `Succeeded`, and one whose `pack.wpack` no longer verifies, and removes
  only `images/` (crash-safe, link-count-1 bytes only). `pack.wpack`,
  `registry.json` and `--registry-dir` are never opened for writing. A
  cleanup that errors does not fail the convert: it is reported as skipped
  with the reason.
* **Report.** `ConvertReport.job_image_cleanups` lists the job directory and
  what happened; `reclaimed_bytes()` totals it. The CLI prints
  "image caches of N jobs cleaned: B bytes reclaimed (K kept, S skipped)".
* `ConvertOptions.clean_job_images` (default on) turns it off.

## Measurement

No real non-empty image cache exists locally (the only real finished job's
`images/` was emptied by hand earlier), so this is a synthetic cache, not a
real-world saving. A copy of that real finished job (2 verified packs) was
given an `images/sub/` of 40 random files of 250,000 bytes (10,000,000 bytes
by `du -sb`), one of them hard-linked to a file outside the job, and
`wiki-pack job clean` was run:

* first run: "9750000 bytes reclaimed from 39 files (1 shared entries left in
  place)": the 39 private files were freed, the hard-linked file's bytes stay
  with its other name;
* second run: "already cleaned", same receipt; the job's packs were
  untouched and `images/` is gone.

The real-world figure for a representative series job is still for
REM-013.4 to record.

## Result (convert-v2)

Tests committed first (`public_dump_pack` tests: a converted series job's
cache is freed to the byte and its `pack.wpack` stays; a repeat reports the
receipt; bare/renamed packs, keep-marked jobs and `clean_job_images: false`
free nothing; a failed convert or damaged input frees nothing) failed to
compile (`job_image_cleanups`, `clean_job_images` missing). With the change:
`cargo fmt --check`, `cargo clippy --workspace --all-targets --locked -D
warnings`, `cargo test -p wiki-pack-builder -p wiki-pack --locked` all pass.
Desktop code is unchanged.

## CI

Recorded after the push.
