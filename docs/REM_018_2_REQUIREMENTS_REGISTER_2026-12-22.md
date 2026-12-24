# REM-018.2: governing requirements and current evidence (2026-12-22)

One row for each requirement in the [remediation spec](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md) (R-001 to R-020) and for STORE-004, TRUST-001, TRUST-002 and PACK-003 from the [canonical TODO](WIKIPEDIA_AI_READER_TODO.md). It replaces the status columns of the [2026-12-18](REM_018_2_REQUIREMENTS_REGISTER_2026-12-18.md) and [2026-12-20](REM_018_DOCS_RECONCILIATION_2026-12-20.md) passes, which stay as history. It changes no code and ticks nothing. Canonical and parent-box disagreements are in [REM-018.3](REM_018_3_STATUS_DISCREPANCIES_2026-12-22.md).

## How to read it

- **Qualified:** the requirement's work is evidenced in committed docs that cite exact-head CI, and no part of its acceptance is known to be missing. Remaining limits are named. It is not owner acceptance.
- **Partial:** some of it is evidenced; the gaps are named.
- **Open:** no committed evidence that closes any of its items.
- **CI codes**, from the [receipts index](REM_018_4_RECEIPTS_INDEX_2026-12-21.md): **C** = confirmed on GitHub on 2026-12-21 or 2026-12-22 (workflows passed on that exact commit). **N** = recorded in the evidence doc only; GitHub no longer holds those runs.
- Sources are the evidence docs, the receipts index and the remediation TODO's boxes. Not every doc was re-read end to end, and no test was run for this register.

## Remediation requirements

