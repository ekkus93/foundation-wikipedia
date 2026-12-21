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

## Still open for REM-013.4

- One representative job was rebuilt and restarted. The other series, and a kill (rather than `job cancel`) during a run, have not been repeated on the real dump. The kill path is covered by the REM-009 harness tests, not by this run.
- Recording a notice receipt for every series member is still REM-013.1's work.
