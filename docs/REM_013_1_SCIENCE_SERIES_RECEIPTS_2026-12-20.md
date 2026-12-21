# REM-013.1: core-science series receipts (2026-12-20)

This records the selection, source pin, coverage and page-ID manifests for all six owner-selected core-science subjects, as built from the pinned 2026-11-01 enwiki dump. Every number here was read from the build card on 2026-12-20, from:
- the series records (`series-<subject>-500/series.json`);
- the pack definitions;
- the manifests (`measure/<subject>/…pages.tsv`);
- the driver logs (`build-<subject>.log`).

The build card is the `enwiki-20261101/` folder on the build card (an ext4 microSD card).

**Not claimed:** topical quality. Deterministic output says nothing about whether the selection is a good one (R-013).

## Source pin

All 524 pack definitions name the same source:

| Field | Value |
| --- | --- |
| Project | `enwiki` |
| Generation | `2026-11-01` |
| Inventory (`content/SHA256SUMS`, 19 members) | SHA-256 `7175bc0a122f1be94b45a4af9441b7581c204a74f937cba11c8b3fe83bca2175` |
| Member | Each definition names one of the 19 page-range members and its SHA-256 |
| Image width | 500 px (owner choice, 2026-12-05) |

The drivers verified each member against the inventory before use, and deleted it after its packs were built and verified.

## Selection

Each subject's manifest is the union of three sources:
1. **WikiProject tags:** `resolve-project-tags`.
2. **The subject's category tree:** `resolve-dump-topic`, hidden and left-out categories removed.
3. **The "mostly tagged" rule:** `add-mostly-tagged`. An untagged article is added if it sits in a category whose articles are at least 50% tagged, with at least 3 tagged.

After that, biographies and anything already in an earlier subject were taken out. So each article is in exactly one subject.

| Subject | WikiProjects | Category tree | Extra exclusions | Selection doc |
| --- | --- | --- | --- | --- |
| Maths | Mathematics | Category:Mathematics, depth 5 | biographies | `PACK_005_MATHS_SELECTION_2026-12-05.md` |
| Physics | Physics | Category:Physics, depth 5 | biographies, maths | `PACK_005_PHYSICS_SELECTION_2026-12-08.md` |
| Computer science | Computer_science | Category:Computer_science, depth 5 | biographies, maths, physics | this doc |
| Biology | Molecular_Biology, Microbiology, Biology, Genetics, Anatomy, neuroscience, virus, Physiology, Ecology, Computational_Biology, Evolutionary_biology | Category:Biology, depth 4 | biographies, maths, physics, CS | this doc |
| Chemistry | Chemistry, chemicals | Category:Chemistry, depth 4 | biographies, earlier subjects, 2,693 molecular-formula index pages (titles like `C2H6O`) | this doc |
| Earth and space | Astronomy, Astronomical_objects, Geology, Environment, Weather, WikiProject_Volcanoes, Climate_change, Rocks_and_minerals, WikiProject_Earthquakes, Oceans, Limnology_and_Oceanography | Category:Earth sciences + Category:Astronomy, depth 4 | biographies, earlier subjects. The owner chose option A on 2026-12-11: everything, including catalogue stars, asteroids and storms | this doc |

The owner dropped species (a "tree of life" series) on 2026-12-10: about 518,000 articles would not fit on the A54's card alongside the core sciences.

The measurement scripts are kept beside the manifests (`measure/<subject>/measure.sh`, with their logs).

## Manifests and coverage

| Subject | Manifest (page ID, title) | Lines | SHA-256 | Outside every member | Packs | Titles in definitions |
| --- | --- | --- | --- | --- | --- | --- |
| Maths | `maths/maths-d5-no-bio.pages.tsv` | 29,368 | `2566aa0acd6718070a33095780e536ee0949364ae8a3f71238651e655fd04431` | 5 | 69 | 29,363 |
| Physics | `physics/physics-d5-no-bio-no-maths.pages.tsv` | 18,351 | `c5556b89953d38f605a774f7c5a4c1333ec5a27af53e167da4b72e492865b6b2` | 0 | 46 | 18,351 |
| Computer science | `cs/cs-d5-no-bio-no-maths-no-physics.pages.tsv` | 6,252 | `203e78fac891b6618587c2af4cb2ff4aec259088b154e5aea8650665edda588f` | 2 | 24 | 6,250 |
| Biology | `biology/biology-d4-no-bio-no-earlier.pages.tsv` | 69,636 | `7da0bb4a99754850dbef607fb33f15fd1109965b89bc6cec333c46ee339f2630` | 22 | 148 | 69,612 |
| Chemistry | `chemistry/chemistry-no-formula-index.pages.tsv` | 31,644 | `468306ff97afad8dfaaa1e5a9a022d7171ca07f85ae2afe6724ca8c4c5e5a20e` | 15 | 72 | 31,629 |
| Earth and space | `earthspace/earthspace-d4-no-bio-no-earlier.pages.tsv` | 78,050 | `f9f0b441f00d7e9ed5ae60492b607dbcc58213c7cbd464e312de293a1a7aa6a5` | 25 | 165 | 78,025 |
| **All** | | **233,301** | | **69** | **524** | **233,230** |