| Req. | Requirement (short) | Evidence | Commit (CI) | Status | Gaps and limits |
| --- | --- | --- | --- | --- | --- |
| R-001 | Old-pack cleanup keeps saved content and images | [REM_001](REM_001_SAVED_IMAGE_CLEANUP_2026-12-14.md) | `89981128`, `5cd48f44` (N) | Qualified | The doc's CI heading names `89981128` but cites runs on `5cd48f44` |
| R-002 | Normal GUI and CLI builds produce installable v2 sets | [REM_002](REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md), [REM_002_5](REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21.md), [Wikidata link fix](REM_002_5_WIKIDATA_EDIT_LINK_2026-12-21.md) | `325513b0` (N); `98f7c3a6` had a Windows/macOS desktop failure, `6365394a` passed (C); `87d8a03b` (C) | Partial | REM-002.5 is unticked. The 002.5 doc cites no CI. One build job cannot yield several article packs (500-article limit). No single record maps each 002.5 case (GUI/CLI equivalence, multi-output, missing or corrupt volume, incomplete job) to a test |
| R-003 | Installed trust follows the current keys | [REM_003](REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14.md) | `886e4729` (N); `e5d3284b` (C) | Qualified | Owner policy: failed packs are kept but not read |
| R-004 | Replacement only within an authenticated family | [REM_004](REM_004_REPLACEMENT_AUTHORITY_2026-12-14.md) | `874a65f7` (N); `27f46162` (C) | Qualified | No app screen offers custom replacement; custom packs install side by side |
| R-005 | Missing packs and volumes can be restored | [REM_005](REM_005_PACK_RESTORATION_2026-12-14.md), [UI and disk full](REM_005_RESTORATION_UI_AND_DISK_FULL_2026-12-15.md) | `7c77948a`, `274d7403` (N) | Qualified | |
| R-006 | Lost v2 search is detected and rebuilt locally | [REM_006](REM_006_SEARCH_INDEX_REBUILD_2026-12-14.md), [repair UI](REM_006_SEARCH_REPAIR_UI_2026-12-15.md) | `9e5695d8`, `274d7403` (N) | Qualified | Open-time and search cost are tracked under R-017 |
| R-007 | Stable families and monotonic versions | [007.1](REM_007_1_GENERATION_IDENTITY_2026-12-17.md), [007.2](REM_007_2_MONOTONIC_VERSIONING_2026-12-17.md), [007.3](REM_007_3_RECOVERABLE_PUBLICATION_2026-12-17.md), [007.4](REM_007_4_CAPSTONE_GENERATION_QUALIFICATION_2026-12-17.md) | `e2e149bd`, `a72ccaee`, `b3993453` (N) | Qualified | Official path used a throwaway key; export with the production key is an owner step. 007.1 names no commit or run |
| R-008 | Saved-article migration, ownership, retire dead code | [design](REM_008_SAVED_STORE_DESIGN_2026-12-18.md), [migration](REM_008_SAVED_STORE_MIGRATION_2026-12-18.md), [callers](REM_008_5_CALLER_INVENTORY_2026-12-20.md) | `13550643` (N); `354ffd98`, `1e9c9711` (C); `82c798e4` | Partial | 008.4: tests for "no file writes in migration" (`82c798e4`) and storage lost mid-migration (`1e9c9711`) are not yet written up in the migration doc; no device run or real card removal. 008.5: v1 code not retired (waits on 008.4, and on STORE-002 for the media group) |
| R-009 | Crash, disk and device recovery of the v2 library | [009.1](REM_009_1_LIBRARY_KILL_HARNESS_2026-12-18.md), [009.2](REM_009_2_FAULT_INJECTION_2026-12-18.md), [009.3 A54](REM_009_3_A54_IMPORT_INTERRUPTION_2026-12-20.md), [009.4 A54](REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md) | `4579c996`, `8e32dc20` (N); `fdb24363` (C) | Partial | Source access lost mid-import and a system-initiated stop not tried; card removal skipped by the owner for moves; no power-loss run (009.5, in v0.1 scope) |
| R-010 | Tests follow the supported product path | [010.1](REM_010_1_DEFECT_REGRESSIONS_2026-12-18.md), [010](REM_010_TEST_PATHS_AND_GATE_2026-12-20.md) | `c3654b47` (N); `fa673bc0`, `fec167ea`, `d1a1da8e`, `32457ee4` (C) | Qualified | |
| R-011 | Source provenance and fixtures | [011.2](REM_011_2_NEGATIVE_CASES_2026-12-18.md), [rule decisions](OWNER_DECISIONS_7_10_SOURCE_RULES_2026-12-18.md) | `4579c996`, `c3654b47` (N) | Partial | 011.1 and 011.3 deferred past v0.1 by the owner; 011.4 (Enterprise) open for lack of access |
| R-012 | Source discovery and download in the desktop | none | | Open | Deferred past v0.1 by the owner |
| R-013 | Reproducible science builds and job policy | [series receipts](REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md), [013.2](REM_013_2_RECREATED_AND_EMPTY_ARTICLES_2026-12-18.md), [013.3](REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21.md), [013.4](REM_013_4_REBUILD_AND_RESUME_2026-12-20.md) | `c3654b47` (N); `482a5d78`, `1376d638` (per docs) | Partial | 013.1: core-science subjects unfinished; 013.4 unticked (notice receipt per series member is 013.1 work) |
| R-014 | Truthful offline completeness and credits | [014.1](REM_014_1_AVAILABILITY_STATES_2026-12-18.md), [014.2](REM_014_2_OMISSION_RECORDING_2026-12-18.md), [014.3](REM_014_3_VISUALS_EVIDENCE_2026-12-20.md), [014.4](REM_014_4_AVAILABILITY_TESTS_EVIDENCE_2026-12-20.md), [A54](REM_014_A54_SCREENS_AND_LATE_VOLUMES_2026-12-20.md) | `c25fe03f`, `f2f86a14`, `041ad82f`, `965ecbdd` (C) | Partial | 014.3 waits on the owner's decision about drawn maps in saved copies |
| R-015 | AI quality, privacy and failure qualification | none for the REM items; earlier work: [owner review sheet](RAG_003_OWNER_ANSWER_REVIEW_SHEET_2026-12-05.md), [A54 offline answer](LOCAL_003_A54_OFFLINE_ANSWER_2026-12-03.md) | | Open | No human marks (015.1), no live hosted requests (015.4), 015.5 not run; 015.2 and 015.3 deferred |
| R-016 | UI, accessibility and policy copy | [016.2](REM_016_2_SETTINGS_COPY_2026-12-18.md), [walkthrough](REM_016_UI_WALKTHROUGH_2026-12-20.md), [contrast and motion](REM_016_3_CONTRAST_AND_MOTION_2026-12-20.md), [desktop accessibility](REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21.md) | `ddf23515` (N); `bd011b00`, `0a6b6a62` (C) | Partial | 016.3: Android keyboard, focus, large text and rotation not finished; 016.4: TalkBack and desktop assistive technology (owner) |
| R-017 | Measured full-library budgets | [017.1](REM_017_1_SCALE_REPLAY_2026-12-18.md), [017.2](REM_017_2_A54_FULL_LIBRARY_2026-12-20.md), [index merge](REM_017_3_INDEX_MERGE_2026-12-21.md), [first search](REM_017_3_FIRST_SEARCH_WARM_2026-12-21.md), [017.4](REM_017_4_STARTUP_MEASUREMENTS_2026-12-21.md) | `48418577` (N); `4d0c92c6`, `6556aabe` (C); `272b856d` (per doc) | Partial | Measured library is not the whole declared science set; 017.3 other scale costs; no budgets set (017.5). No CI job times start-up |
| R-018 | Current docs, debt and completion claims | [018.1](REM_018_1_DOC_RECONCILIATION_2026-12-18.md), [code docs](REM_018_1_CODE_DOCS_2026-12-21.md), [2026-12-20 pass](REM_018_DOCS_RECONCILIATION_2026-12-20.md), this register, [018.3](REM_018_3_STATUS_DISCREPANCIES_2026-12-22.md), [018.4 index](REM_018_4_RECEIPTS_INDEX_2026-12-21.md) | `4579c996` (N) | Partial | 018.3 changes need the owner; 018.4: older CI receipts cannot be re-confirmed; some raw data is outside the repo |
| R-019 | Packages, distribution and custody | [release candidates](REM_019_1_RELEASE_CANDIDATES_2026-12-20.md), [licence review](REM_019_4_LICENCE_BRANDING_REVIEW_2026-12-21.md) | `7a8e20eb`, `6556aabe` (C) | Partial | No 019 item ticked: rebuild from the release head, run Windows/macOS installers, official v2 packs and catalog, licence decisions, key custody and backup, publication |
| R-020 | Requalify and reconcile the whole remediation | [020.1](REM_020_1_COVERAGE_DISPOSITIONS_2026-12-20.md) | `67074dbb` (per TODO) | Partial | 020.2 to 020.5 not started. The 020.1 table describes `32457ee4`; items ticked since then show there as open |

