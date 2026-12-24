# REM-018.3: box states that disagree with the evidence (2026-12-22)

Every place found where a box in the [canonical TODO](WIKIPEDIA_AI_READER_TODO.md) or the [remediation TODO](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md) disagrees, or may disagree, with committed evidence. **No box was ticked or unticked.** The owner decides. Companion: [requirements register](REM_018_2_REQUIREMENTS_REGISTER_2026-12-22.md).

Owner rules applied: parent boxes are the owner's; STORE-002 and STORE-003 stay open until power-loss and device qualification; RAG-002 stays open until there is UI and device evidence; MOB-001 was closed by the owner on 2026-11-26; TRUST-002's Done note reads "Android and desktop Settings".

**Method.** Every unticked item and its latest notes were compared with the evidence docs. Ticked items were checked for later contradicting evidence and for a recorded qualification, not re-qualified. The canonical TODO is over 1 MB; its long dated progress history was searched, not read line by line.

## A. Proposed: tick (evidence appears complete)

| # | Box | Why | Caveat |
| --- | --- | --- | --- |
| A1 | Canonical SRC-005, sub-box "Duplicate/deleted/redirect/category-cycle and beta-schema-change cases" | REM-011.2 covers exactly these and is ticked ([evidence](REM_011_2_NEGATIVE_CASES_2026-12-18.md)); the owner answered its three questions (decisions 7–9) | SRC-005 itself stays open: the fixtures sub-box is REM-011.3, deferred |
| A2 | Canonical RAG-003, sub-box "Factual, explanation, multi-section, selection, ambiguity and no-answer questions" | `fixtures/rag003/article_chat_suite_v1.json` has all six kinds (no-answer as `off_topic`), 100 cases, and the A54 ran them | The second sub-box (answer support, citation precision) needs the owner's marks |
| A3 | Canonical ARCH-001, "One bad article fails a whole pack build" | REM-013.2 ticked: leave-out with notice ([evidence](REM_013_2_RECREATED_AND_EMPTY_ARTICLES_2026-12-18.md), owner decisions 10 and 10a) | |
| A4 | Canonical ARCH-001, "Build image caches were kept after each pack" | Owner decision 12; REM-013.3 ticked ([evidence](REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21.md)) | |
| A5 | Remediation parents REM-001, 003, 004, 005, 006, 007, 010 (unticked) | Every child is ticked and the requirement is rated Qualified in the register | Parents are the owner's. 007's production-key export is still an owner step |
| A6 | Remediation REM-018.1 | The last unaudited parts (ADRs 0004/0005, Python staging sections) were audited on 2026-12-22 | Items left for the owner are in the [2026-12-20 pass](REM_018_DOCS_RECONCILIATION_2026-12-20.md), section 1c |
| A7 | Remediation REM-018.2 | The register covers R-001–R-020, STORE-004, TRUST-001/002, PACK-003 and Settings claims | Tick after review and exact-head CI |

## B. Proposed: owner decision (may be tickable)

