# Foundation Library — Review Remediation TODO

**Status:** Planned; every implementation/qualification item below is unchecked  
**Created:** 2026-12-14  
**Baseline reviewed SHA:** `fbe2f4670ccafc1361d4101891f0795508062aa0`  
**Requirements:** [Remediation SPEC](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md)  
**Project checklist:** [Canonical TODO](WIKIPEDIA_AI_READER_TODO.md)

This checklist implements the 2026-12-14 review's six reproduced defects, converter-version follow-up, broader weaknesses and incomplete evidence. It supplements the project checklist for this remediation effort. It does not reset or complete canonical tasks. The coverage register at the end accounts for every review entry assessed Partial, Incorrect, Unverified or Not implemented.

**Execution and completion rules**

- Fix confirmed P1 defects first. Develop the baseline regressions before or with each fix; record the failing baseline outcome and passing corrected outcome. Start independent work without waiting for unrelated credentials, hardware or publication.
- Each parent requires its own listed children, acceptance criteria and relevant [SPEC requirement](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). Planning, a local pass, an old device run or this document's creation checks no box.
- Use current shared Library/app entrypoints. Retired-store tests and test-only conversion are not substitutes for the supported workflow.
- Preserve accepted ADR decisions, user content, revision identity, attribution and provider consent. Keep confirmed defects separate from backlog work and unverified questions.
- Record qualification in committed `REM_<NNN>_<TOPIC>_<YYYY-MM-DD>.md` evidence: task/finding/original IDs, exact tested code SHA, reproduction, commands/results, CI URL and matching head, artifact/dataset digests, applicable device/OS/storage, failure/recovery and limitations. Essential receipts must remain useful after CI artifact expiry.
- Follow repository master-only integration and exact-head CI rules. Re-read ambiguous remote write acknowledgements before retrying. Reconcile original TODO/spec states in a deliberate evidence-backed change; preserve dated history and owner-held gates.
- Hardware, human marks, credentials and publication dependencies stay explicitly open where required. They do not stop independent synthetic/software fixes. Publication and existing owner-held live checks retain their authorization boundaries.

Required software checks, in repository CI order, before committing implementation:

```sh
cargo fmt --all
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s scripts
python3 scripts/verify_fixture_provenance.py
```

Use documented Python dependencies/test-directory permissions and pinned model prerequisites for integration gates. Add the relevant desktop lint/typecheck/test/build, native/Android, hostile-pack and current-path integration checks for the changed surfaces. Unit regressions use local synthetic inputs and throwaway keys; fixtures under `fixtures/` require sidecars and new `scripts/*.py` helpers require corresponding tests.

**Priority and sequencing**

| Work | Priority/type | Completion dependencies |
| --- | --- | --- |
| REM-001–REM-004 | P1 defects F01–F04 | Begin independently; coordinate trust/replacement schema and supported build metadata. |
| REM-005–REM-006 | P2 defects F05–F06 | Missing-file restoration must share REM-004 identity policy; search work can start independently. |
| REM-007–REM-010 | Versioning, migration, reliability and integration | Use corrected production paths; write fault/regression tests early. |
| REM-011–REM-016 | Source, build/fidelity, AI and interactive evidence | Independent portions proceed while external/manual evidence is pending. |
| REM-017–REM-019 | Full-scale, documentation and release qualification | Gather candidate measurements/artifacts after the relevant implementation stabilizes. |
| REM-020 | Final closure | Reconcile all rows, six defects and current product/release gates; keep unmet gates open. |

**Immediate correctness and trust fixes**

- [x] **REM-001 — Preserve saved images during old-pack cleanup (F01).** Requirement: [R-001](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-001). Original: UX-004, STORE-002, UPD-004, ARCH-001. No migration prerequisite for the immediate protective fix.
  - [x] **REM-001.1** Commit a public-API regression: create a saved-only library, save/read an image, query old-pack presence, run `remove_legacy_packs`, reopen and read the same bytes. Record baseline false legacy detection and missing-image failure.
  - [x] **REM-001.2** Correct legacy detection and cleanup ownership so live saved directories/bytes are preserved; fail safely on unknown/corrupt ownership metadata.
  - [x] **REM-001.3** Coordinate cleanup with concurrent save/removal/migration and preserve shared images across old packs and multiple saves.
  - [x] **REM-001.4** Exercise interruption/retry and mixed libraries through desktop/Android-facing calls; verify credits, saved records and personal state remain intact while actual old-only bytes can be reclaimed.
  - **Accept:** all saved-only/mixed/shared/race cases preserve readable offline content after cleanup and restart; no saved-only library advertises its live bytes as old packs.
  - **Progress (2026-12-14):** REM-001.1 and REM-001.2 qualified at `89981128ea2390825bf61a7a720646ba8cef4cae`; REM-001.3 and REM-001.4 at `5cd48f44aa73e131f468673c729efeee1afd9724` (test-only), each with exact-head CI ([evidence](REM_001_SAVED_IMAGE_CLEANUP_2026-12-14.md)). All children qualified; parent left for the owner.

- [x] **REM-002 — Connect normal builds to supported v2 artifacts (F02).** Requirement: [R-002](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-002). Original: PACK-004, PACK-006, PUI-004, UPD-003, MOBPACK-002, REL-001/003. Coordinate family/version metadata with REM-004/007.
  - [x] **REM-002.1** Add the failing Workspace/BuildJob output → public current importer regression. Record that normal baseline output is FWPACK01 and rejected; do not patch only the test with an extra conversion.
  - [x] **REM-002.2** Implement the shared production build/conversion completion service yielding verified v2 article packs and their required image-volume set.
  - [x] **REM-002.3** Update job manifests/receipts, success/installability, resume/cancel, measured output sizes and artifact reopening for the complete set.
  - [x] **REM-002.4** Wire GUI Inspect/Install/Export and CLI inspect/verify/export/signing to the supported outputs; export dependencies through an ordinary supported import flow without terminal conversion.
  - [x] **REM-002.5** Compare equivalent GUI-service/CLI outputs, install them through public desktop/Android APIs, restart and search/render offline. Include multi-output, missing/corrupt volume and incomplete-job cases. Qualified in `REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22.md` (exact-head CI `55d4dcf8` with the Windows/macOS desktop run; A54 multi-pack set 2026-12-22).
  - **Accept:** a newly built/exported custom artifact set installs and reads in both current apps with truthful trust, dependencies and completion state; the production journey includes every transformation the test uses.
  - Progress (2026-12-14): .1–.4 done at `325513b0` with exact-head CI ([evidence](REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md)). .5 has CLI/job byte equivalence, library install/restart/search/render, missing/corrupt-volume and incomplete-job cases; open for desktop-command and Android device install of an exported set, and a multi-article-pack build.
  - Done 2026-12-23: ticked by the owner; all five sub-items (.1–.5) are qualified with exact-head CI.

- [x] **REM-003 — Reevaluate installed publisher trust (F03).** Requirement: [R-003](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-003). Original: TRUST-001/002, SEC-001, MOBPACK-001, REL-003.
  - [x] **REM-003.1** Add the install → close → revoke/unpin → reopen/list regression with a throwaway key; record baseline stale Verified publisher result.
  - [x] **REM-003.2** Authenticate installed header/identity and apply current key/publisher/validity/signature policy; make cached decisions depend on pack and key-policy identity.
  - [x] **REM-003.3** Carry failed/unknown trust through DTOs, validation and every library/detail/update surface; full-file validation evaluates origin as well as object digests.
      - Done 2026-12-20: the apps' failed-pack wording and the Android storage-move rule now run on device (`FailedPackUiTest`, `e5d3284b`, exact-head CI 4/4; A54 3/3). See the [evidence](REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14.md#update-2026-12-20-rem-0033-device-coverage).
  - [x] **REM-003.4** Test validity changes, publisher mismatch, changed signatures/header, multiple signatures and valid rotation. Preserve files and document retained-content reading policy without silently downgrading official failures to custom.
  - **Accept:** revoked/unpinned/invalid installed data cannot appear publisher-verified or authorize an official update; legitimate rotation works and all surfaces agree.
  - Progress (2026-12-14): .1, .2, .4 done at `886e4729` with exact-head CI ([evidence](REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14.md)); reading policy (owner): failed packs are kept but not read until they verify again. .3 is done through the shared DTOs, update selection and full validation; it stays open for instrumented or device coverage of the apps' failed-pack wording and the Android storage-move rule.