## Named canonical items

| ID | Requirement (short) | Evidence | Commit (CI) | Status | Gaps and limits |
| --- | --- | --- | --- | --- | --- |
| STORE-004 | Offline full-text index with a rebuild path | TODO Done note (2026-11-16, network-off search); v2: REM_006 docs; [REM_017_2](REM_017_2_A54_FULL_LIBRARY_2026-12-20.md) | `8d7e2d65` (N); `9e5695d8`, `274d7403` (N) | Qualified | A54 searches of v2 libraries were with Work offline on (REM_002_5), not recorded as an airplane-mode run under this ID. Tantivy was not benchmarked (ADR 0006 is an owner decision) |
| TRUST-001 | Official signing; tampered or forged official packs cannot install or show as verified | [qualification](TRUST_001_OFFICIAL_SIGNING_QUALIFICATION_2026-11-17.md) (v1); v2: REM_003 | `ca836d29` (N, v1); `886e4729` (N) | Qualified | The 2026-11-17 doc names no commit or run. Publisher key custody (ADR 0008: offline or rotate before public release) is a release gate under REM-019.4 |
| TRUST-002 | Four distinct trust statuses; custom never looks official | [qualification](TRUST_002_TRUST_STATUS_QUALIFICATION_2026-12-21.md) | `6ec943e6` (C); `f41492d6`, `e5d3284b` | Qualified | Owner wording: Android and desktop Settings. Desktop library detail and confirmation screens are PUI-001 |
| PACK-003 | All required visuals offline; recorded omissions under closed categories | TODO notes; [PACK_003](PACK_003_OFFLINE_IMAGES_2026-11-17.md); REM_014 docs | `9fd0525a` (N, v1); `c25fe03f`, `965ecbdd` (C) | Partial | Airplane-mode acceptance on real packs predates pack format v2; the v2 A54 checks (REM_014, REM_002_5) used Work offline or screen checks. REM-014.3's drawn-map decision is open. The canonical tick stands by owner decision D6 |