| # | Box | State of evidence | Question |
| --- | --- | --- | --- |
| B1 | REM-014.3 | Its evidence doc says it "stays open only for the owner's decision on drawn maps in saved copies" | Decide the drawn-map rule, then tick |
| B2 | REM-009.4 | Killed and full moves both ways on the A54; the after-switch window covered by emulator tests; card removal skipped by owner decision ([evidence](REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md)) | Does the skip satisfy "absent/remounted card"? |
| B3 | REM-008.4 | The three gaps in the migration doc: file-write ENOSPC (`82c798e4`: migration writes no file bytes), storage removed mid-batch (`1e9c9711`, injected), device run (no old saves on the A54). The first two are not written up | Accept injected removal and no device run? If so, add the write-up, then tick |
| B4 | REM-002.5 | Host multi-pack, desktop-level and A54 folder-import runs exist; several article packs from one build job is impossible by design; the doc cites no CI | Needs a short record mapping each case in the box to a test with exact-head CI before ticking |
| B5 | Canonical RAG-002 (all sub-boxes ticked) | UI and device evidence now exists: A54 selection → citation → exact highlight (MOB-003 note of 2026-12-05, REM-016.5) | Is the owner's condition met? |
| B6 | Canonical UPD-001, sub-box "Evaluate CDN/hosting/mirror…" | [ADR 0009](adr/0009-official-pack-hosting.md) chose hosting; a signed test catalog is live | The note says this sub-box is the owner's |
| B7 | Canonical ARCH-001: flat shared-image directory; second internal copy; many small packs; whole-manifest listing; image collection | Written against the v1 store. ADR 0012's library (one index, indexed ownership, install in place) replaced it ([REM_017_1](REM_017_1_SCALE_REPLAY_2026-12-18.md), [REM_017_2](REM_017_2_A54_FULL_LIBRARY_2026-12-20.md)) | Close as superseded, or keep until REM-017.2 measures the full set? Each box asks for its own A54 measurement, and not all have one |
| B8 | Canonical ARCH-001 "Interrupted imports do not resume" | On the A54, WorkManager resumed an import after force-stop (REM-009.3) | A system (low-memory) kill, the case that was seen, has not been re-tried |
| B9 | Canonical parents whose sub-boxes are all ticked: PACK-002, PACK-004, PACK-006, PUI-002–005, UX-004, MOBPACK-001–004, LOCAL-003, UPD-002–004, SEC-001, TRUST-003, QA-002 | Several "Not yet" notes are out of date: the Pack Builder was exercised in the running app (REM-016.1), desktop-built packs imported on the A54 (REM-002.5, 004.5), the A54 card move done (REM-009.4), release-APK and desktop start-up measured (REM-017.4) | Many are held only by dependencies. SRC-002 (unticked, no Enterprise access) holds PACK-002 and through it PACK-004, PACK-006, PUI and UPD items. Revise that dependency, now that the public-dump route (SRC-003, ticked) is the one used? |

## C. Ticked boxes to look at again

| # | Box | Concern | Proposed |
| --- | --- | --- | --- |
| C1 | REM-017.4 [x] | [Its evidence doc](REM_017_4_STARTUP_MEASUREMENTS_2026-12-21.md) still says "**REM-017.4 stays open:** no CI job measures start-up yet" (the box was ticked in `54d22c1b`). Installed desktop packages and Windows/macOS starts are not timed. The box asks for "practical continuing device/host CI checks" | Either accept the doc's reasoning (launch smoke plus a per-candidate device script) and correct that sentence, or untick |
| C2 | Canonical PACK-003 [x] | Real-pack airplane-mode evidence predates format v2 | Keep (owner decision D6); re-run airplane mode in REM-019.2 |
| C3 | Canonical BOOT-001/002, MOD-001/002/003, SRC-001, AI-001 [x] | The item blocks carry no SHA or CI run, which the TODO's rules ask for. Most have a record in the qualification register further down; no "complete" entry was found there for MOD-002 | Keep; add pointers, and locate or write MOD-002's record |

## D. Unticked, evidence agrees they stay open

- **STORE-002, STORE-003** and their sub-boxes: software paths are covered (REM-008.3, 009.1, 009.2), but power loss and device qualification are outstanding. STORE-003's wording ("atomic content activation", "keep mutable user SQLite separate") predates ADR 0012, which has no active pack and keeps saves in the library; reword when the box is next touched.
- **SRC-002** (no Enterprise access); **SRC-005** fixtures sub-box (REM-011.3).
- **AI-003** and sub-boxes: adapters and secure storage are built; no live hosted request or recorded secure-store roundtrip (REM-015.4).
- **RAG-003** parent and measurement sub-box (REM-015.1); **LOCAL-003** parent has its sub-boxes ticked but answer correctness rests on RAG-003.
- **MOB-003**, **QA-001** accessibility sub-boxes: live TalkBack is the owner's check. **QA-003**: depends on QA-001.
- **PUI-001**: desktop Source Data download is REM-012 (deferred).
- **REL-001–003**: releases, checksums and publication need the owner. **FUT-001–007**: deferred.
- **REM-008.5, 009.3, 009.5, 011.1, 011.3, 011.4, 012.x, 013.1, 013.4, 015.x, 016.3, 016.4, 017.2, 017.3, 017.5, 018.3, 018.4, 019.x, 020.2–.5** and their parents.

## E. Stale text (no box change)

