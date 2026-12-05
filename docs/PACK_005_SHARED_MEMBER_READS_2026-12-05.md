# PACK-005: one read of a dump member for all its packs (2026-12-05)

The [maths series](PACK_005_SERIES_SPLIT_2026-12-05.md) splits each of enwiki's 19 content-dump members across several packs: 69 packs in all, about 3.6 a member. Until now each pack's build decoded its whole member, about 2.7 GB of bzip2 and 13 minutes on the build card, to find its articles' revisions. The [trial pack](PACK_005_MATHS_TRIAL_PACK_2026-12-05.md) projected about 15 of the series' 45 build hours for that repeated decoding. The owner asked for this first, before building the rest (2026-12-05).

## The change

**`public_dump_pack`:**
- **`select_dump_pages`** is now two steps:
  - `index_dump_pages` reads the member into a `DumpPageIndex` (articles and redirects by title). It returns the index only after the member matched its pinned SHA-256.
  - `DumpPageIndex::select` matches a pack's titles, resolves redirects and records aliases, exactly as before.
- Selecting from one index is therefore the same as selecting from a fresh read.

**`pack_build::preselect_member(definitions, member, progress)`:**
- It decodes the member once for definitions that share it. They must have the same project and source pin and no category topic (a topic resolves its own titles).
- It writes each definition's selection into its resume directory, keyed exactly as the definition's own first attempt would have keyed it ([resumable builds](PACK_005_RESUMABLE_BUILDS_2026-12-05.md)).
- Every selection is made before any is kept, so a title missing from the dump leaves nothing half-prepared.

**`BuildJob::prepare(jobs)` and `wiki-pack job prepare <job-dir>...`:**
- They do this for jobs. Jobs that already succeeded are skipped. A running job, or jobs on different members, are refused.
- Each prepared job's log records `prepared`.
- Each job's run then takes the resume path: it hashes the member again (about a minute), checks the saved selection's keys, and builds.

So a member with four packs costs one 13-minute decode and four one-minute hashes, instead of four decodes.

## Tests

- **`one_read_of_a_member_selects_for_each_pack_as_its_own_read_would`:** on a five-page dump with two redirects, the index's selection equals a fresh `select_dump_pages` for each of five title sets. Those include aliases, a case-folded title, a missing title and no titles. No index is made for a member whose SHA-256 is wrong.
- **`prepared_jobs_share_one_read_of_their_member`:**
  - two jobs on one member are prepared with a single read;
  - each keeps its own selection, with the redirect alias only in the job that asked for it;
  - a prepared job builds a pack that installs;
  - a finished job is skipped;
  - jobs on different members, and a category definition, are refused.
- **`job_status_tells_an_interrupted_job_from_a_finished_one` (CLI):** `job prepare` on a member that is not a real dump fails and keeps nothing, and `job prepare` with no job is an error.

## CI

**`bcf6bce2`** (exact head):
- [Rust workspace 47557816194](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47557816194) passed. It ran `one_read_of_a_member_selects_for_each_pack_as_its_own_read_would`, `prepared_jobs_share_one_read_of_their_member` and the CLI test.
- [Platform shells 47557816196](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47557816196) passed.
- [Android FFI bridge 47557816218](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47557816218) **failed on its first attempt**, then passed all 72 instrumented tests on a re-run of the same commit.
  - **The first attempt:** two figure tests in `PackImagesUiTest` failed (`anArticleFigureIsDrawnFromThePack` and `aTappedFigureOpensFullScreenSurvivesRotationAndCloses`).
  - **The evidence of an emulator fault:** the emulator had logged `Unable to connect to adb daemon on port: 5037` at start-up. The failing screenshots' colours were the test figure's red and blue dimmed under a dark overlay (`#500000`, `#000050`, background `#606060`), as a system dialog over the app shows. So the figure was drawn but covered.
  - **The re-run passed,** with no change.
