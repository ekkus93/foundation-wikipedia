# REM-013.4: rebuilding, cancelling and resuming a real series job (2026-12-20)

**Goal (REM-013.4):** rebuild and restart representative series jobs, compare their selection, output and notices, and check cancel/resume and the v2 size reports.

**Job:** `enwiki-chemistry-71`, from the committed definition `data/science-series/enwiki-20261101/chemistry/definitions/enwiki-chemistry-71.json`.
- **Source:** the pinned enwiki 2026-11-01 dump member `enwiki-2026-11-01-p80168734p84667105.xml.bz2` (2,350,118,017 bytes, SHA-256 checked by `job prepare`).
- **Disk:** the 64 GB ext4 build card.
- **Builds:** the `wiki-pack` CLI built in release mode from `e2b48163`, which contains both real-dump fixes (owner decisions 9a and 7a).

## Why this job

This member could not be built after 2026-12-18. The stricter dump checks rejected the whole 2.35 GB file over two real pages:
- **"Dirk Schouten (racing driver)"** redirects to itself. Decision 9a, `3f028182`: that one page is passed over.
- **"Trial by Treatment"** is held by two pages, because the title was moved while the dump was being written. Decision 7a, `e2b48163`: the newer page is kept, and the other is named if a pack selected it.

## Rebuild against the original

| | Original build (2026-12-12) | Rebuild (2026-12-20) |
| --- | --- | --- |
| Articles | 436 | 436 |
| Images | 521 | 521 (680 shown in all) |
| Bytes | 18,171,626 | 18,111,290 in 2 files: `-01` articles 6,260,042 and `-images-01` 11,851,248 |
| Time | 867 s | `job prepare` 23 min (one read of the member), then `job run` 11 min |

- Selection and counts are unchanged.
- **Notices:** neither problem page is in the chemistry selection, so neither build names one. The only build notices are two SVGs kept as 500 px renderings because they use `foreignObject`.
- **Size:** the small difference comes from today's v2 format against the original build's output.

## Cancel and resume

A second job (`enwiki-chemistry-71-resume`) was made from the same definition and prepared.
1. **Cancel:** `job run`, then `job cancel` from another shell at article 150. The build stopped at its next step ("the build was cancelled", exit 1). Status read "cancelled (run it again to resume) · articles 151/436 · attempts 1" and "No packs yet: nothing here is installable." No output folder was written.
2. **Resume:** the same `job run` again. Attempt 2 reused 182 cached downloads, downloaded 34.3 MB instead of 55.6 MB, and finished in 4 min 17 s with the same report: 436 articles, 521 images.
3. **Comparison with the uninterrupted rebuild:**
   - **Image volume:** byte-identical (SHA-256 `608ed50b…4fe4`, digest `4093476c…44ce`).
   - **Article pack:** 3 bytes longer. Both packs were decoded into scratch libraries and compared article by article. 435 of 436 are identical.
     - The one difference is OxyChem (revision 1359638815, the same in both). Its "Expand Swedish" maintenance template counts its category's members when Wikipedia renders the page: "there are already **247** articles" in the first build and **251** in the resumed one, built about an hour later.
     - The article's `content_sha256` differs only because it hashes that rendered HTML.

**Reading:**
- Cancel and resume lose nothing and change nothing that the build controls.
- Builds of the same definition are not byte-identical over time, because the exact revision is rendered live by Wikipedia, and templates that count or date things change between renders. Byte-identical output holds for builds done at the same moment (REM-002.5); comparisons over time must be article by article.

## v2 size reports

- **Reported:** "Packs 18.1 MB · installed 18.1 MB (articles 6.2 MB, images 11.7 MB, indexes 0.2 MB)".
  - The files total 18,111,290 bytes.
  - `inspect` lists the article pack's payload as `articles.shard` 6,188,312, `records.bin` 53,210 and `image-volumes.bin` 17,714 bytes.
