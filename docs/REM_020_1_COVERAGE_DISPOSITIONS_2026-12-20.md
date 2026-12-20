# REM-020.1: coverage register dispositions and the six defect regressions (2026-12-20)

**Code head checked:** `32457ee4`. Each disposition is computed from the remediation TODO's checkboxes at that commit, so it is only as current as the TODO. Parent boxes are the owner's and are not counted: a row is "evidence complete" when every sub-item of every owning REM item is ticked with its evidence.

## The six reproduced defects

All six have committed regressions that run in CI. Audit: [REM_010_1_DEFECT_REGRESSIONS_2026-12-18.md](REM_010_1_DEFECT_REGRESSIONS_2026-12-18.md), with the baseline failures recorded in each REM evidence doc.

Rechecked at `32457ee4`:
- Every named test still exists, and none is `#[ignore]`d or gated.
- Today's Rust workspace runs on master include them and passed, for example `fa673bc0` 5/5.

| Defect | Regression(s) | Owning item status |
| --- | --- | --- |
| F01 saved images lost in old-pack cleanup | `removing_old_packs_keeps_a_saved_only_librarys_images`, `removing_old_packs_frees_only_what_no_saved_article_uses` (`crates/wiki-ffi/src/saved_offline.rs`) | REM-001: all sub-items done |
| F02 builder output not installable | `a_finished_build_jobs_output_installs_in_the_current_library` (`crates/wiki-pack-builder/src/public_dump_pack.rs`); also the offline matrix through `build_output::complete` (REM-010.2) | REM-002: .1–.4 done; .5 open (desktop and Android install of an exported set, multi-article build) |
| F03 stale Verified publisher | `installed_trust_follows_the_current_keyring_after_reopening` (`crates/wiki-ffi/src/android.rs`), `installed_trust_is_decided_again_under_each_keyring` (`crates/wiki-store/src/library/tests.rs`); device: `FailedPackUiTest` | REM-003: all sub-items done |
| F04 custom pack replaces or blocks an official family | `a_custom_pack_cannot_replace_an_official_family`, `a_custom_pack_cannot_version_block_an_official_family` | REM-004: .1–.4 done; .5 open (both directions, two publishers, rotation, folder import, recovery) |
| F05 missing pack cannot be reimported | `a_missing_article_pack_is_restored_from_its_own_file`, `a_missing_image_volume_in_use_is_restored_from_its_own_file` | REM-005: all sub-items done |
| F06 lost search index silently empty | `a_lost_search_index_is_reported_not_silently_empty` | REM-006: all sub-items done |

So each demonstrated defect is fixed and has a passing regression. REM-002.5 and REM-004.5 are broader qualification left open; neither defect is unfixed.

## Converter follow-up

The converter's hardcoded version 1 and later-generation behaviour is owned by **REM-007**. All four sub-items are done, with evidence in `REM_007_1_GENERATION_IDENTITY_2026-12-17.md`, `REM_007_2_MONOTONIC_VERSIONING_2026-12-17.md`, `REM_007_3_RECOVERABLE_PUBLICATION_2026-12-17.md` and `REM_007_4_CAPSTONE_GENERATION_QUALIFICATION_2026-12-17.md`.

## Coverage register

"Canonical note" records an owner hold or decision on the original canonical task, from the owner decisions and holds in force. A row can have complete remediation evidence and still be held open canonically.

