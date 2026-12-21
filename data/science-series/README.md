# Core-science series receipts

The selections the official core-science packs were built from, kept so the series can be checked and rebuilt (REM-013.1). The full record is in `docs/REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md`.

`enwiki-20261101/` holds, from the pinned 2026-11-01 English Wikipedia dump:
- `enwiki-2026-11-01.SHA256SUMS`: the dump's member inventory, SHA-256 `7175bc0a…2175`.
- For each subject (`maths`, `physics`, `cs`, `biology`, `chemistry`, `earthspace`):
  - `*.pages.tsv`: the page-ID manifest (`page_id<TAB>title`), the subject's full selection.
  - `definitions/`: the pack definitions (`enwiki-<subject>-NN.json`, at most 500 titles each) and `series.json`. The series record holds the manifest's SHA-256, the member each pack reads, and the pages outside every member.
    - **Earlier versions:** files ending in `.orig`, `.before-*`, or in `orig/`, are the versions before a page was removed by hand during the build. The receipts doc lists why.
  - `measure.sh`: the script that measured the selection. Physics, CS, biology, chemistry and earth and space have one; the maths commands are in `docs/PACK_005_MATHS_SELECTION_2026-12-05.md`. Local paths were replaced with `$CARD` and `$REPO`; nothing else changed.

**Copied from the build card on 2026-12-20.** Apart from the path substitution in `measure.sh`, every file is byte-identical to the card's copy.

`scripts/test_science_series_data.py` checks that:
- each manifest matches the hash its series records;
- every definition pins the inventory and one of its members;
- no pack holds more than 500 titles;
- no page or title belongs to two subjects.

Titles and page IDs come from Wikipedia (CC BY-SA 4.0).