- **Free space:** the build reported "4219.3 MB free on that disk", and `df` gave 4,219.3 MB at the same moment.
- **Image cache:** each job's cache holds 11.8 MB (`<job>/images/`).
- **Installed size checked against a real install (2026-12-22): the report under-counts.** The two output files of `enwiki-chemistry-71` were installed with `wiki-pack library-install` into an empty scratch library. The library then held 19,999,546 bytes: `packs/` 6,260,042, `images/` 11,851,248 and `library.sqlite` 1,888,256 (titles, search index, records). The build reported "installed 18.1 MB". `installed_bytes` is still measured as the size of the build's own work tree (`tree_bytes(work_dir)` in `pack_build.rs`), the old-format staging layout, so it leaves out the library database rows that a v2 install adds: about 1.9 MB, or 10 %, here. **Fixed (2026-12-22).** A build job and `wiki-pack build` now measure the figure by installing the finished set, in its order, into an empty scratch library beside the output folder (`build_output::installed_bytes`), taking what the library grew by, and removing the scratch library. A set that does not install now stops the job, instead of being offered. The measurement needs room for one more copy of the set while it runs; images that a pack shares with packs already installed elsewhere are counted in full, so on a library that already holds them the real growth can be smaller.
- Test (committed first, failed): `an_interrupted_build_job_resumes_and_never_offers_a_partial_pack` now installs the job's set into an empty library and requires the reported figure to equal that library's growth. Before the fix the small test build reported 55,575 bytes against 41,264 really added (here the old figure over-counted; on the real chemistry build it under-counted). `ae8ae0d3`.
- `the_cli_and_the_app_build_the_same_verified_pack` follows the CLI's new step, so both paths still give the same report.
- On the real chemistry outputs the same measurement by hand gave 19,999,546 bytes (above), which is what a job now reports for them.
**CI (2026-12-22):** exact head `232723a25947275359d08c74d757cf785876a87a` (test `c8ef3d13`, fix `a574a078`), all passed: Rust workspace 51034742674, Android FFI bridge 51034742705, Pack inputs on Windows and macOS 51034742689, Platform shells 51034742779.

## Killed builds, two more series (2026-12-21)

**Setup:**
- **Jobs:** `enwiki-cs-24` (128 articles) and `enwiki-earthspace-159` (454 selected), from their committed definitions. Each has a twin job (`…-kill`).
- **Prepare:** the same pinned member as above, read once for all four jobs (`job prepare`, 16 min 38 s).
- **CLI:** `wiki-pack` built in release mode from `9c16eacf`.
- **Disk:** work folders on the host's main disk. The member was read from the build card.
- **Kill:** each twin was killed with SIGKILL (`kill -9`, not `job cancel`) once its status reached a set article.

| | cs-24 | earthspace-159 |
| --- | --- | --- |
| Clean build | 144 s | 986 s |
| Killed at | article 53 of 128 | article 200 of 454 |
| Status after the kill | "running", "No packs yet: nothing here is installable." | the same |
| Immediate `job run` | refused: "the job is running (last progress 0 s ago); use --takeover if its process is gone" | the same |
| Resumed with | `job run --takeover` straight away | plain `job run` after the 15-minute heartbeat window (`STALE_AFTER`). Status then read "interrupted (run it again to resume)" |
| Resume time | 39 s (downloaded 9.0 MB, against 18.9 MB clean) | 255 s (165.2 MB, against 329.3 MB clean) |
| Output against the clean build | both files byte-identical | same counts (453 articles, 1,494 images), 1 article and 1 image differ |

**earthspace-159 difference:**
- Both packs were installed into scratch libraries with `wiki-pack library-install` and compared row by row.
- 452 of 453 articles have identical frames. 1,493 of 1,494 images are identical.
- The exception is "2026 Tibet earthquake" (revision 1382607059 in both). Its record differs only in the SHA-256 of one image, `China edcp relief location map.jpg`, and so in the article's `content_sha256`.
- Wikimedia's thumbnail server returned 75,640 bytes for that image in the clean build and 65,950 bytes in the resumed one, 25 minutes later.
- As with OxyChem above, this is outside variation, not something the build controls.

