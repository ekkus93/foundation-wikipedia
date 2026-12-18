# REM-013.3 — Completed-job image-cache cleanup (2026-12-18)

Implements owner decision 12 (`OWNER_DECISIONS_2026-12-18.md`): remove a
job's image cache automatically once its packs are installed and verified,
keep bytes shared with other jobs and anything a retry/resume needs, offer a
manual keep, and measure the space reclaimed. Requirement: R-013.

## What the cache is

`<job>/images/` is the per-job download cache of `DumpMediaStore` (verified
originals plus a `downloads.json` index). It is read only while building
`pack.wpack`, and only by that job. The finished packs (`output/*.wpack`)
contain every image they need; `convert-v2` and its registry
(`registry.json`, in `--registry-dir`) read the built/converted packs, never a
job's `images/`. So there is no cross-job reuse of cache bytes today; the
"shared bytes" rule is enforced defensively (below).

## Policy

* "Installed and verified" is interpreted as what the builder can check
  itself: the job is `Succeeded` **and** its packs verify in full
  (`artifacts()` for a normal job; `series_input_pack()` for a series-input
  job, whose built `pack.wpack` is kept for `convert-v2`), **and** the
  operator has signalled the packs are taken: either the explicit
  `job clean`, or a successful `workspace export` (the copies were
  re-verified). The CLI cannot see an app library on another device, so it
  does not claim installation; `export`/`clean` is the proxy.
* Never cleaned: queued/running/failed/cancelled jobs (retry/resume reuse
  the cache), a legacy succeeded job with no outputs (re-run converts or
  rebuilds), a job whose packs do not verify, a job marked keep.
* Shared bytes: only regular files with a link count of 1 count as
  reclaimed. A hard-linked file loses this cache's name only; its bytes stay
  and are counted as `shared_entries_kept`. A symlink inside is unlinked, not
  followed. A symlinked `images/` is left untouched entirely.
* Manual keep: `job keep` marks the job (`keep_images` in `job.json`);
  neither `job clean` nor the export hook removes anything until
  `job keep --undo`.

## Design

`BuildJob` (`crates/wiki-pack-builder/src/build_job.rs`):
`keep_images(bool)`, `clean_images() -> ImageCleanupResult
{Cleaned|AlreadyClean|Kept}`, `clean_images_after_export()` (best effort,
logs why it skipped). `JobRecord` gains `keep_images` and `image_cleanup`
(`reclaimed_bytes`, `files_removed`, `shared_entries_kept`, `at`), both
optional/default so existing `job.json` files load unchanged. The receipt
shows in `job status` (text and `--json`) and in the `job clean` /
`workspace export` output. `Workspace::export_job` calls the hook after the
verified export is renamed into place; its signature is unchanged.

Crash safety: (1) verify, (2) measure and save the receipt in `job.json`
(atomic replace), (3) rename `images/` to `.images.removing/` (one atomic
step), (4) delete it. The packs never depend on the cache, so the job is
valid at every point. A repeat call finishes a leftover `.images.removing/`
and returns the saved receipt, so the measurement survives an interruption.
A cleaned job cannot be resumed to rebuild; to rebuild, create a new job
(or use `job keep` beforehand).

## Commands

    wiki-pack job clean <job-dir>
    wiki-pack job keep [--undo] <job-dir>
    wiki-pack job status [--json] <job-dir>        # shows keep + receipt
    wiki-pack workspace <root> export <job-id> <folder>   # auto-cleans

## Tests (all in `public_dump_pack.rs` tests, using the replay transport)

Written before the implementation. Baseline (tests + original sources):
`cargo test -p wiki-pack-builder --lib --no-run` failed to compile with 29
errors (`ImageCleanupResult` unresolved, no `clean_images`,
`clean_images_after_export`, `keep_images`, no `JobRecord` fields
`image_cleanup`/`keep_images`). With the implementation: 197 passed, 0
failed (1 ignored, pre-existing).

* `cleaning_a_finished_job_frees_its_image_cache_and_keeps_its_packs`
* `a_job_marked_to_keep_images_is_never_cleaned`
* `cleaning_never_frees_bytes_something_else_still_links` (hard link + symlink)
* `a_symlinked_image_cache_is_left_alone`
* `an_interrupted_cleanup_leaves_a_valid_job_and_finishes_when_repeated`
  (simulated by planting the post-rename leftover; no fault injection)
* `cleaning_a_series_input_job_keeps_the_built_pack_for_conversion`
* `a_job_whose_packs_no_longer_verify_keeps_its_cache`
* `an_unfinished_job_keeps_the_cache_a_retry_or_resume_needs`
* the existing workspace export test now asserts the export released the cache.

Checks: `cargo fmt --all -- --check`, `cargo clippy -p wiki-pack-builder -p
wiki-pack --all-targets --locked -- -D warnings`, and `cargo test -p
wiki-pack-builder -p wiki-pack --locked` all pass.

## Measurement

* Replayed synthetic build (the cleanup test): cache 17,062 bytes in 4 files
  before, 0 after; receipt `reclaimed_bytes: 17062`. Small because the replay
  images are tiny blobs; it validates the accounting, not real-world savings.
* Copy of the real finished job `tmp/a54-test/job` (enwiki-earthspace-050,
  2 verified packs, 9,764,225 bytes): its `images/` was **already empty**
  (cleaned earlier by hand), so `job clean` reclaimed 0 bytes and the packs
  still verified; a second `job clean` returned the saved receipt. No real
  non-trivial image cache was available locally, so the real-world reclaimed
  space is **not yet measured**; REM-013.4's rebuild of a representative
  series job should run `job clean` and record bytes before/after.

## Open questions for the owner

1. Automatic trigger: export (or explicit `job clean`) is used as the proxy
   for "installed and verified". Is that acceptable, or should the automatic
   trigger also fire at job success for non-series jobs (higher risk: nothing
   has been taken from the job yet)? Series-input jobs have no export step, so
   they are cleaned only by `job clean`; should `convert-v2` clean the jobs it
   consumed (it does not currently know their directories)?
2. Should a cleaned job's later rebuild reuse downloads from a shared
   cross-job cache instead? None exists; building one is a larger design.

## CI (exact head `c3654b47`)

All six workflows passed on `c3654b47`, which contains this work:
- Rust workspace `50288582772`;
- Pack inputs on Windows and macOS `50288582830`;
- Platform shells `50288582690`;
- Android Rust ABI qualification `50288582750`;
- Android record codec probe `50288582876`;
- Android FFI bridge `50288582793`, attempt 2.

The bridge's first attempt failed two `PackImagesUiTest` cases ("the red PNG figure not drawn", 30 s timeout, with the screen mostly flat `#606060`). Since the previous green head, nothing on the Android side changed apart from seven search lines in `android.rs`. The re-run of the same commit passed all 84 tests.