| Original parent | Owners | Disposition at this commit | Canonical note |
| --- | --- | --- | --- |
| SRC-002 | REM-011 | Open: REM-011.1, REM-011.3, REM-011.4 | owner hold |
| SRC-005 | REM-011 | Open: REM-011.1, REM-011.3, REM-011.4 | owner hold |
| STORE-002 | REM-001, REM-008, REM-014 | Open: REM-008.4, REM-008.5, REM-014.3 | owner keeps open until power-loss and device qualification |
| STORE-003 | REM-005, REM-006, REM-009 | Open: REM-009.3, REM-009.4, REM-009.5 | owner keeps open until power-loss and device qualification |
| STORE-004 | REM-006 | **Evidence complete**: every owner item is ticked |  |
| PACK-002 | REM-011, REM-016 | Open: REM-011.1, REM-011.3, REM-011.4, REM-016.1, REM-016.3, REM-016.4, REM-016.5 |  |
| PACK-003 | REM-014 | Open: REM-014.3 |  |
| PACK-004 | REM-002, REM-010 | Open: REM-002.5, REM-010.3 |  |
| PACK-005 | REM-007, REM-013, REM-017 | Open: REM-013.1, REM-013.3, REM-013.4, REM-017.2, REM-017.3, REM-017.4, REM-017.5 | owner keeps it unchecked |
| PACK-006 | REM-002, REM-007, REM-010, REM-013 | Open: REM-002.5, REM-010.3, REM-013.1, REM-013.3, REM-013.4 |  |
| TRUST-001 | REM-003 | **Evidence complete**: every owner item is ticked |  |
| TRUST-002 | REM-003 | **Evidence complete**: every owner item is ticked |  |
| TRUST-003 | REM-004, REM-009 | Open: REM-004.5, REM-009.3, REM-009.4, REM-009.5 | needs an owner decision |
| RAG-003 | REM-015 | Open: REM-015.1, REM-015.2, REM-015.3, REM-015.4, REM-015.5 | needs the owner's review marks |
| AI-003 | REM-015 | Open: REM-015.1, REM-015.2, REM-015.3, REM-015.4, REM-015.5 | needs the owner's live test |
| UX-004 | REM-001, REM-008, REM-014 | Open: REM-008.4, REM-008.5, REM-014.3 |  |
| PUI-001 | REM-012 | Open: REM-012.1, REM-012.2, REM-012.3, REM-012.4 |  |
| PUI-002 | REM-016 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5 |  |
| PUI-004 | REM-002, REM-016 | Open: REM-002.5, REM-016.1, REM-016.3, REM-016.4, REM-016.5 |  |
| STATE-003 | REM-016, REM-018 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5, REM-018.1, REM-018.2, REM-018.3, REM-018.4 |  |
| MOB-003 | REM-016 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5 | needs live TalkBack with the owner |
| MOBPACK-001 | REM-003, REM-005, REM-019 | Open: REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |  |
| MOBPACK-002 | REM-001, REM-002, REM-004, REM-010 | Open: REM-002.5, REM-004.5, REM-010.3 |  |
| MOBPACK-003 | REM-010, REM-014, REM-017 | Open: REM-010.3, REM-014.3, REM-017.2, REM-017.3, REM-017.4, REM-017.5 |  |
| MOBPACK-004 | REM-009, REM-017 | Open: REM-009.3, REM-009.4, REM-009.5, REM-017.2, REM-017.3, REM-017.4, REM-017.5 | needs an owner decision |
| LOCAL-003 | REM-015 | Open: REM-015.1, REM-015.2, REM-015.3, REM-015.4, REM-015.5 | needs an owner decision |
| UPD-001 | REM-019 | Open: REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 | needs an owner decision |
| UPD-002 | REM-003, REM-004, REM-005, REM-007, REM-009 | Open: REM-004.5, REM-009.3, REM-009.4, REM-009.5 |  |
| UPD-003 | REM-002, REM-007, REM-010 | Open: REM-002.5, REM-010.3 |  |
| UPD-004 | REM-001, REM-008, REM-009, REM-019 | Open: REM-008.4, REM-008.5, REM-009.3, REM-009.4, REM-009.5, REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |  |
| SEC-001 | REM-003, REM-004, REM-009, REM-018 | Open: REM-004.5, REM-009.3, REM-009.4, REM-009.5, REM-018.1, REM-018.2, REM-018.3, REM-018.4 |  |
| ARCH-001 | REM-007, REM-008, REM-009, REM-013, REM-014, REM-017, REM-018 | Open: REM-008.4, REM-008.5, REM-009.3, REM-009.4, REM-009.5, REM-013.1, REM-013.3, REM-013.4, REM-014.3, REM-017.2, REM-017.3, REM-017.4, REM-017.5, REM-018.1, REM-018.2, REM-018.3, REM-018.4 | the owner ticks it |
| QA-001 | REM-016 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5 | needs live TalkBack with the owner |
| QA-002 | REM-017 | Open: REM-017.2, REM-017.3, REM-017.4, REM-017.5 |  |
| QA-003 | REM-009, REM-010 | Open: REM-009.3, REM-009.4, REM-009.5, REM-010.3 |  |
| REL-001 | REM-010, REM-016, REM-019 | Open: REM-010.3, REM-016.1, REM-016.3, REM-016.4, REM-016.5, REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |  |
| REL-002 | REM-010, REM-015, REM-017, REM-019 | Open: REM-010.3, REM-015.1, REM-015.2, REM-015.3, REM-015.4, REM-015.5, REM-017.2, REM-017.3, REM-017.4, REM-017.5, REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |  |
| REL-003 | REM-020 | Open: REM-020.1, REM-020.2, REM-020.3, REM-020.4, REM-020.5 |  |

