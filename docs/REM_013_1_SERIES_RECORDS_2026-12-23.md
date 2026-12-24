# REM-013.1: per-member series records (2026-12-23)

**Goal (REM-013.1):** record source pins, coverage and fan-out, and page-ID manifests for each owner-selected core-science subject. REM-013.4 also left this item the notice receipts for each series member.

This adds records for each series member to the receipts committed on 2026-12-20 (`REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md`, `data/science-series/`). Nothing was rebuilt.

**Result in short:**
- Source pins, selection, coverage, fan-out and page-ID records are committed for all six subjects and all 524 series members.
- For every subject, the counts agree from the selection through to the 49 published version 2 packs.
- **Not done:** the list of notices for each series member. The build card was not mounted on this computer today, so the job records that hold the notices (`jobs/enwiki-<subject>-NN/job.json`, `log.jsonl`) could not be read. The tool to extract them is committed and tested (see "Still open").

## What was added

All files are in `data/science-series/enwiki-20261101/`:

| File | What it holds | How it is made |
| --- | --- | --- |
| `<subject>/members.tsv` (6 files, 160 KB) | One row per series member: pack ID, dump member, member SHA-256, definition SHA-256, titles, titles excluded by hand, pages built from, SHA-256 of the sorted page-ID list, first and last page ID | Generated from the committed definitions, manifests and inventory |
| `coverage.json` | Per subject: manifest and its SHA-256, pages selected, pages outside every member, pages left out by hand, pages built from (with a page-ID digest), series members, dump members used, series members per dump member | Generated, as above |
| `left-out-by-hand.tsv` | The 11 pages taken out of definitions by hand, with the reason and the doc that records it | Written by hand from the docs named in it |
| `builds.tsv` | Per subject: jobs built, articles packed, articles left out with a notice, and why | Copied from the driver-log table in the 2026-12-20 receipts |
| `v2-packs.tsv` | The 49 official version 2 article packs: bucket, bytes, articles, identity digest | Parsed from the conversion logs of 2026-12-23 (`add-image-map` for maths, physics, CS and biology; `convert-v2` for chemistry and earth and space) |

**Tool:** `scripts/science_series_records.py`:
- `members [--check]` regenerates, or with `--check` verifies, `members.tsv` and `coverage.json`.
- `v2-packs <log>...` regenerates `v2-packs.tsv`.
- `notices --jobs <card>/enwiki-20261101/jobs --subject <s>` writes `<s>/notices.tsv` from the job records.

The output is fully determined by its inputs, so a rebuild is byte-identical.

**Tests:** `scripts/test_science_series_records.py` (14 tests) checks that:
- the generated files are current;
- each subject's `members.tsv` covers every definition;
- every page left out by hand has a recorded reason;
- for every subject, pages built from − articles left out with a notice = articles packed = articles in the version 2 packs;
- the official set has 49 article packs;
- the notice parser and the job-record reader work on a synthetic series.

The existing checks in `scripts/test_science_series_data.py` still pass.

**Page-ID manifests:** the full lists stay as committed on 2026-12-20 (`<subject>/*.pages.tsv`, 233,301 lines, 14.7 MB in all). Each series member's page IDs can be derived from its definition and the manifest. `members.tsv` pins them with a SHA-256 of the sorted IDs (one decimal ID and a line feed each), so no list was duplicated.

## Source pins

| Field | Value |
| --- | --- |
| Dump | enwiki, generation 2026-11-01, public XML dump |
| Inventory | `enwiki-2026-11-01.SHA256SUMS`, 19 page-range members, SHA-256 `7175bc0a122f1be94b45a4af9441b7581c204a74f937cba11c8b3fe83bca2175` |
| Per series member | The dump member and its SHA-256 (column 2–3 of `members.tsv`); each is checked against the inventory when the records are made |
| Per definition | The definition's SHA-256, checked against `series.json` |
| Image width | 500 px |

Every subject reads all 19 members.

**Selection tables (`page`, `linktarget`, `categorylinks`, `redirect`):**
- The repository records only shortened SHA-256s (`PACK_005_WIKIPROJECT_TAGGED_SCIENCE_2026-12-05.md`).
- The full digests are in `tables/enwiki-20261101-sha1sums.txt` and each `measure/<subject>/tags.json` on the card.
- They were not readable today (see "Still open").

## Selection, coverage and fan-out

