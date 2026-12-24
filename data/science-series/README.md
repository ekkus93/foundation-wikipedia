# Core-science series receipts

The selections the official core-science packs were built from, kept so the series can be checked and rebuilt (REM-013.1). The full record is in `docs/REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md`.

`enwiki-20261101/` holds, from the pinned 2026-11-01 English Wikipedia dump:
- `enwiki-2026-11-01.SHA256SUMS`: the dump's member inventory, SHA-256 `7175bc0a…2175`.
- For each subject (`maths`, `physics`, `cs`, `biology`, `chemistry`, `earthspace`):
  - `*.pages.tsv`: the page-ID manifest (`page_id<TAB>title`), the subject's full selection.
  - `definitions/`: the pack definitions (`enwiki-<subject>-NN.json`, at most 500 titles each) and `series.json`. The series record holds the manifest's SHA-256, the member each pack reads, and the pages outside every member.
    - **Earlier versions:** files ending in `.orig`, `.before-*`, or in `orig/`, are the versions before a page was removed by hand during the build. The receipts doc lists why.
  - `measure.sh`: the script that measured the selection. Physics, CS, biology, chemistry and earth and space have one; the maths commands are in `docs/PACK_005_MATHS_SELECTION_2026-12-05.md`. Local paths were replaced with `$CARD` and `$REPO`; nothing else changed.

- `<subject>/members.tsv` (generated): one row per series member (pack definition): its dump member and that member's SHA-256, the definition's SHA-256, its titles, the titles excluded by hand, and the SHA-256 of its sorted page-ID list.
- `coverage.json` (generated): per subject, the selection, the pages outside every member, the pages left out by hand, the pages the jobs were asked to build (with a page-ID digest) and the fan-out over dump members.
- `left-out-by-hand.tsv`: the 11 pages taken out of definitions by hand during the build, with the reason and the doc that records it.
- `builds.tsv`: per subject, the jobs built, the articles packed and the articles left out with a notice, as read from the driver logs on 2026-12-20.
- `selection-tables.tsv`: the six SQL tables the selection was measured from, with bytes, full SHA-256 and SHA-1; each SHA-1 matches Wikimedia's published `enwiki-20261101-sha1sums.txt`. Read from the build card on 2026-12-23.
- `v2-packs.tsv`: the 49 official version 2 article packs (bucket, bytes, articles, identity digest), parsed from the conversion logs of 2026-12-23.
- `<subject>/notices.tsv` (generated from the build card, 2026-12-23): every notice each series member reported, with the record it was read from (`source`): the job record, the console output of the member's last successful run, or for physics only the driver log, which keeps articles left out but no image notices. Regenerate or `--check` with `scripts/science_series_records.py notices --jobs "$CARD/enwiki-20261101/jobs" --subject <subject>`.

`scripts/science_series_records.py members` regenerates `members.tsv` and `coverage.json` from the files above (`--check` verifies them); `v2-packs <log>...` regenerates `v2-packs.tsv`. The record is `docs/REM_013_1_SERIES_RECORDS_2026-12-23.md`.

**Copied from the build card on 2026-12-20.** Apart from the path substitution in `measure.sh`, every file is byte-identical to the card's copy.

`scripts/test_science_series_data.py` checks that:
- each manifest matches the hash its series records;
- every definition pins the inventory and one of its members;
- no pack holds more than 500 titles;
- no page or title belongs to two subjects.

Titles and page IDs come from Wikipedia (CC BY-SA 4.0).

`scripts/test_science_series_records.py` checks that the generated files are current, that every page left out by hand has a recorded reason, and that for every subject the pages built from, less the articles left out with a notice, equal both the articles packed and the articles in the published version 2 packs.
