# PUI-004 — estimate, build, follow and finish a pack in the desktop app (2026-12-02)

A saved definition can now be estimated and built from the desktop Pack Builder. The build runs on its own thread, so it carries on while the user is elsewhere in the app. It can be followed, cancelled, resumed and diagnosed, and its result inspected, installed and exported. Everything a build reports is also in its durable job files (PACK-006), so `wiki-pack job status` and the app read the same state. Code: `c6fdffc7`.

## What was built

- **Estimate** (Create Pack › Estimate and build…, `Workspace::estimate`): only counted and measured numbers, as spec §17 requires.
  - **Articles:** counted from the definition: named titles, or a category definition's preview against its tables.
  - **Source:** the imported dump file's size on disk.
  - **Sizes:** images, download, pack, installed size and the savings from storing shared images once are scaled per article from earlier finished builds of the same wiki in the workspace, and the estimate says so ("scaled from 1 earlier build of 9 articles from this wiki").
  - **With no earlier build**, sizes are stated as not known yet and are measured during the build; nothing is guessed.
  - **Free disk:** the space a run uses (its image downloads, pack tree and pack file) is compared with free disk space.
  - **Guards:** Build this pack is disabled when it does not fit, and the native side refuses a build whose definition has no estimate shown.
- **Starting:** `Workspace::create_job` makes `<definition-id>-<n>` once the dump member (and category tables) are imported; the desktop runs it with the curl transport on a background thread.
- **Progress** (My Packs):
  - A labelled `<progress>` bar with percent and articles in `aria-valuetext`, and the stage and bytes downloaded so far in a polite live region.
  - It is indeterminate while categories and the dump are read.
  - Events come from the app's own builds. A build run by another process (the CLI) is followed by re-reading its job file every 5 s.
- **Heartbeat while the dump is read:** `BuildProgress::ReadingSource` now also reports every 16 MiB read, and each report refreshes the job's `updated_at`.
  - Before this, a debug-build read of the 488 MB simplewiki dump went 19 minutes without progress. That passed the 15-minute stale limit, so a live job was shown as "Interrupted" with Resume.
  - Article progress also carries the bytes downloaded so far, which the job records (`downloaded_bytes`).
- **Cancel, run again, resume:**
  - Cancel asks the build to stop at its next step.
  - A cancelled or failed build offers Run again.
  - An interrupted one (its process gone) offers Resume, which takes the job over.
  - The app refuses to run the same job twice at once.
  - Downloads verified by an earlier run are reused.
- **Diagnostics:** the job's durable `log.jsonl`, newest 200 lines.
- **Finished:**
  - The measured report: articles, images and how often they are shown, download, article/image/search-index bytes, pack and installed size, and shared-image savings. Build notes go in a collapsible list.
  - Inspect and install… opens the existing install review: Custom — integrity verified.
  - Export .wpack… writes a copy beside the chosen name, verifies it as an installer would, and only then renames it into place (`Workspace::export_job`).
  - Edit definition opens the wizard.
  - Build again… opens the definition's estimate.

## Seen in the running app

Desktop dev build on a virtual display, with a separate data folder (the real app data was not touched), the real simplewiki 2026-11-01 dump member (imported with `wiki-pack workspace import`, the same library call) and its category tables. The definition was Noble gases, depth 0.

1. **First estimate:** "9 articles counted; the dump file (488 MB) is already on this computer", "Sizes are not known yet…", "44 GB free on this disk". Build this pack started `simplewiki-noble-gases-1` and switched to My Packs.
2. **Navigated away:** while it was choosing articles, I went back to the Reader (which unmounts the Pack Builder), and the job file kept advancing.
3. **Interrupted and resumed:** editing the desktop source made `tauri dev` restart the app during the dump read, which killed run 1.
   - My Packs then showed "Interrupted (its process stopped). It can be resumed."
   - Resume started attempt 2.
   - This run uses the heartbeat code: "Reading the dump: 16.8 MB of 487.6 MB" and onwards. I returned to the Reader again while it ran.
4. **Article progress:** "88% · Article 9 of 9: Xenon · 2.5 MB downloaded".
5. **Finished:**
   - "Built: 9 articles, 19 images, 2.1 MB pack" with "9 articles; 19 images (25 shown in all)", "Downloaded 2.8 MB besides the 488 MB dump file", "Articles 113 KB · images 2.0 MB · search index 31 KB" and "Pack 2.1 MB; installs as 2.1 MB. Storing shared images once saved 260 KB".
   - These match the earlier CLI build of the same definition (PACK-002).
   - `wiki-pack job status` on the same folder: "succeeded … Pack: …/pack.wpack (verified)", attempts 2.
   - Diagnostics listed created, run started, "resuming an interrupted run", run started.
6. **Installed:** Inspect and install… showed the review (Custom — integrity verified, 9 articles, licence); Install listed it as installed.
7. **Second estimate:** Build again… re-estimated from the measured build: "About 19 images and 2.8 MB to download (scaled from 1 earlier build of 9 articles from this wiki)", "Pack about 2.1 MB; installed about 2.1 MB, after about 260 KB saved…" and "Needs about 7.0 MB free while it builds; 41 GB available".
8. **Cancelled:** Build this pack started `simplewiki-noble-gases-2`. Cancel build stopped it after the category step.
   - The job was cancelled with no pack and kept its image folder.
   - The log recorded "cancel requested" and "cancelled", and the card offered Run again.

## Tests

- `a_build_started_from_the_workspace_is_followed_and_its_pack_kept` (PUI-004 accept):
  - Nothing starts before the source is imported, and the first estimate has no sizes.
  - While the job runs, a fresh `Workspace` sees it running with a stage and no artifact.
  - Afterwards it lists the verified pack, the report and the downloaded bytes.
  - The next estimate scales exactly by measured per-article numbers.
  - The export is byte-identical and verified; a non-`.wpack` name and an unknown job are refused, and no temporary file is left.
  - A second build is `-2`.
- `reading_the_dump_reports_progress_as_it_goes`: a 40 MiB read reports at 16 and 32 MiB.
- Desktop: `a_build_without_room_says_how_much_it_needs`.
- Frontend: the estimate wording with and without measured builds, and not fitting; the measured report; which actions each state offers (a pack that no longer verifies is not offered); strict progress events and log lines.
- **Totals:** 1,574 Rust workspace tests, 68 desktop, 153 frontend.

## CI

`c6fdffc7`: [Rust workspace 47057324729](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47057324729), [Platform shells 47057324733](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47057324733), [Desktop Windows and macOS 47057324962](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47057324962), [Desktop launch smoke 47057324706](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47057324706) and [Android FFI bridge 47057324647](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47057324647) (`OK (64 tests)`) passed.

## Not yet

- **Export dialog:** the save dialog was not driven on the virtual display (GTK dialogs do not take synthetic input there). The export path is covered by the library test above.
- **Maps:** builds from the app use no offline map sources, so maps stay online-only notes. The CLI's `--base-map` and extract options have no GUI yet.
- **Estimates before any build:** with no earlier build of a wiki, sizes are unknown until measured. Nothing is guessed.
- **Dependency:** PACK-006 is still unchecked because PACK-004 is.