## Settings capability and copy claims

| Claim | Backing | Status and gap |
| --- | --- | --- |
| Desktop privacy promises (no analytics, nothing requested under Work offline, AI only on Send, what stays local) | [tests](REM_018_2_DESKTOP_PRIVACY_TESTS_2026-12-21.md), [in-flight cancel](REM_018_2_WORK_OFFLINE_CANCELS_2026-12-21.md) | Evidenced. No packet capture. Some gates are checked by reading source; chat Send has no native offline guard |
| Android network and privacy lines | `PrivacySettingsUiTest` shows each line; `BackupExclusionTest`, `ManifestBackupTest` | Display and backup exclusion evidenced; not every sentence has a behaviour test |
| Trust texts | TRUST-002 above | Evidenced for Android and desktop Settings |
| Open-source licences screen | [licence review](REM_019_4_LICENCE_BRANDING_REVIEW_2026-12-21.md) | Notices generated and drift-checked; neither screen had been looked at when the review was written; project licence and name text await the owner |

## Counts

| Set | Qualified | Partial | Open |
| --- | --- | --- | --- |
| R-001 to R-020 | 7 (001, 003–007, 010) | 11 (002, 008, 009, 011, 013, 014, 016–020) | 2 (012, 015) |
| STORE-004, TRUST-001, TRUST-002, PACK-003 | 3 | 1 (PACK-003) | 0 |
| **All 24** | **10** | **12** | **2** |

## Update 2026-12-23 (evening)