| Where | Stale statement | Suggested edit |
| --- | --- | --- |
| Remediation TODO header | "every implementation/qualification item below is unchecked" | Say items are ticked as evidenced |
| Remediation spec header | "implementation and qualification outstanding" | Point to the register |
| Remediation TODO, progress under REM-002 | ".5 … open for desktop-command and Android device install of an exported set" | The 2026-12-21 doc records both |
| Progress under REM-004 | ".5 open" (followed by a Done line) | Mark superseded |
| Progress under REM-011 | ".2 stays open on three owner questions" (box ticked) | Owner decisions 7–9 closed them |
| Progress under REM-018 | ".1 stays open: ADRs 0004/0005 and the Python staging sections…; CLAUDE.md's curl line, `--help` footer and crate comments are flagged" | All since done |
| Canonical STORE-004 and others | Dated 2026-10 progress entries ending "remains unchecked" for items since ticked | Leave as history; the Done notes govern |
| REM_020_1 table | Lists 004.5, 010.3, 013.3, 016.1, 016.5, 017.4 as open | Refresh at REM-020.4 |

## Update 2026-12-23

Added on master at `2939e21bb8d54ce98b760cae77c70b7b46a214fc`. Sections A–E above are the 2026-12-22 state and are kept. **No box was ticked or unticked by this update.** CI receipts are in the [receipts index](REM_018_4_RECEIPTS_INDEX_2026-12-21.md#update-2026-12-23).

### What changed since 2026-12-22

- **A1–A7:** ticked by owner decision 18e. REM-014.3 was left open then.
- **B1:** the drawn-map question is decided (18a), and saving from installed packs was added (18b, 18c). See F3.
- **B3, B4:** REM-008.4 and REM-002.5 are now ticked with exact-head CI. REM-009.3 was also ticked.
- **C1:** REM-017.4 was unticked (18d).
- **B2, B5–B9, C2, C3:** unchanged.
- **18f, 18g:** `activation.rs` with its one dependent media function, and the exact-revision Wikidata lookup, are removed with exact-head CI (`c31d437fb97555fa6713531a5bc81cfee49cef9f`, 7/7). **REM-008.5 is now blocked only by the media group** (`media_gc`, `shared_media`, `media_lease`, `legacy_store` and the `media-maintenance` / `media-owner-release` CLI), which waits for STORE-002 to close.
- **18h:** the owner will run the Windows and macOS installers later; REM-019.1 stays open until they report back.

### F. Proposals for the owner

| # | Box | Proposal | Reason | Caveat |
| --- | --- | --- | --- | --- |
| F1 | Remediation REM-009.4 | Tick | A54 killed and full moves, emulator recovery tests, card-out host tests on `c16f3bd3` (4/4) ([evidence](REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md)) | Card removal on the device was skipped by owner decision |
| F2 | Remediation REM-013.4 | Tick | Rebuild comparison, cancel, kill and resume, lost-notice fix and installed-size fix, each with exact-head CI (`52d3277b`, `1376d638`, `232723a2`) ([evidence](REM_013_4_REBUILD_AND_RESUME_2026-12-20.md)) | Per-series-member notice receipts are REM-013.1's work |
| F3 | Remediation REM-014.3 | Owner decision (may be tickable) | Real fixtures and credits through build, conversion, install, save and migration (`ab892df9`, 6/6 after one re-run); formula font and drawn maps done earlier | Diagram and formula appearance by eye and pinch zoom are not recorded; Android image zoom is tested on the emulator only |
| F4 | Remediation parent REM-002 | Owner's tick | All five children are ticked; 002.5 is [qualified](REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22.md) on `55d4dcf8` (5/5) | Parents are the owner's |

No other unticked child box looks complete: 008.5 (media group), 009.5 (power-loss decision), 011.1 and 011.3 (deferred), 011.4 (no Enterprise access), 012 (deferred), 013.1, 015 (deferred items, owner marks, keys and live traffic), 016.3 (two owner questions and remaining checks), 016.4, 017.2–.5, 018.3, 018.4, 019 and 020.2–.5. No ticked box is proposed for unticking.

### G. Exact-head CI behind each ticked child box

All 56 ticked remediation children, as re-read on 2026-12-23.

| State | Count | Boxes |
| --- | --- | --- |
| The evidence doc names exact-head CI that GitHub still shows as passed | 13 | 002.5, 003.3, 004.5, 008.4, 009.3, 010.2, 010.3, 010.4, 010.5, 013.3, 014.4, 016.1, 016.5 |
| The doc names passing CI, but GitHub no longer returns the runs | 38 | 001.1–.4, 002.1–.4, 003.1, .2, .4, 004.1–.4, 005.1–.4, 006.1–.5, 007.2–.4, 008.1–.3, 009.1, 009.2, 010.1, 011.2, 013.2, 014.2, 016.2, 017.1 |
| The evidence doc does not itself name passing CI for the closing work | 5 | 007.1, 014.1, 018.1, 018.2, 020.1 (below) |

| Box | What is missing | What exists |
| --- | --- | --- |
| 007.1 | No commit SHA or run ID; the doc points to a session report that is not in the repository | Its reproduction is inverted by the REM-007.2 regression test (`e2e149bd`), whose CI is recorded only |
| 014.1 | The closing head `f2f86a14` is named in the TODO note, not in a REM-014.1 evidence doc | `f2f86a14` 4/4, confirmed |
| 018.1 | The last audits (ADR 0004/0005, Python staging notes) cite no CI | Earlier parts cite `4579c996` (no longer returned); the audit commit was pushed under `07f7a799`, 2/2 |
| 018.2 | The 2026-12-22 register cites no CI of its own (A7 asked for review and exact-head CI) | Pushed under `07f7a799`, 2/2, confirmed |
| 020.1 | The doc still says it is complete once its CI is checked; the run is named only in the TODO note | `67074dbb` 2/2, confirmed |

Proposed: keep all five ticked, and add the CI line to the 014.1, 018.1, 018.2 and 020.1 evidence docs. Whether "recorded only" is enough for the 38 is the open REM-018.4 question (receipts index, gap 1).

### H. Inconsistencies found

| Where | Problem |
| --- | --- |
| Viewer fix `62f707d5` | Android FFI bridge failed on both attempts at that head, on image and pack-save tests, and no evidence doc records it. REM_016_3 Android says "Fixed" with a unit test and an A54 look but no CI. Later `2adc3cac` passed the workflow |
| [REM_014_3 visuals evidence](REM_014_3_VISUALS_EVIDENCE_2026-12-20.md), status of 2026-12-22 | Still lists the PNG-in-SVG path and real fixtures as open; `ab892df9` closed both |
| [REM_014_3 credits](REM_014_3_CREDITS_AND_FIXTURES_2026-12-22.md), "Remaining" | Still lists exact-head CI, recorded in the section below it |
| [Requirements register](REM_018_2_REQUIREMENTS_REGISTER_2026-12-22.md), R-002 and R-008 | Still says REM-002.5 is unticked and describes REM-008.4 gaps since closed |
| Receipts index, rows marked **C** for 2026-12-18 heads | GitHub no longer returns several of them |
| Remediation TODO | Header still says every item is unchecked; the REM-002 progress note still says .5 is open (rows of section E remain) |
| Dark-mode image backing `d7932840` | Described only in passing in the REM-019.1 doc; the REM-016.3 docs do not record it |

## Update 2026-12-23 (evening)

Added on master after `78e120dafd98b54730d17a823d018aee09301079`. Sections A–H above are kept as written. **No box was ticked or unticked by this update.** CI receipts are in the [receipts index](REM_018_4_RECEIPTS_INDEX_2026-12-21.md#update-2026-12-23-evening). Neither checklist's box states changed between the morning pass and this one except by the owner ticks below; the canonical TODO was not edited today.

### Resolved since the morning

| Entry | Resolution | Commit (CI) |
| --- | --- | --- |
| F1 (REM-009.4), and B2 before it | Ticked by the owner 2026-12-23. The note keeps the limit: card removal on the device was skipped by owner decision | `be63b4476c280285e3059e61d47f88b794518d18` (2/2) |
| F2 (REM-013.4) | Ticked by the owner 2026-12-23. Per-series-member notice receipts stay with REM-013.1 | `be63b447` (2/2) |
| F3 (REM-014.3), and B1 before it | Ticked by the owner 2026-12-23. The note keeps the limits: diagram and formula appearance by eye and pinch zoom on the A54 not recorded; Android image zoom on the emulator only | `8ae96d8b738d181c3628489db1f3de12d481e998` (2/2) |
| F4 (parent REM-002) | Ticked by the owner 2026-12-23 | `2069be47ba775bf153b2a5b338c027aef7c57eba` (2/2) |
| (not proposed) parent REM-014 | Ticked by the owner 2026-12-23 after 014.3; all four children ticked | `573237846796d01d77506977a67b44be25aad997` (2/2) |

These were the owner's decisions, not promotions by this pass. With them, the unticked remediation parents are REM-008, 009, 011, 012, 013, 015, 016, 017, 018, 019 and 020; each still has at least one open child (008.5, 009.5, 011.1/.3/.4, 012.x, 013.1, 015.x, 016.3/.4, 017.2–.5, 018.3/.4, 019.x, 020.2–.5).

### Earlier entries re-checked

| Entry | State on 2026-12-23 evening |
| --- | --- |
| A1–A7 | Ticked by owner decision 18e (morning record); unchanged |
| B3, B4 | Resolved in the morning record (008.4, 002.5 ticked) |
| B5 RAG-002, B6 UPD-001 sub-box, B7 ARCH-001 v1-store boxes, B8 ARCH-001 interrupted imports, B9 parents held by SRC-002 | **Still open**, unchanged. B9's list of stale "Not yet" notes grows: MOBPACK-001 still says a real Wikipedia pack is "not yet", while signed official version 2 packs for six subjects now exist (REM_019_3) |
| C1 REM-017.4 | Resolved in the morning record (unticked by decision 18d) |
| C2 PACK-003 | **Still open.** Real-pack airplane-mode evidence still predates format v2. See also I4 |
| C3 BOOT/MOD/SRC-001/AI-001 pointers, MOD-002 record | **Still open**, unchanged |
| D (open by evidence) | Unchanged, except that 009.4 and 013.4 have left the list. REM-015.5 and REM-016.3 gained evidence today and stay open (live traffic; Android items and the owner questions) |
| E (stale text) | **Still open.** Today's TODO edits left the header ("every implementation/qualification item below is unchecked") and the REM-002, REM-011 and REM-018 progress lines as they were |
| G 014.1, 018.1, 018.2, 020.1 CI lines | **Still open**; no evidence doc was changed for them |
| H viewer fix `62f707d5` unrecorded | **Still open** |
| H REM_014_3 visuals and credits docs, stale "open" lines | **Still open.** The owner's tick of 014.3 (`8ae96d8b`) now makes them more visibly stale |
| H register R-002, R-008 | **Resolved** in the [register update](REM_018_2_REQUIREMENTS_REGISTER_2026-12-22.md#update-2026-12-23-evening) |
| H receipts rows marked C that GitHub no longer returns | Recorded in the receipts index; **not re-checked** today (the `gh` token was invalid) |
| H remediation TODO header and REM-002 progress note | **Still open** (as E) |
| H dark-mode backing `d7932840` | **Still open** |

### I. New discrepancies found

| # | Where | Problem | Evidence |
| --- | --- | --- | --- |
| I1 | Remediation REM-007 [x] and REM-007.2 [x] | A defect in REM-007.2's scope was found on 2026-12-23: a registry written before versioning made the converter publish a changed conversion as version 1 again, and a change only to the image-volume map could never raise the version. It is fixed with a regression test that failed before the fix. It is recorded only in the REM-019.3 doc; neither the REM-007 notes nor `REM_007_2_MONOTONIC_VERSIONING_2026-12-17.md` mention it | Fix `2475ed6956f5100ef677e8be022096aaac586034` (4/5; Pack inputs failed for an unrelated reason); converter tests on Windows and macOS first green at `6b0c5bf99f0ad09cc2286e0d3b6b9b95a9c704c5` (3/3) |
| I2 | `REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22.md`, section "Two test gaps closed" | No CI recorded for `6678fda3`. Its docs-only head `2f8a9866` **failed** Android FFI bridge (51385031271, the emulator step, first head with the 95-test count) and Pack inputs (51385031291). The section still says the instrumented test "was compiled locally, not run" | The same Android workflow passed on the next head `0c0a9b4e` (51385668946); Pack inputs first passed with the new test at `6b0c5bf9`. The Android failure's cause was not read |
| I3 | Reader fixes `0c0a9b4e` (exact-title open of saved articles) and `455768c4` (element infobox micro periodic table) | Product fixes in both apps with no evidence doc and no REM item; only the handoffs describe them. `0c0a9b4e`'s Pack inputs run (51385668923) failed in the same step as I2's, not recorded anywhere | `455768c4` 6/6; `0c0a9b4e` 9/10 |
| I4 | Remediation REM-014 [x] and REM-014.1 [x] ("provide named missing dependency/repair actions"); canonical PACK-003 [x] | The official packs installed on the A54 (12 December) predate the image-volume map, so for some images the app cannot name the volume that holds them ("an image volume this pack does not name", REM_019_1). The version 2 packs that fix this are built and copied to the phone but **not installed** (HANDOFF_2026-12-23). The tests and the fixtures meet the box; the owner's real library does not yet | REM_019_1 release candidates; REM_019_3 |
| I5 | `1c3b1a6e` is labelled `feat(rem-014)` | Landed after REM-014 was ticked; it is REM-019.3 work (it changes no REM-014 behaviour, it adds the map to old packs). Traceability only; no box change | `1c3b1a6e` 5/5 |
| I6 | Canonical UPD-002 [ ] and its sub-box "preserve previous version" [x]; Progress (2026-12-03) "the earlier version is kept for rollback or removal" | Written against the v1 store. In the ADR 0012 library an installed update retires the earlier version: each REM_019_3 upgrade check ends "only version 2 article packs remain". The UPD-002 Accept ("failure leaves last working version usable") is a different, narrower claim | REM_019_3 upgrade checks (scratch libraries, not kept) |
| I7 | `REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md`, table "Current-format (v2) packs" | Out of date: chemistry and earth and space are now version 2 packs in place of those listed; maths, physics, CS and biology version 2 article packs are in `series-v2-core-2026-12-23`; the earth-and-space row's verify file `scratch/a54-transfer-2026-12-17/earthspace-verify.txt` was deleted | REM_019_3; HANDOFF_2026-12-23 (disk clean-up) |
| I8 | REM-007.1–.3 and REM-013.4 evidence docs | Raw data they cite on the build card (`scratch/rem-007-*`, `enwiki-20261101/rem013-4-rebuild`) was deleted in today's clean-up (owner's OK). The boxes rest on the docs' quoted output and the permanent tests; listed under unavailable artifacts in the receipts index | HANDOFF_2026-12-23 |

### Proposals for the owner (2026-12-23 evening)

No box is proposed for ticking. The open children named above still lack required evidence or owner input.

| # | Box or doc | Proposal | Reason |
| --- | --- | --- | --- |
| P1 | REM-007 [x] | Keep it ticked; add a dated note under REM-007 and in the REM-007.2 evidence doc recording I1 (fix `2475ed69`, regression test, CI at `6b0c5bf9`) | The defect is fixed and tested, and the fix is in the converter that REM-007 qualified. Unticking would not add evidence. The box should not read as if nothing was found later |
| P2 | REM-015.5 doc | Add a CI paragraph for `6678fda3`: the two failures on `2f8a9866`, the Android pass on `0c0a9b4e`, the Pack inputs pass on `6b0c5bf9`; correct "compiled locally, not run" | I2. REM-015.5 stays open regardless (live traffic) |
| P3 | Reader fixes `0c0a9b4e`, `455768c4` | Record them in a short evidence note under REM-019.2 (candidate acceptance fixes), or say that the handoff record is enough | I3 |
| P4 | REM-014 [x], REM-014.1 [x], PACK-003 [x] | Keep ticked; record the A54 import of the version 2 packs (with an element article such as Sulfur showing named volumes) in REM_019_3 as the real-library check of I4 | The software meets the box; the owner's installed set does not until the import |
| P5 | Canonical UPD-002 | Decide whether the earlier version is still meant to be kept after a successful update. If not, reword the sub-box and progress text when UPD-002 is next touched (as already proposed for STORE-003 in section D) | I6 |
| P6 | `REM_013_1` v2 table | Allow it to be updated to the version 2 locations, with I7's deleted verify file noted | I7; REM-013.1 stays open |
| P7 | Official registry | Keep a copy of `tmp/series-v2/registry.json` (and the two older registries) somewhere durable, for example in `~/foundation-wikipedia-backups/` or committed under `data/science-series/` | It decides every future version number and lives only in gitignored scratch and on the card (receipts index) |
| P8 | Still open from earlier | Answer B5 (RAG-002), B6 (UPD-001 sub-box), B7 and B8 (ARCH-001), B9 (the SRC-002 dependency), C3 (MOD-002 record), the G proposal (CI lines in four docs), section E (the agent may make those text-only edits) and receipts gap 1 ("recorded only" CI for 38 ticked children) | Unchanged since 2026-12-22 |

### REM-018.3 and REM-018.4 themselves

Both stay open. REM-018.3 waits on the owner's answers above and on the text fixes they allow. REM-018.4 still has receipts gap 1 (older CI recorded only in the docs), today's deleted card data and the registry's custody (P7), and the older heads were not re-checked in this pass.