| Subject | Selected (manifest) | Outside every member | Left out by hand | Built from | Left out with a notice | Packed | Series members | Members per dump member | Version 2 article packs | Image volumes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Maths | 29,368 | 5 | 9 | 29,354 | 2 | 29,352 | 69 | 1–12 | 6 | 4 |
| Physics | 18,351 | 0 | 0 | 18,351 | 7 | 18,344 | 46 | 1–7 | 4 | 3 |
| Computer science | 6,252 | 2 | 0 | 6,250 | 0 | 6,250 | 24 | 1–4 | 2 | 1 |
| Biology | 69,636 | 22 | 2 | 69,612 | 26 | 69,586 | 148 | 2–29 | 14 | 6 |
| Chemistry | 31,644 | 15 | 0 | 31,629 | 16 | 31,613 | 72 | 2–7 | 7 | 2 |
| Earth and space | 78,050 | 25 | 0 | 78,025 | 25 | 78,000 | 165 | 5–18 | 16 | 10 |
| **All** | **233,301** | **69** | **11** | **233,221** | **76** | **233,145** | **524** | | **49** | **26** |

**What the columns mean:**
- **Outside every member:** pages created after the dump. No dump member holds them, so no definition asks for them.
- **Left out by hand:** taken out during the build, before jobs could leave articles out by themselves.
- **Built from:** the pages the jobs were asked to build.
- **Packed:** in the version 1 packs. This number equals the article count of the version 2 packs for every subject (`v2-packs.tsv`).
- **Image volumes:** counted from the published folders listed in `HANDOFF_2026-12-23.md`. They are not part of these records.

## Left out by hand (11 pages)

| Series member | Page | Title | Reason |
| --- | --- | --- | --- |
| enwiki-maths-15 | 1626747 | Financial econometrics | not in the dump |
| enwiki-maths-32 | 9237855 | Singapore math | not in the dump |
| enwiki-maths-32 | 12846728 | Society for Quantitative Analysis of Behavior | deleted since the dump |
| enwiki-maths-69 | 81741865, 82512540, 82473472, 83009160, 83747776, 80668537 | Agentive logic, Continuous binomial distribution, Quantum geometry (condensed matter), Prevalence threshold, Snapology, Viterbi semiring | deleted since the dump (2026-11-24 to 12-06) |
| enwiki-biology-147 | 84291851 | Bibliography about the history of death and funerary practices | re-created on the wiki since the dump (now page 84745924) |
| enwiki-biology-148 | 81340544 | Seung-beom Kim | Wikidata soft-redirect stub, renders with no readable text |

**Sources:**
- **Maths:** `PACK_005_REDUCED_IMAGES_2026-12-05.md`. The titles are still in the definitions' `include` lists and are named in their `exclude` lists.
- **Biology:** `REM_013_2_RECREATED_AND_EMPTY_ARTICLES_2026-12-18.md`. The titles were removed from `include`, and the originals are in `definitions/orig/`. Which title was which case was settled on 2026-12-23:
  - which pack each title was in, from `orig/`;
  - a read-only Action API query: the bibliography now has a different page ID, and the Seung-beom Kim page is a 60-byte stub.

**Correction to the 2026-12-20 receipts:**
- They say maths had "4 pages removed by hand". There were 9 titles, all in `exclude` lists of three definitions (15: 1, 32: 2, 69: 6).
- `series.json` counts 29,354 articles to build, which is the 29,363 titles in definitions less these 9.

## Notices

- **Per subject:** 76 articles were left out by the jobs with a notice, with the reasons in `builds.tsv`. In total that is 61 deleted since the dump, 9 not in the dump and 6 whose text was hidden on the wiki since the dump. The split by subject is in `builds.tsv`.
- **The counts agree:** for each subject, pages built from − left out with a notice = packed, and that equals the articles in the published version 2 packs. So no article went missing without a notice, and no extra one appeared.
- **Per series member: not recorded.** Which series member left out which article, and the media notices (images kept as renderings, images left out for licence or size), are only in the job records on the build card.

## Still open for REM-013.1

1. **Notices for each series member:**
   - Mount the build card and run, for each subject:
     ```
     python3 scripts/science_series_records.py notices --jobs "$CARD/enwiki-20261101/jobs" --subject <subject>
     ```
     It exits with status 2, naming the series members, if any job record is missing or has no report. Those would have to come from `build-<subject>.log`.
   - Then commit the six `notices.tsv` files and check that each subject's "article left out" rows equal `builds.tsv`.
   - **Expected gap:** every series job ran (2026-12-05 to 12-14) before media notices were saved for resumed runs (REM-013.4 fix, 2026-12-21), so a job that was interrupted and resumed may under-report media notices. Article notices survive resumes (`resume/selection.json`).
2. **Full selection-table digests:** copy `tables/enwiki-20261101-sha1sums.txt` and the per-table SHA-256s from `measure/<subject>/tags.json` into `data/science-series/enwiki-20261101/`.
3. **The three initial topics:** maths, physics and CS are PACK-005's three curated seeds (`PACK_005_CURATED_SIMPLE_ENGLISH_2026-12-02.md`). The enwiki packs that replaced the Simple English measurements are recorded here like the other three subjects, so nothing more is needed for them.

Point 1 is the substantive gap. REM-013.1 should stay unticked until the notice files are committed.