Added on master after `78e120dafd98b54730d17a823d018aee09301079`. The tables above are the 2026-12-22 state and are kept. This update replaces the rows below; rows not listed are unchanged. It ticks nothing. Receipts are in the [receipts index](REM_018_4_RECEIPTS_INDEX_2026-12-21.md#update-2026-12-23-evening); new discrepancies (I1–I8) and proposals (P1–P8) are in [REM-018.3](REM_018_3_STATUS_DISCREPANCIES_2026-12-22.md#update-2026-12-23-evening).

CI codes as above, plus **C23** = confirmed on GitHub on 2026-12-23 (evening pass). Older **C** rows were not re-checked in this pass.

| Req. | Evidence added since 2026-12-22 | Commit (CI) | Status (was) | Gaps and limits now |
| --- | --- | --- | --- | --- |
| R-002 | [GUI/CLI equivalence](REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22.md); REM-002.5 and the parent ticked (owner, 2026-12-23) | `55d4dcf8` (C); owner tick `2069be47` (C23) | **Qualified** (Partial) | One build job cannot yield several article packs (500-article limit, by design). The older "no single record" gap is closed by the equivalence doc |
| R-007 | Defect in the versioning of a reconversion over a pre-versioning registry, found and fixed under REM-019.3 ([REM_019_3](REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23.md)) | `2475ed69` (C23, 4/5: unrelated Pack inputs failure); `6b0c5bf9` (C23) | Qualified (unchanged) | Defect I1 is recorded only in the REM-019.3 doc (P1). Production-key export still the owner's step |
| R-008 | [mixed libraries](REM_008_4_MIXED_LIBRARIES_2026-12-22.md), [retirement](REM_008_5_RETIREMENT_2026-12-22.md); 008.4 ticked | `232723a2`, `34dd8e8d`, `c31d437f` (C) | Partial (unchanged) | 008.5: only the media group (`media_gc`, `shared_media`, `media_lease`, `legacy_store` and their CLI) is left; it waits for STORE-002. The 2026-12-22 row's 008.4 gaps are closed |
| R-009 | [interrupted imports](REM_009_3_INTERRUPTED_IMPORTS_2026-12-22.md), [library move](REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md), [failure coverage](REM_009_5_FAILURE_COVERAGE_2026-12-22.md); 009.3 and 009.4 ticked (owner, 2026-12-23) | `23318514`, `c16f3bd3`, `7518c619` (C); owner tick `be63b447` (C23) | Partial (unchanged) | 009.5: power loss is not tested and needs the owner's choice (HANDOFF_2026-12-23, item 1). Card removal on the device skipped by owner decision for 009.3 and 009.4 |
| R-013 | 013.4 ticked (owner, 2026-12-23); all six subjects now have signed version 2 article packs with the image-volume map ([REM_019_3](REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23.md)) | `52d3277b`, `1376d638`, `232723a2` (C); `1c3b1a6e` (C23) | Partial (unchanged) | 013.1: source pins, coverage and page-ID manifests for each official subject and per-series-member notice receipts are not recorded; the REM_013_1 v2 table is out of date (I7). Card data of the REM-013.4 rebuild was deleted (I8) |
| R-014 | 014.3 and the parent ticked (owner, 2026-12-23); [credits and fixtures](REM_014_3_CREDITS_AND_FIXTURES_2026-12-22.md), [save from packs](REM_014_SAVE_FROM_PACKS_2026-12-22.md) | `ab892df9`, `c3eb9c5b` (C); owner ticks `8ae96d8b`, `57323784` (C23) | **Qualified** (Partial) | Not recorded: diagram and formula appearance by eye and pinch zoom on the A54; Android image zoom on the emulator only. The official packs on the A54 cannot name the volume of some images until the version 2 import (I4, P4) |
| R-015 | [REM-015.5](REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22.md) host and emulator tests, including the full-text toggle and a failed on-device model (`6678fda3`) | `4e787433` (C); `6678fda3` first under `2f8a9866` (C23, **6/8, two failures**), Android passed on `0c0a9b4e`, Pack inputs on `6b0c5bf9` (C23) | **Partial** (Open) | 015.1 no human marks; 015.4 no live hosted or secure-store round trip; 015.5 no live traffic evidence and its doc records no CI for `6678fda3` (I2, P2); 015.2 and 015.3 deferred |
| R-016 | [desktop accessibility](REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21.md) keyboard pass over the real Linux app; [Android accessibility](REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22.md) | `1cd65e38` (C23, 3/5: CRLF test defect), `d0226022` (C23, 5/5); `8dab20ed` (C) | Partial (unchanged) | 016.3: unlinked images by keyboard and Android rotation await the owner; Settings at 2× text, zoom inside an article frame, WebView2/WKWebView and the A/V player not checked. 016.4: live TalkBack and desktop screen readers (owner). Viewer fix `62f707d5` unrecorded |
| R-018 | This update, the REM-018.3 and receipts updates | `9637d0ca` (C23, 2/2) | Partial (unchanged) | 018.3 waits on the owner's answers (P1–P8); 018.4: older CI is recorded only in the docs, card data deleted on 2026-12-23, the official registry is not durable (P7) |
| R-019 | [REM_019_3](REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23.md): 49 signed version 2 article packs with SHA-256, upgrade checks in scratch libraries, copied to the A54 and verified there, not installed | `2475ed69`, `6b0c5bf9`, `1c3b1a6e` (C23) | Partial (unchanged) | 019.3: no signed catalog for the version 2 packs; transfer, resume and failed-update checks through the clients not run; A54 import pending. 019.1: Windows/macOS installers (owner). 019.2, 019.4, 019.5 open |

| ID | Change | Status (was) | Gaps and limits now |
| --- | --- | --- | --- |
| PACK-003 | REM-014.3 ticked; the drawn-map rule decided (18a) | Partial (unchanged) | Airplane-mode acceptance on real packs still predates format v2; the A54's official packs lack the image-volume map until the import (I4). The canonical tick stands by owner decision D6 |

### Settings claims

Unchanged, except: the chat review's "Show the full text that is sent" now has an instrumented test (`ChatReviewFullTextUiTest`, run in the Android FFI bridge emulator job) and a desktop source test.

### Counts (2026-12-23 evening)

| Set | Qualified | Partial | Open |
| --- | --- | --- | --- |
| R-001 to R-020 | 9 (001–007, 010, 014) | 10 (008, 009, 011, 013, 015–020) | 1 (012, deferred) |
| STORE-004, TRUST-001, TRUST-002, PACK-003 | 3 | 1 (PACK-003) | 0 |
| **All 24** | **12** | **11** | **1** |

"Qualified" here is the register's evidence rating, not owner acceptance. R-002 and R-014 moved to Qualified only after the owner ticked every child and the parent; R-015 moved from Open to Partial on host and emulator tests, not on human marks or live traffic.