- [x] **REM-004 — Protect replacement families and authority (F04).** Requirement: [R-004](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-004). Original: TRUST-003, SEC-001, MOBPACK-002, UPD-002, ARCH-001. Complete current trust-policy integration with REM-003.
  - [x] **REM-004.1** Commit official family version 1 → unsigned custom version 2 collision and excessive-version blocking regressions; record the baseline deletion/blocking result.
  - [x] **REM-004.2** Define/migrate authenticated family identity across project, kind, publisher/trust domain and lineage, preserving existing ambiguous data conservatively.
  - [x] **REM-004.3** Apply the same policy to preflight/version checks, uniqueness, publish, restart recovery, catalog updates, image dependencies and removal protection.
  - [x] **REM-004.4** Bind custom replacement review to exact incoming/installed identities or locally established authority. Treat imported custom definition IDs as claims; generic file/folder consent cannot authorize unrelated deletion.
  - [x] **REM-004.5** Test both official/custom directions, two publishers/custom families, project/kind collisions, rotation, folder imports and interrupted recovery. Retain authorized same-family supersession after durable publication.
      - Done 2026-12-20: two custom builds of one lineage install side by side through the Android folder import on the A54 (`27f46162`, exact-head CI 6/6); the other cases were already covered at library and FFI level. [Evidence](REM_004_REPLACEMENT_AUTHORITY_2026-12-14.md#update-2026-12-20-folder-import-on-a-device-rem-0045).
  - **Accept:** hostile metadata cannot delete or version-block another authority's content; explicitly authorized replacement still works without reviving stale copies.
  - Progress (2026-12-14): .1–.4 done at `874a65f7` with exact-head CI ([evidence](REM_004_REPLACEMENT_AUTHORITY_2026-12-14.md)). Custom replacement is an explicit library API naming exact installed digests; no app screen offers it yet (apps install custom packs side by side). .5 open for coverage through the Android folder import itself.

**Recovery, versioning and storage convergence**

- [x] **REM-005 — Restore missing packs and image volumes (F05).** Requirement: [R-005](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-005). Original: STORE-001 recovery, MOBPACK-001/002, UPD-002, ARCH-001. Shares REM-004 identity policy.
  - [x] **REM-005.1** Commit install → remove file → reopen → reimport regressions for article packs and in-use image volumes; include header-only folder preflight.
  - [x] **REM-005.2** Distinguish ready, missing, staging and damaged states in skip/version checks; permit same-digest verified restoration without weakening newer usable-version policy.
  - [x] **REM-005.3** Restore file/index/ownership state atomically through file, stream, folder and official-download paths; expose an actionable recovery message.
  - [x] **REM-005.4** Test corrupt/wrongly signed/truncated/quota-limited restoration, cancellation, restart and repeated successful import; retain unrelated content and missing diagnostics on failure.
  - **Accept:** missing required content can be recovered from its valid copy without deleting dependent packs; restored data is verified, indexed and readable after restart.
  - Progress (2026-12-14): .1, .2 done at `7c77948a` with exact-head CI ([evidence](REM_005_PACK_RESTORATION_2026-12-14.md)). .3 done through library/FFI (file, stream, download; folder import via the same preflight and install), open for instrumented/device coverage of the condition messages and folder import. .4 open for the untested disk-full case.
  - Progress (2026-12-15): .3, .4 done at `274d7403` with exact-head CI ([evidence](REM_005_RESTORATION_UI_AND_DISK_FULL_2026-12-15.md)): the A54 folder import and the desktop show the missing-file message, restore by re-importing the folder or file and omit the unchecked trust badge for missing packs; a filesystem disk-full run fails the copy safely, keeps the other files intact and restores byte-identically once space is freed.

- [x] **REM-006 — Detect and rebuild lost v2 search (F06).** Requirement: [R-006](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-006). Original: STORE-004, STORE-003, ARCH-001, QA-003.
  - [x] **REM-006.1** Commit a current Library regression proving search works before controlled FTS loss and becomes silently empty on baseline reopen while article reads survive.
  - [x] **REM-006.2** Validate current FTS schema/generation/coverage and distinguish an empty library from missing/stale/corrupt search state.
  - [x] **REM-006.3** Implement bounded, cancellable, no-network reconstruction from verified winning canonical frames with correct title/redirect/Unicode tokenization and atomic publication.
  - [x] **REM-006.4** Expose shared repair/progress/error state through appropriate desktop/Android diagnostics or repair controls; never silently certify incomplete coverage.
  - [x] **REM-006.5** Test lost/incompatible/stale/corrupt index, overlapping packs, CJK, redirects, cancel, ENOSPC and interrupted rebuild; corrupt canonical frames are explicit and user data is preserved.
  - **Accept:** verified local content can regain equivalent current search results without a download, data reset or retired-store repair helper.
  - Progress (2026-12-14): .1–.3 done at `9e5695d8` with exact-head CI ([evidence](REM_006_SEARCH_INDEX_REBUILD_2026-12-14.md)). .4 implemented in both apps (state, reason, rebuild, Android progress/cancel, desktop deep check), open for instrumented/device coverage. .5 covers lost, incompatible, stale, incomplete, dangling and corrupt indexes, overlapping packs, CJK, redirects, cancel, interrupted rebuild and unreadable frames; open for disk-full. Open-time cost to be measured on the A54.
  - Progress (2026-12-15): .4, .5 done at `274d7403` with exact-head CI ([evidence](REM_006_SEARCH_REPAIR_UI_2026-12-15.md)): the A54 instrumented run and the desktop show the repair notice, progress and cancel (desktop gains both), and a refused reader search now shows the notice instead of nothing; `a_disk_full_rebuild_preserves_the_published_search_and_articles` covers ENOSPC. Open-time cost still to be measured on the A54.

- [x] **REM-007 — Qualify converter/rebuild identity across generations.** Requirement: [R-007](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-007). Original: UPD-003, PACK-005/006, ARCH-001. Depends for final qualification on REM-002/004; static review follow-up, not a seventh proven defect.
  - Parent ticked 2026-12-22 by owner decision 18e. Exporting the production publisher key into a release remains the owner's step (REM-019.5).
  - [x] **REM-007.1** Reproduce or disprove the hardcoded converter-version concern using two pinned source generations and the public current installer; record exact supported workflow and outcome.
  - [x] **REM-007.2** Implement/document stable family partitions and durable monotonic versions for changed output; keep unchanged retries deterministic/idempotent.
  - [x] **REM-007.3** Make registry/output publication recoverable after failure; retain valid dependencies on reused image volumes and preserve conversion bytes/credits.
  - [x] **REM-007.4** Export/install a second-generation official update and explicitly approved custom rebuild; test changed images, key rotation, interrupted publication and registry reopen.
  - **Accept:** supported repeated builds cannot strand changed content at a conflicting family/version, re-download solely for format conversion, or introduce unauthorized replacement.
  - Progress (2026-12-17): .1 done at `7ac518ba` ([evidence](REM_007_1_GENERATION_IDENTITY_2026-12-17.md)): reproduced — two real pinned 2026-11-01 selections and a representative 20261101/20261201 pair both convert to the same family at version 1; the official changed generation is refused `Superseded` ("a newer version (1) of this pack is installed") and stranded, custom changed generations install beside the first with the served copy decided by digest order; unchanged retries stay idempotent and reconversion is byte-identical. .2 done at `e2e149bd` ([evidence](REM_007_2_MONOTONIC_VERSIONING_2026-12-17.md)): the registry now records per-subject versions and content hashes; changed content publishes one version above the last and an unchanged retry reuses the version and bytes, with `--registry`/`registry_dir` carrying it across fresh output directories; the permanent regression test inverts the .1 official-variant assertions (version 1 → unchanged retry identical → changed content version 2 installs as an update and retires version 1) and a real-source CLI run shows v1 → v1 → v2. .3 done at `a72ccaee` ([evidence](REM_007_3_RECOVERABLE_PUBLICATION_2026-12-17.md)): the registry is saved as each image volume publishes and `publish()` keeps an existing pack only when it is byte-for-byte what the conversion would publish, refusing one that differs, so re-running the same conversion into the same directory resumes it and converges to the uninterrupted run's bytes; regression tests cover resume-after-interruption, refusal-on-difference, and a reused image volume's dependency staying resolvable with attribution preserved, and a real-source CLI run shows retry-resumes / interrupted-run-converges-byte-identically / differing-pack-refused. .4 done at `b3993453` ([evidence](REM_007_4_CAPSTONE_GENERATION_QUALIFICATION_2026-12-17.md)): two capstone tests through the production `convert` entrypoint and the public `Library` qualify the full export→install loop across generations. The official path: a second generation with changed article and image content versions the subject up, installs as an authorized update across a publisher key rotation (the rotated key verifies it and retires version 1), survives a reconstructed interrupted publication (the resume re-versions and converges to the uninterrupted registry), stays resolvable and trusted across library/registry reopens, and an unchanged retry is byte-identical and recognized as already installed — no re-download. The custom path: a rebuild versions up under the carried registry but replaces nothing by itself; only an explicitly approved `install_replacing` retires the exact installed generations it names, a declined approval installs nothing, and neither an official bystander nor another definition's family is touched. Official-path signing uses the throwaway `[7; 32]` test key and matching keyring; the production-publisher-key export/install remains an owner-gated step over this same qualified code path.

- [ ] **REM-008 — Finish saved-state migration, dedup and debt removal.** Requirement: [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008). Original: STORE-002, UX-004, UPD-004, ARCH-001. Depends on REM-001; coordinate REM-004/005.
  - [x] **REM-008.1** Record the remaining ADR 0012 saved-record/user-image schema, ownership and compatibility design, including saves sharing image-volume content.
  - [x] **REM-008.2** Implement bounded restartable in-place migration with dual reading until new bytes/records are verified and durable; preserve saved revision/time, credits and anchors.
  - [x] **REM-008.3** Implement explicit pack/save/cache/pin ownership and dedup semantics, safe release/GC and protected saved-byte materialization before a needed volume disappears.
  - [x] **REM-008.4** Qualify old/new mixed libraries, overlap removals in both orders, migration kill/disk-full/card removal and a subsequent library move/reopen offline. Qualified in `REM_008_4_MIXED_LIBRARIES_2026-12-22.md` (exact-head CI `232723a2`; A54 migration and mixed-library run 2026-12-22; card removal skipped by owner decision).
  - [ ] **REM-008.5** Inventory callers and retire superseded media/per-snapshot/active-pack/stamp code and file-scan paths only after their supported replacements and save migration are qualified; retain required conversion utilities.
  - **Accept:** no explicitly saved data is lost or re-downloaded by migration/removal; indexed ownership/lookup works at declared scale and removed debt has an evidence-backed replacement.
  - Progress (2026-12-18): .1–.3 done at `13550643` (CI on `f4c01cc2`; [design](REM_008_SAVED_STORE_DESIGN_2026-12-18.md), [evidence](REM_008_SAVED_STORE_MIGRATION_2026-12-18.md)): owner chose to keep saves in the library (ADR 0012 §4 amended); indexed store, owned and de-duplicated bytes, bounded restartable migration with dual reading. .4: database-full during a save and a migration batch shown safe at `5c529bbf` (CI on `afdae16c`); still open for file-write ENOSPC, card removal, per-step kill and device runs. .5: [caller inventory](REM_008_5_CALLER_INVENTORY_2026-12-18.md); dead preflight modules removed at `7464381a`; the AI eval example reads through `Library` at `afdae16c`; the rest gated on .4 (and the `media-maintenance` CLI on the owner).

- [ ] **REM-009 — Exercise v2 crash, disk and device recovery.** Requirement: [R-009](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-009). Original: STORE-003, TRUST-003, UPD-002/004, MOBPACK-004, ARCH-001, QA-003. Begin harness work early; qualify after relevant REM-001–008 fixes.
  - [x] **REM-009.1** Add current-Library process-kill boundaries covering install, publish/supersede, restore, saved migration/cleanup and FTS repair; distinguish these from retired harnesses.
  - [x] **REM-009.2** Inject ENOSPC, short writes, sync/rename/commit failures and corrupt bytes, checking old usable data, committed personal state, staging visibility and owned/unowned residue.
  - [x] **REM-009.3** Verify stream/document-provider loss and persisted folder-import recovery after WorkManager/process/system interruption; an unavailable tree/card cannot silently complete an owed import. Qualified in `REM_009_3_INTERRUPTED_IMPORTS_2026-12-22.md` (exact-head CI `23318514`; A54 checks; card removal skipped by owner decision).
  - [x] **REM-009.4** Exercise internal/exFAT library moves before/after location switch, hash verification, holder reopen, absent/remounted card and resumed cleanup without repeating unauthorized replacement. Ticked by the owner 2026-12-23: qualified in `REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md` (A54 killed and full moves both ways; emulator recovery tests; card-out host tests, exact-head CI on `c16f3bd3`; card removal on the device skipped by owner decision).
  - [ ] **REM-009.5** Run relevant Linux/Windows/macOS and Android negative/failure coverage; separately record actual power-loss qualification or the explicit accepted scope decision where that criterion remains required.
      - 2026-12-24: process-kill sweep over the new write path and schema 8 (`67bf81ee`, `7ecaee18`; `REM_009_5_CRASH_RECOVERY_NEW_WRITE_PATH_2026-12-24.md`; exact-head CI passed): about 3,500 synthetic timed kills, kills at named steps and during recovery, log cuts, and 192 kills on real signed packs found no crash-safety defect. The ranking-totals fix (`729c8055`) added 3,600 more and makes the sweep require correct ranking totals after every kill. Not proven: real power loss (a missing sync passes every kill test), exFAT and SD cards, Android process death during a real import.
  - **Accept:** every named boundary has a reproducible recovery outcome for current code; no partial pack appears ready and no unrelated content/committed state is damaged.
  - Progress (2026-12-18): .1 done at `4579c996` with exact-head CI ([evidence](REM_009_1_LIBRARY_KILL_HARNESS_2026-12-18.md)): SIGKILL harness for install/remove, official supersede, named custom replacement, restore, save/remove, saved migration and search rebuild; no defect found. Process death only, not power loss.

- [x] **REM-010 — Gate the actual producer/importer product contract.** Requirement: [R-010](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-010). Original: PACK-004, MOBPACK-002/003, QA-003, REL-001/003. Depends for complete qualification on fixes and REM-009.
  - [x] **REM-010.1** Commit all six defect regressions to appropriate test targets and CI with baseline failure/corrected behavior evidence.
  - [x] **REM-010.2** Route end-to-end tests through production build/job/export and public importer/dependency paths; separate tests specifically for legacy conversion instead of hiding conversion in ordinary product tests.
      - Done 2026-12-20: the offline matrix finishes its packs with the production `build_output::complete` (`fa673bc0`, exact-head CI 5/5); the remaining direct conversions test conversion itself or are the official series path. [Evidence](REM_010_TEST_PATHS_AND_GATE_2026-12-20.md).
  - [x] **REM-010.3** Extend the current offline matrix for listed article classes, exact revisions, images/math/refs/credits, overlap, saved content, bad format/corruption, interruption, missing targets and network-off behavior.
      - Progress 2026-12-20: exact revisions, footnotes, image credits, an image volume arriving after its article pack, and two packs holding one article are in the matrix (`fec167ea`, exact-head CI 5/5). Done 2026-12-20: a cut volume download with the library reopened as after a kill is in the matrix (`32457ee4`, exact-head CI 5/5). [Evidence](REM_010_TEST_PATHS_AND_GATE_2026-12-20.md#rem-0103-the-matrix-covers-every-listed-case).
  - [x] **REM-010.4** Retain current platform DTO/contract and hostile-input checks; provenance-track new fixtures and declare model-backed integration prerequisites separately from synthetic unit regressions.
      - Done 2026-12-20: retained binding, contract, hostile-input and provenance checks, and the model-backed tests with their prerequisites, are listed with where CI runs them. [Evidence](REM_010_TEST_PATHS_AND_GATE_2026-12-20.md#rem-0104-retained-checks-and-declared-prerequisites).
  - [x] **REM-010.5** Demonstrate a deliberate current-path failure is detected by the gate, then record corrected exact-head Rust/platform/Android CI and artifact receipts.
      - Done 2026-12-20: a deliberate build-output break (probe branch `d5dacec0`, since deleted) failed 7 tests locally and the Rust workspace CI run 50684027661; the corrected current-path head `fa673bc0` passed 5/5. [Evidence](REM_010_TEST_PATHS_AND_GATE_2026-12-20.md#rem-0105-a-deliberate-current-path-failure-is-caught).
  - **Accept:** tests fail if real supported output cannot be installed/read/maintained through the apps; no test-only step substitutes for production integration.

**Source, content and experience gaps**

- [ ] **REM-011 — Qualify source joins and complete the source regression suite.** Requirement: [R-011](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-011). Original: SRC-002/005, PACK-002. Public-dump work is independent of unavailable Enterprise access.
  - [ ] **REM-011.1** Record per-adapter authority/completeness guarantees and actual independent official generation/member/checksum/revision evidence; label caller-supplied consistency separately.
  - [x] **REM-011.2** Complete duplicate/deleted/recreated/redirect/title/category-cycle/schema-drift negative cases, timestamp/calendar/project checks and LF-only diagnostic boundaries.
  - [ ] **REM-011.3** Complete deterministic math/infobox/figure/table/reference/non-English fixtures and topic receipts tied to exact source/definition hashes and provenance sidecars.
  - [ ] **REM-011.4** Qualify real complete Enterprise joins when lawful access/evidence exists; otherwise leave that specific criterion open while qualifying the public alternative without a mandatory paid dependency.
  - **Accept:** each claimed source guarantee has suitable independent evidence and actionable drift failures; incomplete/ambiguous imports cannot publish as complete snapshots.
  - Progress (2026-12-18): .2 tests and one fix at `124f58d7` with exact-head CI on `4579c996` ([evidence](REM_011_2_NEGATIVE_CASES_2026-12-18.md)): the pinned-deletion feed accepted a CR inside a record (baseline failure recorded), now rejected. .2 stays open on three owner questions: same-title different page IDs, LF-only Enterprise live records, self-redirects.
  - Progress (2026-12-22): .4 stays open by its own terms: the project has no lawful Wikimedia Enterprise access, so a real complete Enterprise join cannot be qualified (not waived, not claimed). The public alternative carries no paid dependency: every v0.1 pack is built from the public enwiki 2026-11-01 dump and Action API renders (REM-013.1, REM-013.4, REM-002.5), and no CLI command or app path feeds Enterprise data (ADR 0004 note of 2026-12-22, REM-018.1). Enterprise code is covered by synthetic fixtures only (`PACK_002_TYPED_ENTERPRISE_GRAPH_VALIDATION_2026-10-23.md`, `SRC_002_ENTERPRISE_BATCH_PUBLICATION_IDENTITY_2026-10-27.md`).

- [ ] **REM-012 — Bring source discovery/download into the desktop.** Requirement: [R-012](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-012). Original: PUI-001 and source-manager SPEC gap. Reuses the public acquisition scope of REM-011, without depending on Enterprise completion.
  - [ ] **REM-012.1** Expose completed source generations/projects/formats/exact sizes and verification status through the shared service and Source Data screen.
  - [ ] **REM-012.2** Add in-app download/resume/cancel and local-file verification/import, with durable staging/progress/errors and mirror-authority rules matching the CLI.
  - [ ] **REM-012.3** Exercise clean discovery → interrupted transfer → resume → verified source → builder selection without terminal/browser assembly.
  - [ ] **REM-012.4** Test incomplete generations, wrong checksums, offline/network/quota failure and prior-content preservation; observe the current GUI workflow.
  - **Accept:** the desktop itself performs the source-manager journey with measured metadata and safe failure handling.

- [x] **REM-013 — Finish science selection/build and cache policy.** Requirement: [R-013](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-013). Original: PACK-005/006, ARCH-001. Coordinate supported artifacts/versioning with REM-002/007 and source evidence with REM-011.
  - [x] **REM-013.1** Preserve/rebuild the three validated initial topics and finish remaining owner-selected core-science subjects, recording source pins, coverage/fan-out and page-ID manifests. Ticked by the owner 2026-12-23: qualified in `REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md` and `REM_013_1_SERIES_RECORDS_2026-12-23.md` (all six subjects; per-member pins, coverage, page-ID digests, notice receipts for all 524 members and full selection-table digests in `data/science-series/enwiki-20261101/`; exact-head CI on `b73df356` and `d2bf163e`: Rust workspace 51521061469 and 51524575307, Platform shells 51521061628 and 51524575354). Recorded losses the owner accepted: physics's image notices, and earlier-run image notices of 22 resumed members.
  - [x] **REM-013.2** Add the specific recreated-page/revision-mismatch and empty-render article cases; implement accepted omit-with-notice behavior while retaining failure on systemic provenance/integrity errors.
  - [x] **REM-013.3** Record and implement completed-job image-cache cleanup policy, preserving retries/resume and shared registry/dependency bytes; measure reclaimed space. Done 2026-12-21 ([evidence](REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21.md)): a job's private `images/` is removed only after it succeeded, its packs verify and it was exported, `job clean` was run, or `convert-v2` consumed it as a series input and verified its output; failed, cancelled and running jobs, keep-marked jobs, packs, registries and hard-linked bytes are kept; crash-safe and repeatable. Real job `enwiki-chemistry-71`: 11,827,797 bytes from 522 files reclaimed (39 % of the job folder). Exact-head CI `971e4cb5` (desktop message) and `0ae81539` (convert-v2), all workflows passed.
  - [x] **REM-013.4** Rebuild/restart representative series jobs and compare selection/output/notice receipts; validate cancel/resume and v2 byte/space reports. Ticked by the owner 2026-12-23: qualified in `REM_013_4_REBUILD_AND_RESUME_2026-12-20.md` (rebuild comparison, cancel, kill and resume, lost-notice and installed-size fixes, exact-head CI on `52d3277b`, `1376d638`, `232723a2`; per-series-member notice receipts remain REM-013.1).
  - **Accept:** the declared science set is reproducible and builds into supported artifacts; individual permitted omissions are explicit and cache cleanup does not destroy recoverable work.
  - Ticked by the owner 2026-12-23: every child ticked (REM-013.1–.4) with exact-head CI recorded in their evidence docs.

- [x] **REM-014 — Make offline completeness and credits truthful.** Requirement: [R-014](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-014). Original: PACK-003, UX-004, MOBPACK-003; preserve SEC-002. Coordinate REM-001/002/008.
  - [x] **REM-014.1** Separate installed-text, missing-volume, approved-omission and origin-trust states in shared status DTOs and both apps; provide named missing dependency/repair actions.
    - Progress 2026-12-18: implemented in the store, the FFI and both apps, with CI passing on every commit ([evidence](REM_014_1_AVAILABILITY_STATES_2026-12-18.md)). Left open until both apps' screens are seen running.
    - Done 2026-12-20: both apps' screens seen running.
      - Desktop: missing-volume row and repair action, figure notes, banner, omissions line, and the import resolving the state.
      - A54, release and `.remtest` builds: the same states, with "Manage image volumes".
      - The check found an open article staying stale when its volume arrived (REM-014.4). It is fixed in both apps: Android `f2f86a14`, desktop `cbc9fc22`.
      - Exact-head CI `f2f86a14` (4/4). [A54 evidence](REM_014_A54_SCREENS_AND_LATE_VOLUMES_2026-12-20.md).
  - [x] **REM-014.2** Record accepted image-omission categories/reasons and reconcile literal PACK-003/spec wording without silently broadening exceptions to any missing asset.
    - Done 2026-12-18: five closed categories recorded per image in the article, shown in both apps apart from missing images; spec and PACK-003 reconciled. Exact-head CI `c25fe03f` (9/9) and `d0327dba` (5/5). [Evidence](REM_014_2_OMISSION_RECORDING_2026-12-18.md).
  - [x] **REM-014.3** Verify representative current science/math visuals, SVG/MathML/resources, diagram zoom/labels, captions/references and source/creator/licence/derivative credits through build/conversion/export/save/migration. Ticked by the owner 2026-12-23: qualified in `REM_014_3_CREDITS_AND_FIXTURES_2026-12-22.md` and `REM_014_3_VISUALS_EVIDENCE_2026-12-20.md` (real fixtures and credits through build, conversion, install, save and migration, exact-head CI on `ab892df9`; formula font and drawn maps done earlier). Not recorded: diagram and formula appearance by eye and pinch zoom on the A54; Android image zoom tested on the emulator only.
  - [x] **REM-014.4** Test missing volumes arriving later, explicitly omitted assets, shared-save cleanup and network-off resource handling; A/V keeps local previews and follows explicit connected playback policy.
      - Done 2026-12-20: `docs/REM_014_4_AVAILABILITY_TESTS_EVIDENCE_2026-12-20.md`. Fixes `b6722f31` and `041ad82f` (A54 figure-note check); desktop A/V policy decided by the owner (D-AV). Exact-head CI: `041ad82f` 3/3, `b6722f31` 5/5, `e70c9545` 5/5, `d1a1da8e` 5/5.
  - **Accept:** offline claims match actual available resources and accepted exceptions; current artifact sets remain legible/attributed offline without hidden requests.
  - Done 2026-12-23: ticked by the owner; all four sub-items (.1–.4) are ticked with their evidence.

- [ ] **REM-015 — Finish reviewed AI quality and live failure/privacy evidence.** Requirement: [R-015](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-015). Original: RAG-003, AI-003, LOCAL-003; preserve AI-004/005 and SEC-003.
  - [ ] **REM-015.1** Complete the existing sampled human answer review with authentic marks and exact corpus/model/prompt/settings/evidence receipts; measure answer support and citation precision separately from retrieval and ID validity.
  - [ ] **REM-015.2** Confirm justified thresholds, expose failed metrics, fix demonstrated quality failures and rerun the same current-pipeline factual/explanation/multi-section/selection/ambiguous/no-answer evaluation.
  - [ ] **REM-015.3** Qualify missing/changed model, OOM, throttling, timeout/cancel and reader survival on the supported device; retain the accepted battery deferral and derived-vector policy.
  - [ ] **REM-015.4** Complete authorized live OpenAI/Anthropic and OS secure-store roundtrips without logging/exporting secrets; missing credentials leave only that acceptance open.
  - [ ] **REM-015.5** Verify current consent previews, locality, no hosted fallback/telemetry, draft rejection, saved history and exact citation actions; record scoped live traffic evidence.
  - **Accept:** reproducible real review scores, current provider/storage evidence and reader-preserving failures support the claimed AI behavior; human marks or live success are never inferred from synthetic tests.

- [ ] **REM-016 — Observe current UI/accessibility and correct policy copy.** Requirement: [R-016](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-016). Original: PUI-002/004, STATE-003, MOB-003, QA-001. Observe corrected REM-002/006/012/014 surfaces as they land.
  - [x] **REM-016.1** Exercise related-article rules, reviewed counts, save/edit/reopen, warnings, build completion/install/export and platform-appropriate Settings in the running desktop app.
  - [x] **REM-016.2** Correct stale development/Settings descriptions, especially desktop A/V and reader-offline versus explicit AI requests; preserve disclosed endpoint/context policies.
  - [ ] **REM-016.3** Check keyboard/focus, labels, contrast, motion, themes/widths/large text, Android rotation/dynamic color/touch and the same page/tab/scroll/chat on Settings return.
  - [ ] **REM-016.4** Complete live TalkBack and remaining supported desktop assistive-technology checks on candidate artifacts with human observation; retain explicit owner-accepted reader limitations.
  - [x] **REM-016.5** Record current screenshots/steps and selected-text → chat → citation → exact highlight, including offline image zoom and restart behavior.
  - **Accept:** current supported interfaces and explanations agree with behavior; required interactive/accessibility evidence is present rather than substituted with static checks.
  - Progress (2026-12-18): .2 done at `ddf23515` with exact-head CI ([evidence](REM_016_2_SETTINGS_COPY_2026-12-18.md)): desktop A/V privacy text, README and DEVELOPMENT corrected against the code.

**Scale, documentation and release qualification**

- [ ] **REM-017 — Set and meet measured full-library budgets.** Requirement: [R-017](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-017). Original: ARCH-001, QA-002, MOBPACK-004. Complete REM-008/009/010/013 as relevant to the dataset and lifecycle being measured.
  - [x] **REM-017.1** Retain/replay the synthetic 500-pack/100,000-image scale probe and inspect query plans/regressions for install, global ranking, lookup/list/start and ownership operations.
  - [ ] **REM-017.2** Assemble the complete declared v2 science library with exact counts/bytes/digests; measure install, cold searchable start, cold/warm search p50/p95, article/image open and pack listing on A54/exFAT and internal storage.
  - [ ] **REM-017.3** Profile the observed slow warm-search path and scale costs; measure GC/migration, library moves, update/build time, memory/disk, scrolling and current inference/thermal behavior, including journal/storage comparisons left open by ADR 0012.
  - [ ] **REM-017.4** Add release-APK and desktop app-startup measurements and practical continuing device/host CI checks. Record hardware, OS, storage, build mode, dataset and method for every result.
      - Unticked 2026-12-22 by owner decision 18d: it had been ticked in `54d22c1b` (a docs commit about other work) while its evidence doc (`REM_017_4_STARTUP_MEASUREMENTS_2026-12-21.md`) said it stays open. Tick again once each OS's installed package has been timed with the release-candidate method and that doc says done.
  - [ ] **REM-017.5** Have the owner set/accept budgets from those measurements, fix overruns and rerun reproducibly; distinguish synthetic/host thresholds from real phone acceptance.
  - **Accept:** the full declared library meets recorded supported-hardware budgets; small fixtures or the earlier 40-pack run are not extrapolated into full-scale qualification.
  - Progress (2026-12-18): .1 done at `48418577` with exact-head CI ([evidence](REM_017_1_SCALE_REPLAY_2026-12-18.md)): full 500-pack/100,000-image replay plus 10,000 saves; every per-request query is an index search. Open-time growth found (REM-003 header re-verification and REM-006 coverage count); the count is skipped for unchanged libraries at `b6ed0b5f`. `saved_titles_matching` is not index-driven (26 ms at 10,000 saves).

- [ ] **REM-018 — Reconcile current docs, debt and completion claims.** Requirement: [R-018](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-018). Original: checklist operating rules, STATE-003, REL-003, ARCH-001. Work continuously; finalize against implemented evidence.
  - [x] **REM-018.1** Reconcile accepted ADR 0012 implementation/supersession, visual exceptions, signing/catalog/current CLI/build/reader semantics, development prerequisites and stale code/module overview claims.
  - [x] **REM-018.2** Record all governing normative requirements and their current evidence, including STORE-004, TRUST-001/002, PACK-003 and settings capability/copy claims.
  - [ ] **REM-018.3** Deliberately reconcile relevant canonical parent/child statuses on exact-head evidence; retain historical failures, dates and owner decisions and avoid promoting partial work to product acceptance.
  - [ ] **REM-018.4** Preserve durable receipts, commands/results, dataset/artifact digests and the relationship between tested implementation and any documentation-only qualification commit; identify unavailable historical artifacts.
  - **Accept:** documentation describes current supported behavior accurately, every review gap is traceable and no affected completion claim rests solely on old green CI or an expired temporary artifact.
  - Progress (2026-12-18): .1 reconciliation at `8176a424` with exact-head CI on `4579c996` ([evidence](REM_018_1_DOC_RECONCILIATION_2026-12-18.md)). .1 stays open: ADRs 0004/0005 and the Python staging sections are not yet audited, CLAUDE.md's curl line and the `wiki-pack --help` footer and crate doc comments are flagged for the owner.

- [ ] **REM-019 — Qualify current packages, distribution and custody.** Requirement: [R-019](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-019). Original: UPD-001/004, REL-001/002; current distribution/updates depend on relevant fixes and acceptance above. Prepare independent artifacts early.
  - [ ] **REM-019.1** Build/check exact-candidate self-contained desktop packages and signed release Android APK, bundled models/assets, stable paths, format diagnostics and update preservation of current packs/saves/personal state.
  - [ ] **REM-019.2** Run clean desktop import/build/export/AI/Settings/back beyond launch on supported OSes and current real-device UniFFI/WebView/airplane-mode images/math/search/citations/local-model/A/V acceptance.
  - [ ] **REM-019.3** Prepare/verify authoritative v2 official pack(s), all image volumes and signed catalog with measured sizes, exact digests and monotonic sequence; test transfer, resume, connectivity and failed-update preservation through current clients.
  - [ ] **REM-019.4** Complete actual article/media/open-source licence/branding review and existing publisher-key custody/rotation/backup and APK signing-key backup gates; evidence contains no secrets.
  - [ ] **REM-019.5** Prepare concrete release artifacts/checksums and obtain existing required owner publication authorization only when reviewable. After authorized publication, verify clean desktop/Android discovery, signatures, dependencies, offline restart and current trust/update policy from the published bytes.
  - **Accept:** current artifacts and their platform/device evidence satisfy the declared release scope; published distribution acceptance remains open until the authorized real publication is independently verified. Local package readiness does not imply publication.

- [ ] **REM-020 — Requalify and reconcile complete remediation.** Requirement: [R-020](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-020). Original: REL-003 and all affected canonical items. Final gate after the applicable REM-001–019 criteria.
  - [x] **REM-020.1** Verify every coverage-register row and converter follow-up has its exact implementation/evidence disposition; all six reproduced defects have passing committed regressions.
      - Done 2026-12-20: the six defect regressions were rechecked at `32457ee4`, and every coverage-register row has a disposition (`67074dbb`, exact-head CI 2/2). [Evidence](REM_020_1_COVERAGE_DISPOSITIONS_2026-12-20.md).
  - [ ] **REM-020.2** Run the normal desktop source → definition/rebuild → build/review/export → desktop/Android install → offline read/search/assets/citations/model journey, with separate official trust/revocation/update acceptance.
  - [ ] **REM-020.3** Exercise saved preservation, cleanup, missing restoration, FTS repair, library move, failed update, explicit A/V connectivity and Settings return in the same candidate workflow.
  - [ ] **REM-020.4** Run required exact-head repository/platform checks, re-read actual CI outcomes, and commit a current qualification/spec reconciliation report with artifacts/devices/limits and any remaining owner gates.
  - [ ] **REM-020.5** Reconcile canonical completion only for genuinely satisfied criteria. Keep this final parent and affected product/release acceptance open while any required defect, implementation or external/manual criterion remains unmet.
  - **Accept:** no reproduced defect remains, the declared current product journey is qualified, and all original review gaps have truthful evidence-backed closure or an explicitly accepted scope change. Open required gates are never represented as completed remediation.

- [ ] **REM-021 — Make pack install, update and removal efficient at full-library scale.** Requirement: [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021). Original: ARCH-001, MOBPACK-004, UPD-002. Coordinate REM-006/009/017; blocks REM-017.2/.5 and the A54 import of the version 2 packs (paused at 20 of 49 on 2026-12-23).
  - [ ] **REM-021.1** Reproduce and attribute the cost: per-pack time, bytes written, syncs and temporary-file use for fresh install, update and removal, on the host and on the A54 test app (exFAT card and internal storage); confirm or refute each cause listed in R-021, including the 14–23 minute stalls.
  - [ ] **REM-021.2** Record the design in an ADR (amending ADR 0012 where it changes): library-wide index with bulk ingest, shipped tokenised term lists, or another measured option; state why per-pack query fan-out is or is not acceptable at about 540 packs.
  - [ ] **REM-021.3** Implement the ingest path: failing regression first (write budget, no on-disk temporary file, no merge during a batch), then the fix; keep per-article verification, crash safety and search repair.
      - 2026-12-24: the Android app no longer merges the search index while a batch of packs installs; one merge runs when the batch ends (`4530e6a4`, exact-head CI passed). The ingest fix itself is in progress.
      - 2026-12-24: landed (`50e6c319`, `REM_021_3_INGEST_WRITE_PATH_2026-12-24.md`; six workflows passed on `ffc69243`). Host: fresh install 479 → 189 MB written, update 584 → 252 MB, search results identical. Box not ticked: owner's call.
  - [ ] **REM-021.4** Compact the schema (integer pack keys, no redundant per-pack secondary indexes, space reclaimed after update and removal) with a migration for existing libraries that keeps packs, saves and state.
      - 2026-12-24: landed as schema 8 (`5eba7bd0`, `REM_021_4_SCHEMA_COMPACTION_2026-12-24.md`; six workflows passed). One-way in-place migration; on the A54 it took 10.2 min for 49 packs with nothing on screen, so an upgrade progress screen is being added before the build goes on the owner's phone. Search format unchanged. Box not ticked.
  - [ ] **REM-021.5** Decide and implement where the Android library database lives relative to the packs (internal storage versus the card), including library move and card transfer.
      - 2026-12-24: design and an off-by-default capability are in (`9bf819d8`, `REM_021_5_DATABASE_LOCATION_2026-12-24.md`): only the search index may live apart from the library database; moving the whole database was rejected (a cleared app or another card would lose saves and recovery would delete the card's packs). **Owner decision 2026-12-24:** leave it switched off; first land the ingest fix (REM-021.3), then measure the A54 with the library on the card and on internal storage, and decide with those numbers. Known costs if enabled: a full index rebuild after a mismatch or a kill between the two files' commits, about 1.5 GB of internal storage, gain unmeasured.
  - [ ] **REM-021.6** Requalify on the A54: finish the 49-pack update, measure a fresh full-library import, cold and warm search, and rerun the power-loss and repair checks; exact-head CI.
      - 2026-12-24: timed in the test app (`7ef9b9b8`, `REM_021_6_A54_INSTALL_TIMING_2026-12-24.md`): card update 3.8 → 0.84 min a pack, fresh 0.81 → 0.69, internal storage about 0.2; no multi-minute stall to 49 packs. The 23 December build fails two version 3 updates with a storage error (cause not investigated). Still open: updates into a full library, a fresh 49-pack import, cold search, power-loss and repair reruns, and the real app's import.
      - 2026-12-24, later: the cause of the 23 December build's two failed updates was not found and did not reproduce on the host (`REM_021_6_V3_UPDATE_STORAGE_ERROR_2026-12-24.md`); a separate defect in the same path is fixed (`8e085b99`: a failed install whose clean-up also failed was reported as installed until restart). Storage failures now carry their cause to the screen and the log (`80c1a04d`, `f20a8ce7`, nine workflows passed; `REM_021_6_STORAGE_ERROR_DETAIL_2026-12-24.md`). Host measurements of the full library (`ce0bd1fd`; `REM_021_6_FULL_LIBRARY_HOST_MEASUREMENTS_2026-12-24.md`) found: the 49th pack of a deferred-merge batch rewrites about 1 GB inside one install (4.9 GB read, 2.6 GB written, a 41 s lock hold); a batch needs about 2.3 GB of temporary space; removal is cheap but the file barely shrinks. A bounded batch merge is in progress and is not yet on master. The 49-pack import on the owner's A54 waits for it.
      - 2026-12-25: the search index is now merged in bounded steps during a batch (`514ea90d`, ADR 0014; `REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md`; six workflows passed on `0126b020`). On the host with the 49 official packs, fresh import and version 2 to 3 update: longest install 47.8 to 16.3 s and 36.3 to 21.7 s; longest wait for the database 38.6 to 1.0 s and 29.0 to 1.2 s; peak database 2.29 to 1.23 GB and 3.33 to 1.98 GB; search answers identical. Costs: total bytes written rose 9% and 22%, and an update still peaks 0.69 GB above its final size. Not measured on the A54.
      - 2026-12-25, on the A54: a fresh import of the 49 official packs onto the SD card in the test app, with bounded merging, took 42.1 min of installs and an 11.5 min final merge (`4f8d1c27`; `REM_021_6_A54_BOUNDED_MERGE_IMPORT_2026-12-25.md`): median install 43 s, longest 137 s, no error and no stall; searches during the import took up to 9.9 s. The final merge ran after the job had reported itself finished; it is now a visible, stoppable and resumed phase of the job (`8bcaa819`, `fdf39d74`, four workflows passed; `REM_021_6_FINAL_MERGE_VISIBLE_2026-12-25.md`), not yet seen on the phone. Not measured on the phone: updating an existing library, a killed app, a nearly full card.
  - **Accept:** install, update and removal cost follows the pack, not the library; the full science library installs and updates within owner-accepted budgets on the A54 with unchanged search results.
  - Found 2026-12-24 ([R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021) has the measurements). Nothing implemented yet.

- [ ] **REM-022 — Make full-library search return the right article at bounded cost.** Requirement: [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022). Original: STORE-004, MOBPACK-002, UX-004, ARCH-001. Coordinate REM-006/017/021.
  - [ ] **REM-022.1** Reproduce in the app on the A54 with a recorded query set (for example DNA, Water, Gravity, Evolution, Cell, Electron) and commit a failing regression at realistic scale: many title matches and a long main article that must come first.
  - [ ] **REM-022.2** Fix title ranking: exact and near-exact titles are found directly and are never cut by the result limit; title matches are not penalised for article length; both apps and the saved-title merge keep one ordering.
      - 2026-12-24: fixed in two steps (`4005ece4`, then `95410839`; `REM_022_2_TITLE_CANDIDATES_2026-12-24.md`; six workflows passed on `ab7ef30d`). On the version 3 library the expected article is first for 54 of 54 queries. Leftovers: saved-article placement in `wiki-ffi`; the order of places 2–10 was tuned and judged on the same queries. Box not ticked.
      - 2026-12-24, later: saved articles are placed by the same rules as pack articles (`c449ef0a`, `d53d5cf9`, six workflows passed; `REM_022_2_SAVED_ARTICLE_PLACEMENT_2026-12-24.md`; a saved article no pack holds has its length estimated). Full-text ranking drifted permanently after updates and removals because FTS5 never reduces its ranking totals on a contentless delete (48 to 60 of 138 result lists differed from a fresh library); fixed in the store, with existing libraries repaired at the next merge call (`729c8055`, `2820d134`, six workflows passed; `REM_022_FTS_RANKING_TOTALS_2026-12-24.md`): 0 of 138 lists differ on the 49 real packs. Not run on the A54.
  - [ ] **REM-022.3** Measure cold and warm search on the A54 (card and internal storage) for the query set plus common-word and phrase queries; attribute reads; decide with measurements whether the index needs a leaner format, with REM-021.4 so the index is rebuilt at most once.
  - [ ] **REM-022.4** Verify offline navigation through redirect titles on the full library; fix or record the gap.
      - 2026-12-24: the converter writes each article's own title, aliases and redirects into the pack's title table (`convert_v2.rs`, `TitleTable`), and link navigation is a `lookup_title` on that table (`wiki-ffi` `android.rs`). The A54 library has 233,145 titles for 233,145 articles, so the dump-built science packs carry no alias or redirect titles: a link or typed title that is a redirect name (for example "Deoxyribonucleic acid") finds nothing offline. How many links this affects is not yet counted; the dump's `redirect` table is on the build card.
      - Counted 2026-12-24 over the 49 version 2 packs (`crates/wiki-store/examples/link_census.rs` for titles and link targets; the dump's `page` and `redirect` tables from the build card for redirects): 51,488,626 internal links to 2,322,277 distinct targets. 57.5% (29,612,329) name a title in the library and work. **13.4% (6,880,674 links, 231,353 distinct redirect names) name a redirect whose target article is in the library, and fail offline.** That is 18.9% of all links to articles the library holds. 3,033,573 of them are the five citation-identifier links ("Doi (identifier)", "PMID (identifier)", "Bibcode (identifier)", "PMC (identifier)", "ArXiv (identifier)"); without those, about 3.85 million links, 11.5%. The rest: 18.8% articles outside the library, 4.1% redirects to articles outside it, 6.1% other namespaces, 0.1% no such page. Fix: add each article's redirect names to its pack's title table (about 231,000 names for the whole library); single-hop redirects only were followed in this count.
      - 2026-12-24: `wiki-pack add-redirect-titles` (`8da2f612`, exact-head CI passed; `REM_022_4_REDIRECT_TITLES_2026-12-24.md`) added 809,181 redirect names to the 49 article packs as version 3; all 6,880,674 previously failing links resolve. **Owner decision 2026-12-24: use version 3.** The packs are on the build card in `series-v3-2026-12-24` (checksums verified there) and the official registry now records version 3 for all six subjects (the version 2 registry is kept as `registry.before-redirects-2026-12-24.json`). Not yet done: installing them on the A54, checking link navigation in the app, and a catalog that lists them (the unpublished sequence 2 catalog lists version 2 and must be rebuilt).
  - [ ] **REM-022.5** Measure whether the single database lock delays article and image reads during a slow search or an install; fix only if measured.
  - **Accept:** on the full science library a query naming an article returns it first, and search meets owner-accepted cold and warm budgets on the A54.
  - Found 2026-12-24 ([R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022) has the measurements). Nothing implemented yet.

**Coverage register — review entries requiring action or evidence**

This register preserves the review's stable entry labels. `L<n>` and `accept-L<n>` refer to line numbers in the canonical TODO at the baseline SHA; they are not promises that line numbers never change. The parent/task ID and requirement text identify the enduring requirement. All 120 unresolved main-ledger entries appear below; the 15 unresolved supplemental entries follow. A mapping is ownership of follow-up, not a completion assertion.

| Original parent | Review entries requiring follow-up | Remediation owners |
| --- | --- | --- |
| SRC-002 | `SRC-002`, `SRC-002/L73`, `SRC-002/accept-L75` | REM-011 |
| SRC-005 | `SRC-005`, `SRC-005/L198`, `SRC-005/L199`, `SRC-005/accept-L200` | REM-011 |
| STORE-002 | `STORE-002`, `STORE-002/L264`, `STORE-002/L265` | REM-001, REM-008, REM-014 |
| STORE-003 | `STORE-003`, `STORE-003/L274`, `STORE-003/L275`, `STORE-003/accept-L276` | REM-005, REM-006, REM-009 |
| STORE-004 | `STORE-004`, `STORE-004/L289` | REM-006 |
| PACK-002 | `PACK-002` | REM-011, REM-016 |
| PACK-003 | `PACK-003`, `PACK-003/L340`, `PACK-003/L342`, `PACK-003/L343`, `PACK-003/accept-L344` | REM-014 |
| PACK-004 | `PACK-004`, `PACK-004/L370`, `PACK-004/accept-L372` | REM-002, REM-010 |
| PACK-005 | `PACK-005`, `PACK-005/accept-L387` | REM-007, REM-013, REM-017 |
| PACK-006 | `PACK-006`, `PACK-006/L398` | REM-002, REM-007, REM-010, REM-013 |
| TRUST-001 | `TRUST-001`, `TRUST-001/L421`, `TRUST-001/L422`, `TRUST-001/accept-L423` | REM-003 |
| TRUST-002 | `TRUST-002`, `TRUST-002/L433`, `TRUST-002/L434`, `TRUST-002/L435` | REM-003 |
| TRUST-003 | `TRUST-003`, `TRUST-003/L443`, `TRUST-003/accept-L447` | REM-004, REM-009 |
| RAG-003 | `RAG-003`, `RAG-003/L534`, `RAG-003/accept-L535` | REM-015 |
| AI-003 | `AI-003`, `AI-003/L621`, `AI-003/accept-L622` | REM-015 |
| UX-004 | `UX-004`, `UX-004/L722`, `UX-004/accept-L724` | REM-001, REM-008, REM-014 |
| PUI-001 | `PUI-001`, `PUI-001/L730` | REM-012 |
| PUI-002 | `PUI-002`, `PUI-002/L734` | REM-016 |
| PUI-004 | `PUI-004`, `PUI-004/L745`, `PUI-004/accept-L746` | REM-002, REM-016 |
| STATE-003 | `STATE-003`, `STATE-003/L802` | REM-016, REM-018 |
| MOB-003 | `MOB-003`, `MOB-003/L833` | REM-016 |
| MOBPACK-001 | `MOBPACK-001`, `MOBPACK-001/L865`, `MOBPACK-001/L866`, `MOBPACK-001/accept-L867` | REM-003, REM-005, REM-019 |
| MOBPACK-002 | `MOBPACK-002`, `MOBPACK-002/L873`, `MOBPACK-002/accept-L874` | REM-001, REM-002, REM-004, REM-010 |
| MOBPACK-003 | `MOBPACK-003`, `MOBPACK-003/L881`, `MOBPACK-003/accept-L883` | REM-010, REM-014, REM-017 |
| MOBPACK-004 | `MOBPACK-004`, `MOBPACK-004/accept-L891` | REM-009, REM-017 |
| LOCAL-003 | `LOCAL-003`, `LOCAL-003/L911` | REM-015 |
| UPD-001 | `UPD-001`, `UPD-001/L921`, `UPD-001/accept-L923` | REM-019 |
| UPD-002 | `UPD-002`, `UPD-002/L926`, `UPD-002/accept-L928` | REM-003, REM-004, REM-005, REM-007, REM-009 |
| UPD-003 | `UPD-003`, `UPD-003/L932`, `UPD-003/accept-L933` | REM-002, REM-007, REM-010 |
| UPD-004 | `UPD-004`, `UPD-004/L941`, `UPD-004/accept-L943` | REM-001, REM-008, REM-009, REM-019 |
| SEC-001 | `SEC-001`, `SEC-001/L949`, `SEC-001/accept-L951` | REM-003, REM-004, REM-009, REM-018 |
| ARCH-001 | `ARCH-001`, `ARCH-001/L970`, `ARCH-001/L973`, `ARCH-001/L974`, `ARCH-001/L975`, `ARCH-001/L976`, `ARCH-001/L977`, `ARCH-001/L978`, `ARCH-001/L979`, `ARCH-001/accept-L980` | REM-007, REM-008, REM-009, REM-013, REM-014, REM-017, REM-018 |
| QA-001 | `QA-001`, `QA-001/L993`, `QA-001/accept-L994` | REM-016 |
| QA-002 | `QA-002`, `QA-002/L1011`, `QA-002/L1012` | REM-017 |
| QA-003 | `QA-003`, `QA-003/accept-L1026` | REM-009, REM-010 |
| REL-001 | `REL-001`, `REL-001/L1046`, `REL-001/L1047`, `REL-001/accept-L1048` | REM-010, REM-016, REM-019 |
| REL-002 | `REL-002`, `REL-002/L1063`, `REL-002/L1064`, `REL-002/accept-L1065` | REM-010, REM-015, REM-017, REM-019 |
| REL-003 | `REL-003`, `REL-003/L1081`, `REL-003/L1082`, `REL-003/L1083`, `REL-003/accept-L1084` | REM-020 |

| Supplemental review entry | Outstanding requirement | Remediation owners |
| --- | --- | --- |
| `RULE-L13` | Leave items unchecked until implementation, tests, relevant manual/device checks and docs are evidenced. | REM-018, REM-020 |
| `RULE-L14` | Checked IDs record exact SHA, command/result, CI URL and applicable device/artifacts. | REM-018, REM-020 |
| `RULE-L18` | Record failed evaluations; do not defer required behavior without revising spec. | REM-014, REM-018 |
| `RULE-L1099` | Qualification records include task, SHA, commands, CI, platform, artifacts, recovery and deviations. | REM-018, REM-020 |
| `PUI-001/NARR-L729` | Desktop Source Data should enumerate/download completed official snapshots, not require browser/CLI. | REM-012 |
| `PUI-002/NARR-L736` | Observe the related-article wizard rule and reviewed link counts in the running app. | REM-016 |
| `QA-001/NARR-L991` | Complete the owner-held live TalkBack listening check. | REM-016 |
| `QA-002/NARR-L1010` | Measure release APK, device CI performance checks and desktop application startup. | REM-017 |
| `REL-001/NARR-L1045` | Publish desktop release artifact checksums and qualify interactive Windows/macOS flows. | REM-019 |
| `REL-002/NARR-L1062` | Publish Android GitHub release and checksum. | REM-019 |
| `REL-003/NARR-L1079` | Close the acknowledged v0.1 gaps before complete product acceptance. | REM-020 |
| `ARCH-001/ADR-SAVED` | Migrate saved article folders/media into the v2 user-image/database path without losing saved content. | REM-001, REM-008 |
| `ARCH-001/ADR-KILL` | Kill at every v2 write step and recover without visible partial packs or leftovers. | REM-009 |
| `ARCH-001/ADR-PHONE` | Measure complete science library install, first searchable startup, article/image/search, list and move on A54; owner sets budgets. | REM-017 |
| `ARCH-001/ADR-CLEANUP` | Remove obsolete shared-media/per-snapshot/active-pack/unused media subsystem after v2 lands. | REM-008, REM-018 |

**Additional review concerns and scope dispositions**

| Concern | Treatment |
| --- | --- |
| Converter manifests hardcode version 1; later-generation behavior not yet reproduced | REM-007 begins with reproduction and supported-workflow qualification. |
| Tests strongly cover retired paths; offline matrix inserts manual conversion | REM-009/010 add current lifecycle and production-contract coverage. |
| Parallel media subsystems, directory scans and stale module/development descriptions | REM-008/018 remove debt only after safe saved migration and caller tracing. |
| Unconditional offline-image status despite absent volumes; accepted visual exceptions need reconciliation | REM-014, with truthful capabilities/copy in REM-016/018. |
| Historical CI/device evidence, expired artifacts and unchecked current GUI/platform behavior | REM-016–020 require exact candidate evidence and durable receipts; absence is not assumed failure or success. |
| Remaining verified/deferred/superseded review entries | 193 Verified and 9 Not applicable main entries, plus 3 Verified and 3 Not applicable supplemental entries, are preserved in scope; they are not additional unimplemented tasks. Relevant invariants are regression-tested where remediation touches them. |

**Coverage reconciliation:** 120 unresolved main entries + 15 unresolved supplemental entries = **135 mapped entries**. The other 208 reviewed entries bring the review inventory to **343**. Confirmed root causes F01–F06 map directly to REM-001–006; overlapping original task failures do not create additional defect counts. All 20 remediation parents and all their implementation/qualification children start unchecked.

**Qualification record for each REM parent**

```text
Remediation ID / finding / original task IDs:
Exact tested code SHA:
Baseline failure and corrected behavior:
Test commands/results and environment/prerequisites:
Exact-head CI run URLs, head SHA and outcomes:
Artifact/source/definition/model digests where applicable:
Device / OS / ABI / storage / build mode:
Failure, interruption and recovery results:
Manual/human/credential/publication evidence or still-open dependency:
Accepted scope decision / limitation:
Canonical spec/TODO reconciliation:
Committed evidence location:
```