**Checks (all passed):**
- **Manifest hashes:** each subject's `series.json` records its manifest's SHA-256, and each recorded hash matches the manifest on the card.
- **Pack size:** every pack definition has at most 500 titles, and no title appears twice.
- **No overlap:** no page ID is in two subjects' manifests, and no title is in two subjects' definitions.
- **Packed titles:** every title in a definition is in that subject's manifest.
- **Manifest titles not packed:** these are exactly the series' "outside every member" pages, created after the dump. The exceptions are:
  - **Maths:** 4 pages were removed by hand during the build, `enwiki-maths-15`, `-32` and `-69`. Originals are kept as `*.json.orig` and `*.json.before-deleted`.
  - **Biology:** 2 titles were removed from packs 147–148: one page re-created under a new ID after the dump, and one Wikidata redirect stub. Originals are in `series-biology-500/orig/`. REM-013.2 later made the builder leave such articles out with a notice instead of failing.

## Builds

From the driver logs. Maths pack 01 was the trial build on 2026-12-05 (`PACK_005_MATHS_TRIAL_PACK_2026-12-05.md`), so its log has 68 lines.

| Subject | Built | Articles packed | Images | Bytes (v1) | Left out with a notice | Ran |
| --- | --- | --- | --- | --- | --- | --- |
| Maths | 69 / 69 | 29,352 | 72,959 + trial | 5.48 GB + trial | 2 (1 deleted since the dump, 1 text hidden) | 2026-12-05 11:11 → 12-07 00:03 |
| Physics | 46 / 46 | 18,344 | 49,321 | 3.62 GB | 7 (deleted since) | 12-08 08:35 → 12-09 13:02 |
| Computer science | 24 / 24 | 6,250 | 8,037 | 0.47 GB | 0 | 12-09 14:47 → 12-10 01:27 |
| Biology | 148 / 148 | 69,586 | 134,190 | 9.79 GB | 26 (25 deleted since, 1 not in the dump) | 12-10 01:28 → 12-11 10:41 |
| Chemistry | 72 / 72 | 31,613 | 72,621 | 2.70 GB | 16 (12 deleted since, 4 not in the dump) | 12-11 12:26 → 12-12 13:27 |
| Earth and space | 165 / 165 | 78,000 | 253,226 | 17.28 GB | 25 (16 deleted since, 5 text hidden, 4 not in the dump) | 12-12 02:29 → 12-14 06:43 |

**Image format differences:**
- Maths 1–69 and physics 1–36 store images losslessly.
- Every later pack stores photos as JPEG (owner choice, 2026-12-09, `b069e119`).
- The owner hasn't asked for the early packs to be rebuilt.

## Current-format (v2) packs

| Subjects | v2 output | Where it is | Evidence |
| --- | --- | --- | --- |
| Maths, physics, CS, biology | 26 article packs + 14 image volumes (14.0 GB), signed official | Installed on the owner's A54 | `ARCH_001_A54_SERIES_LIBRARY_2026-12-12.md` |
| Chemistry | 7 article packs + 2 image volumes (2.29 GB), signed official | `series-v2-signed/` on the card, with `series-v2-chemistry.sha256` | |
| Earth and space | 16 article packs + 10 image volumes (11.86 GB) | `series-v2-earthspace/` on the card, with `SHA256SUMS` and `registry.json` | `scratch/a54-transfer-2026-12-17/earthspace-verify.txt`: every file OK |

## Still open for REM-013.1

1. **Durable copies:**
   - **Old-format outputs:** the v1 `pack.wpack` outputs of maths, physics, CS and biology are no longer on the card. Their job folders, definitions and manifests are kept.
   - **Converted packs:** now backed up from the A54 to the development computer (owner decision, 2026-12-20), at `~/foundation-wikipedia-backups/series-v2-official-2026-12-12/`:
     - 40 files, 14 GB: 26 article packs and 14 image volumes, named by pack ID.
     - Each copy passed `wiki-pack verify`: every object intact, the official `foundation-wikipedia` signature (key `ee24d083334a607f`) verified, and the identity digest equal to the one the A54's library has installed.
     - A `SHA256SUMS` of the file bytes sits beside them.
     - Chemistry and earth and space are on the build card as well as the A54, so all six subjects now have a second copy off the phone.
   - **Manifests and definitions:** now committed in `data/science-series/enwiki-20261101/` (owner decision, 2026-12-20). They're copied byte-for-byte from the card, except that `measure.sh` has local paths replaced. `scripts/test_science_series_data.py` checks them on every CI run.
   - The owner's 2026-12-05 advice was to keep a second copy of built packs off the phone.
2. **Rebuildability:** REM-013.4 is rebuilding representative jobs from the same pins and comparing them with the originals. It is running now, and its result goes in its own doc.

Point 1 is settled. REM-013.1 stays open until REM-013.4's rebuild comparison is recorded.
