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

A series-input job has no export step, so it is cleaned only by
`wiki-pack job clean`; having `convert-v2` clean the jobs it consumed needs
those job directories to be known to it and is left for REM-013.4.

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

## CI

Recorded after the push.