| Supplemental entry | Owners | Disposition at this commit |
| --- | --- | --- |
| `RULE-L13` | REM-018, REM-020 | Open: REM-018.1, REM-018.2, REM-018.3, REM-018.4, REM-020.1, REM-020.2, REM-020.3, REM-020.4, REM-020.5 |
| `RULE-L14` | REM-018, REM-020 | Open: REM-018.1, REM-018.2, REM-018.3, REM-018.4, REM-020.1, REM-020.2, REM-020.3, REM-020.4, REM-020.5 |
| `RULE-L18` | REM-014, REM-018 | Open: REM-014.3, REM-018.1, REM-018.2, REM-018.3, REM-018.4 |
| `RULE-L1099` | REM-018, REM-020 | Open: REM-018.1, REM-018.2, REM-018.3, REM-018.4, REM-020.1, REM-020.2, REM-020.3, REM-020.4, REM-020.5 |
| `PUI-001/NARR-L729` | REM-012 | Open: REM-012.1, REM-012.2, REM-012.3, REM-012.4 |
| `PUI-002/NARR-L736` | REM-016 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5 |
| `QA-001/NARR-L991` | REM-016 | Open: REM-016.1, REM-016.3, REM-016.4, REM-016.5 |
| `QA-002/NARR-L1010` | REM-017 | Open: REM-017.2, REM-017.3, REM-017.4, REM-017.5 |
| `REL-001/NARR-L1045` | REM-019 | Open: REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |
| `REL-002/NARR-L1062` | REM-019 | Open: REM-019.1, REM-019.2, REM-019.3, REM-019.4, REM-019.5 |
| `REL-003/NARR-L1079` | REM-020 | Open: REM-020.1, REM-020.2, REM-020.3, REM-020.4, REM-020.5 |
| `ARCH-001/ADR-SAVED` | REM-001, REM-008 | Open: REM-008.4, REM-008.5 |
| `ARCH-001/ADR-KILL` | REM-009 | Open: REM-009.3, REM-009.4, REM-009.5 |
| `ARCH-001/ADR-PHONE` | REM-017 | Open: REM-017.2, REM-017.3, REM-017.4, REM-017.5 |
| `ARCH-001/ADR-CLEANUP` | REM-008, REM-018 | Open: REM-008.4, REM-008.5, REM-018.1, REM-018.2, REM-018.3, REM-018.4 |

## Summary

- **Evidence complete** (every owning item done): STORE-004, TRUST-001 and TRUST-002. These are ready for canonical reconciliation (REM-018.3), subject to the owner.
- **Every other row is open,** with the exact open sub-items named above. Most wait on device or manual checks (REM-002.5, 004.5, 008.4, 009.3–009.5, 016, 017, 019, 020), owner input (REM-015, 016.4, 017.5, 019.3–019.5), larger unstarted work (REM-011, 012, 013), or documentation reconciliation (REM-018).
- **No row lacks a disposition,** and no row is marked complete by its checkbox alone.

REM-020.1 is complete once this register is committed and its exact-head CI is checked. The rows themselves stay open as listed, and REM-020.4/.5 reconcile them again at the end.
