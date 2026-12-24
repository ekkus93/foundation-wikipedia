# REM-013.1: per-member series records (2026-12-23)

**Goal (REM-013.1):** record source pins, coverage and fan-out, and page-ID manifests for each owner-selected core-science subject. REM-013.4 also left this item the notice receipts for each series member.

This adds records for each series member to the receipts committed on 2026-12-20 (`REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md`, `data/science-series/`). Nothing was rebuilt.

**Result in short:**
- Source pins, selection, coverage, fan-out and page-ID records are committed for all six subjects and all 524 series members.
- For every subject, the counts agree from the selection through to the 49 published version 2 packs.
- **Notices for each series member (added the same evening, once the build card was mounted again):** committed for all six subjects and all 524 members, 9,980 notices in all. Each subject's "article left out" rows equal `builds.tsv`. See "Notices for each series member" below.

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

**Selection tables (`page`, `linktarget`, `categorylinks`, `redirect`, plus `category` and `page_props`):**
- **Full digests committed (2026-12-23, evening):** `data/science-series/enwiki-20261101/selection-tables.tsv` gives each table's bytes, full SHA-256 and SHA-1, read from the build card's `tables/` folder.
- **Each SHA-1 matches Wikimedia's published `enwiki-20261101-sha1sums.txt`** (that file's SHA-256 is `81610e0dba71448dd548b7f4014a8ab82d56e3a8de55bdb49ddd54e4d2ff74d5`). The test suite checks that the two columns agree.
- **The four shortened SHA-256s** in `PACK_005_WIKIPROJECT_TAGGED_SCIENCE_2026-12-05.md` (`page` `c06b89b5…343b`, `linktarget` `e12f4e10…f9e0`, `categorylinks` `682a2079…33ab`, `redirect` `61395840…bb27`) match the full digests, so the tables read today are the ones the selection was measured from.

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
- **Per series member:** see the next section.

## Notices for each series member (added 2026-12-23, evening)

`<subject>/notices.tsv` lists every notice each series member reported, one row per notice: the member, its job state, the **source** the notice was read from, its kind, what it is about, and the reason. Members with no notices have no rows.

**Sources.** The command reads the best record that survives for each member, in this order:
1. **Job record** (`jobs/<member>/job.json`, or the `succeeded` event in `log.jsonl`). Chemistry and earth and space still have these.
2. **Console output** of the member's last successful run (`jobs/<member>.run-<time>.out`, or `run.out`, `run2.out`, … for maths-01, which was built by hand before the driver existed). The job folders of maths, CS and biology were deleted after their packs moved to the A54, but their console output remains. The run prints its notices between "Writing and verifying the pack…" and "Wrote …".
   - **Checked:** for all 237 chemistry and earth-and-space members, the console output lists exactly the same notices as the job record.
3. **Driver log** (`build-<subject>.log`), only if it records the member as built. Physics was built in shared passes that saved no console output for each job, and its job folders are gone, so only the driver log remains. **It records articles left out, not image notices, so physics's image notices are lost.**

| Subject | Members | Source | Articles left out | Articles renamed | Images kept as rendering | Images left out | Rows |
| --- | --- | --- | --- | --- | --- | --- | --- |
| maths | 69 | console output | 2 | 5 | 1395 | 10 | 1412 |
| physics | 46 | driver log (articles only) | 7 | 0 | 0 | 0 | 7 |
| cs | 24 | console output | 0 | 5 | 162 | 1 | 168 |
| biology | 148 | console output | 26 | 199 | 1502 | 28 | 1755 |
| chemistry | 72 | job record | 16 | 21 | 564 | 13 | 614 |
| earthspace | 165 | job record | 25 | 44 | 4407 | 1548 | 6024 |
| **All** | **524** | | **76** | **274** | **8030** | **1600** | **9980** |

- **Every member has a receipt.** The command exits with status 2 and names any member with no usable record; it exited 0 for all six subjects.
- **The article notices agree with `builds.tsv`** for every subject (76 in all). `scripts/test_science_series_records.py` now checks this, and that no notice is left unclassified.
- **"Article renamed"** (274 notices, new kind): the article was renamed on Wikipedia after the dump and packed under its dump title. Nothing is lost; the notice is informational.
- **Known gap, image notices of resumed members:** 22 members failed once and were resumed (maths 11, biology 3, chemistry 4, earth and space 4). All ran before the REM-013.4 fix (2026-12-21) that keeps media notices across a resume, so their receipts may miss image notices from the earlier runs. Article notices survive resumes, and they match the totals.

Regenerate with:
```
python3 scripts/science_series_records.py notices --jobs "$CARD/enwiki-20261101/jobs" --subject <subject>   # --check to verify
```

## Still open for REM-013.1

1. ~~Notices for each series member~~: done, above. Physics's image notices and the earlier-run image notices of 22 resumed members are lost, and recorded as such.

**Nothing substantive is left for the records part of REM-013.1.** Whether the losses above are acceptable, and whether to tick REM-013.1, is the owner's decision.
2. ~~Full selection-table digests~~: done (see "Source pins").
3. **The three initial topics:** maths, physics and CS are PACK-005's three curated seeds (`PACK_005_CURATED_SIMPLE_ENGLISH_2026-12-02.md`). The enwiki packs that replaced the Simple English measurements are recorded here like the other three subjects, so nothing more is needed for them.

## CI and owner decision

- **Exact-head CI:** `b73df356` (records): Rust workspace 51521061469 and Platform shells 51521061628 passed. `d2bf163e` (notice receipts and table digests): Rust workspace 51524575307 and Platform shells 51524575354 passed.
- **Ticked by the owner on 2026-12-23**, accepting the two recorded losses: physics's image notices, and the earlier-run image notices of 22 resumed members.