**Defect found: notices from before the interruption are lost.**
- The resumed earthspace report lists 19 notices. The clean build lists 31.
- The 12 missing are all about articles finished before the kill: two "renamed since the dump" notices and ten "kept as its 500 px rendering, not as a vector".
- The packs are complete. Only the report that the owner reads is short.
- The selection notices ("article left out: …") survive, because `resume/selection.json` keeps them. The per-article media notices are not saved with each finished article under `resume/articles/`.
- cs-24 did not show it: both its notices are about articles after the kill.
- **Next:** a failing test, then the fix.

## Still open for REM-013.4

- Kill and resume on the real dump: done for cs-24 and earthspace-159, and the lost-notices defect is fixed and checked on the real dump (below).
- Recording a notice receipt for every series member is still REM-013.1's work.

### Fix (2026-12-21)

Root cause: the media notices (rename since the dump, SVG kept as its
rendering, original fallbacks, images left out for licence, size, hash or
rendering) are collected in the in-memory media state while an article is
rendered. A resume record held only the finished `Article`, so a resumed
build reused those articles without rendering them and never re-collected
their notices; the selection notices survived only because
`selection.json` keeps them.

Fix: each resume record now has a sidecar
`resume/articles/<page>-<rev>.notices.json` holding the notices that
article's rendering added (`ArticleNotices`, every field `#[serde(default)]`).
It is written atomically before the article file, which is what makes the
record count, so a stop between the two leaves no record. On resume the
sidecar is restored into the media state in article order, skipping any
entry already listed. Records from older builds have no sidecar and read
as no notices (those builds' lost notices cannot be recovered; rebuild to
get them). Articles rendered again write a fresh sidecar, so nothing is
listed twice. Map notices are not saved: builds with maps never reuse
finished articles.

Commits: b7a50332 (failing test
`a_resumed_build_keeps_the_notices_of_articles_finished_before_the_stop`),
and ea4dee68 (the fix).

CI on `52d3277b` (which contains both): Rust workspace 50864647737, Android FFI bridge 50864647670, Platform shells 50864647593, Pack inputs on Windows and macOS 50864647563, all success.

### The fix on the real dump (2026-12-21)

**Run:** a new job, `enwiki-earthspace-159-kill2`, from the same definition and member, with `wiki-pack` built from `52d3277b`.
1. Prepared.
2. Killed with SIGKILL at article 201 of 454.
3. Resumed at once with `job run --takeover`.

**Result:** the resumed report lists 32 notices. They are the clean build's 31 in the same order (`diff` shows nothing removed or moved), plus one line that only this run produced:

> File:Flag of Spain.svg: kept as its 500 px rendering, not as a vector (its original did not match the size and SHA-1 the wiki states)

That notice comes from the build's own check of a live download. It appears in the resumed run's log (`run2`), not in the clean build's. It is outside variation, like the thumbnail difference above, not something the resume caused.

### A record with no notices file is rendered again (2026-12-21)

**What:** a resume record `<page>-<rev>.json` whose `<page>-<rev>.notices.json` is missing or unreadable is no longer reused. That article is rendered again, and its record and notices are written afresh.

**Why:** the old code read a missing sidecar as "no notices". A sidecar lost, or a record written before sidecars existed, then made the resumed build reuse the article and list nothing for it, so the final report could under-report. A sidecar that exists and says none is still trusted, so the normal case stays cheap. Images are already in the image cache, so re-rendering costs little. Older resume directories keep working: their articles are rendered once more and gain a sidecar.

**Tests:** `a_resumed_build_renders_again_an_article_whose_notices_file_is_missing` stops a build, deletes the sidecars of two finished articles and checks that the resumed report equals the uninterrupted build's. It failed before the fix (the two articles' notices were missing). `a_resumed_build_keeps_the_notices_of_articles_finished_before_the_stop` shares its body and still passes.

**CI:** exact head `1376d638785a5f3adf7648cd55f56917ec8369d3` (test `d59436ee`, fix and this section), all succeeded: Rust workspace 50901898516, Android FFI bridge 50901898353, Pack inputs on Windows and macOS 50901898357, Platform shells 50901898439.
