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
(desktop, `export_message_*`) were committed first and failed to compile.

## Not done (still open)

A series-input job has no export step, so it is cleaned only by
`wiki-pack job clean`; having `convert-v2` clean the jobs it consumed needs
those job directories to be known to it and is left for REM-013.4.

## Measurement

See below; filled in after the change.

## CI

Recorded after the push.
