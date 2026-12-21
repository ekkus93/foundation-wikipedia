# REM-018.4: index of remediation evidence receipts (2026-12-21)

One index over the 48 `docs/REM_*.md` evidence docs and `docs/OWNER_DECISIONS_2026-12-18.md`. It records, for each, the tested implementation commit, the CI it cites, whether the cited head is code or a later docs-only commit, the digests it records and where any raw data lives. This doc changes no code and ticks nothing.

## How this was checked (2026-12-21, on master at `98f7c3a6`)

- Commits: every SHA in each doc was expanded with `git rev-parse`. Hex strings that do not resolve are digests or upstream commits, not repo commits (see Gaps).
- Docs-only claims: checked with `git diff --name-only <impl>..<docs>` and `git show --name-only <commit>`.
- CI: `gh run list --commit <full sha> --json name,conclusion`, and `gh run view <id>` for cited run IDs.
- **GitHub no longer holds the older runs.** Every run ID cited by a doc dated 2026-12-14 to 2026-12-18 (before about run 50298618xxx) returns 404, and `gh run list --commit` is empty for the commits those runs ran on. Runs from 2026-12-18 late onward still resolve. The run IDs and pass/fail results in the older docs are therefore the only record. They are marked **N** below ("recorded in the doc, not confirmable now").
- Codes: **C** = I confirmed all workflows on that exact commit succeeded (count in brackets). **N** = run IDs or "all passed" recorded in the doc, not retrievable now. **none** = the doc cites no CI.
- "Impl" means a commit that changes code or tests. "Docs-only" was verified, as stated, by diff.

## Docs-only qualification commits (verified)

| Docs commit | Qualifies (impl) | Verified | Notes |
| --- | --- | --- | --- |
| `32041502` | `e2e149bd` (REM-007.2) | `git diff e2e149bd..32041502`: only the REM_007_2 doc and the remediation TODO | CI claimed on `32041502`; **N** |
| `4ff07867` | `a72ccaee` (REM-007.3) | only the REM_007_3 doc and the remediation TODO | **N** |
| `f4c01cc2` | `13550643` (REM-008 migration) | only REM_008_SAVED_STORE_DESIGN | doc says CI ran on `f4c01cc2` (pushed together with the code); **N** |
| `c25fe03f` | `d3736042` (REM-014.2 omission recording) | only OWNER_DECISIONS, the proposal doc, SPEC and TODO | **C** (9 success) on `c25fe03f`; the doc says `d3736042` itself had no separate CI |
| `385a0738` | names `d3736042` | docs only (1 file) | **C** (2 success) |
| `d542b2c9` | proposal only | docs only | **C** (2 success) |
| `a8415db1` | `82c798e4`, `1e9c9711`, `354ffd98` (REM-008.4) | docs only (1 file); the impl commits `1e9c9711`, `354ffd98` each have their own CI | **C** (2 success on `a8415db1`; 6 on each impl commit I could resolve) |
| `dadf60a7` | `cbc9fc22`, `f2f86a14` (REM-014 desktop reload) | docs only (1 file) | **C** (4 success); `cbc9fc22` has no run of its own |
| `bd011b00` | `caa4fdf4`, `1cfb1099` etc. (REM-016 walkthrough) | docs only (2 files); the fixes each have their own CI | **C** (2 success on `bd011b00`; `caa4fdf4` 6, `1cfb1099` 4) |
| `cea0d4d2` | `56a176d3` and later fixes (REM-016 walkthrough, second part) | docs only (1 file) | **C** (2 success) |
| `7a8e20eb` | REM-019.1 release packages | docs only (1 file) | **C** (3 success; run 50755755865 also resolves) |
| `272b856d` | REM-017.4 script and doc | not diffed; added the doc and a script | not confirmed |

## Index

Short SHAs are those printed in the doc. "Head" = the commit the doc says its CI ran on.

| Doc | REM items | Tested impl commit(s) | CI cited / head | Head is | Confirmed now | Digests recorded | Raw data outside repo |
| --- | --- | --- | --- | --- | --- | --- | --- |
| REM_001_SAVED_IMAGE_CLEANUP_2026-12-14 | 001.1, .3, .4 | `89981128`, `5cd48f44`; also `8c86dff7`, `b6fcf478`, `dc5c4167` | 12 run IDs (49382911651, 493927256xx..) on `5cd48f44`; heading says `89981128` | `5cd48f44` is a later test-only commit (1 non-doc file); docs commit is `e3e897d7` | N | none | none |
| REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14 | 002, 002.1 | `325513b0` | 7 run IDs on `325513b0` | impl | N | none | none |
| REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21 | 002.5 | none named; added in `98f7c3a6` (tests plus desktop `offline_packs.rs`) | none | n/a | none | none | none |
| REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14 | 003.1-.3 | `886e4729`; later `e5d3284b` | 9 run IDs on `886e4729`; `e5d3284b` "CI 4/4" | impl; `e5d3284b` is a test commit | `e5d3284b` C (4); `886e4729` N | none | none |
| REM_004_REPLACEMENT_AUTHORITY_2026-12-14 | 004.1, .5 | `874a65f7`; later `27f46162` | 6 run IDs on `874a65f7`; `27f46162` "6/6" | impl | `27f46162` C (6); `874a65f7` N | none | none |
| REM_005_PACK_RESTORATION_2026-12-14 | 005.1, .3, .4 | fix `15a82ff8`, test fix `7c77948a` | `15a82ff8` failed (run 49445191911, Windows/macOS); `7c77948a` all passed, 10 IDs | impl | N (49445191911 is 404) | none | none |
| REM_005_RESTORATION_UI_AND_DISK_FULL_2026-12-15 | 005 | `274d7403` | 9 workflows passed on `274d7403`, after one emulator-timeout retry | impl | N | none | none |
| REM_006_SEARCH_INDEX_REBUILD_2026-12-14 | 006.1, .4, .5 | `9e5695d8` | 9 run IDs on `9e5695d8` | impl | N | none | none |
| REM_006_SEARCH_REPAIR_UI_2026-12-15 | 006 | `274d7403` | same 9 workflows as the REM-005 UI doc | impl | N | none | none |
| REM_007_1_GENERATION_IDENTITY_2026-12-17 | 007.1 | no commit SHA; `7ac518ba` is an unrelated REM-006 docs commit | "Docs-only head ... run IDs are recorded in the session report" | docs-only, unnamed | none (no run IDs, no SHA) | many 16-hex identity prefixes for earthspace packs | none |
| REM_007_2_MONOTONIC_VERSIONING_2026-12-17 | 007.2 | `e2e149bd` | head `32041502`, 3 run IDs "were recorded" | docs-only on top of `e2e149bd` (verified) | N | `355d16ff`, `be2428d5` (content digests) | none |
| REM_007_3_RECOVERABLE_PUBLICATION_2026-12-17 | 007.3 | `a72ccaee` | head `4ff07867`, 3 run IDs | docs-only on top of `a72ccaee` (verified) | N | none | none |
| REM_007_4_CAPSTONE_GENERATION_QUALIFICATION_2026-12-17 | 007.4 | `b3993453` | head `b3993453`, 3 run IDs; local counts: 1748 tests passed | impl | N | none | none |
| REM_008_SAVED_STORE_DESIGN_2026-12-18 | 008.1, .2 | none (design); code `13550643` is named in the migration doc | none | n/a | none | none | none |
| REM_008_SAVED_STORE_MIGRATION_2026-12-18 | 008.1, .4, .5 | `13550643`; follow-ups `354ffd98`, `afdae16c`, `7464381a`, `5c529bbf` | exact head `f4c01cc2a3fc...` (8 IDs); `afdae16c` "6 workflows"; `354ffd98` "6/6" | `f4c01cc2` docs-only on `13550643` (verified) | `354ffd98` C (6); others N | none | none |
| REM_008_5_CALLER_INVENTORY_2026-12-18 | 008.3-.5 | none (inventory at `f4c01cc2`) | none | n/a | none | none | none |
| REM_008_5_CALLER_INVENTORY_2026-12-20 | 008.4, .5 | names `82c798e4`, `1e9c9711`, `354ffd98`, `a8415db1`; tree at `bd011b00`-era | none | n/a | `1e9c9711` C (6), `354ffd98` C (6), `a8415db1` C (2); `82c798e4` no run of its own | none | none |
| REM_009_1_LIBRARY_KILL_HARNESS_2026-12-18 | 009.1 | `4579c996` (2 test files) | exact head `4579c996`, 7 run IDs | impl | N | none | none |
| REM_009_2_FAULT_INJECTION_2026-12-18 | 009.2 | `8676a505`, `8e32dc20` | `8676a505` 5 of 6 (FFI bridge failed once); `8e32dc20` 6 of 6; 12 IDs | impl | N | none | none |
| REM_009_3_A54_IMPORT_INTERRUPTION_2026-12-20 | 009.3, .4 | `fdb24363` (timing logs, A54 run) | none; device evidence | n/a | `fdb24363` C (4) | none | device logs not archived in repo; not named |
| REM_010_1_DEFECT_REGRESSIONS_2026-12-18 | 010.1, .2, .5 | audit at `8676a505`; regressions `15a82ff8`, `325513b0`, `7c77948a`, `8c86dff7`, `9e5695d8`, `b6fcf478`, `dc5c4167` | CI on `c3654b47`, 6 run IDs; doc says it did not check CI of its own commit | `c3654b47` is a perf commit that contains it, not docs-only | N | none | none |
| REM_010_TEST_PATHS_AND_GATE_2026-12-20 | 010.2-.5 | `fa673bc0`, `fec167ea`, `d1a1da8e`, `32457ee4`; probe `d5dacec0` | each "exact-head CI 5/5"; probe run 50684027661 failed on purpose | impl | C: `fa673bc0` (5), `fec167ea` (5), `d1a1da8e` (5), `32457ee4` (5); `d5dacec0` failure (run 50684027661 resolves, Rust workspace) | none | none |
| REM_011_2_NEGATIVE_CASES_2026-12-18 | 011.2 | `4579c996`; later `c3654b47` | head `4579c996`, 13 IDs; `c3654b47` 6 IDs | impl | N | none | none |
| REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20 | 013.1, .2, .4 | `b069e119` (pack-005 JPEG commit) | none | n/a | `b069e119` no run of its own | inventory `7175bc0a...`, `2566aa0a...`, `c5556b89...` and more (SHA-256); signing key id `ee24d083334a607f` | the build card (ext4 microSD); the phone; backups at `~/foundation-wikipedia-backups/series-v2-official-2026-12-12/`. Manifests and definitions are now committed in `data/science-series/`. Packs are not in the repo and not durable beyond the card, phone and backup |
| REM_013_2_RECREATED_AND_EMPTY_ARTICLES_2026-12-18 | 013.2, .4 | `c3654b47` (named head) | "exact head `c3654b47`", 6 IDs; own text says "TODO (qualification needs exact-head CI evidence)" | contains the work | N | none | none |
| REM_013_3_JOB_IMAGE_CACHE_CLEANUP_2026-12-18 | 013.3, .4 | `c3654b47` | same 6 IDs | contains the work | N | none | `tmp/a54-test/job` (copy of a real finished job): scratch, not durable |
| REM_013_4_REBUILD_AND_RESUME_2026-12-20 | 013.1, .4, 002.5 | `3f028182`, `e2b48163` (both dump fixes) | none | n/a | no run on `3f028182` or `e2b48163` | image volume `608ed50b...`, `4093476c...` (SHA-256 prefixes, not commits) | job `enwiki-chemistry-71` on the build card: not durable |
| REM_014_1_AVAILABILITY_STATES_2026-12-18 | 014.1, .2, .4 | `a10deefa`, `8c85680f`/`10eba60e`, `30b1550e`, `0ed6a022`, `94e61e6f`, `5a044c7f` | 28 run IDs across 5 heads, all passed | impl | C for `30b1550e` (8), `0ed6a022` (6), `94e61e6f` (4), `5a044c7f` (4); 22 of 28 run IDs resolve; `a10deefa` N | none | none |
| REM_014_1_AVAILABILITY_STATES_SURVEY_2026-12-18 | 014.1, .2, .4 | none (survey) | none | n/a | none | none | none |
| REM_014_2_OMISSION_CATEGORIES_PROPOSAL_2026-12-18 | 014.1, .2 | none (proposal); names `d3736042`, `e8d63365` | none | n/a | `e8d63365` C (7) | none | none |
| REM_014_2_OMISSION_RECORDING_2026-12-18 | 014.2 | `d3736042` | exact head `c25fe03f`, 14 run IDs | `c25fe03f` docs-only on `d3736042` (verified) | C (all 14 IDs resolve; 9 success on `c25fe03f`) | none | none |
| REM_014_3_VISUALS_COVERAGE_SURVEY_2026-12-18 | 014.2, .3 | none (survey) | none | n/a | none | none | none |
| REM_014_3_VISUALS_EVIDENCE_2026-12-20 | 014.3 | `f3571ace`, `7e22db9d`, `d00c1629`, `965ecbdd`, `041ad82f` | "3/3" on `f3571ace`; "6/6" on `7e22db9d`; no run IDs | impl | C: `f3571ace` (3), `7e22db9d` (6), `965ecbdd` (6); `d00c1629` no run of its own (doc says CI was still running) | font blob `3a5f3f26...`; `29aa3b94`, `744a22a4` are upstream font-repo hashes, not repo commits | none |
| REM_014_4_AVAILABILITY_TESTS_EVIDENCE_2026-12-20 | 014.4 | `041ad82f`, `b6722f31`, `e70c9545`, `d1a1da8e` | "exact-head CI on `041ad82f` passed 3/3"; no run IDs | impl | C: `041ad82f` (3), `b6722f31` (5), `e70c9545` (5), `d1a1da8e` (5) | none | none |
| REM_014_A54_SCREENS_AND_LATE_VOLUMES_2026-12-20 | 014, 014.1, .4 | `965ecbdd`, `d00c1629`, `cbc9fc22`, `f2f86a14` | none stated for the fix; cites CI emulator count 84 -> 85 | n/a | `965ecbdd` C (6); `f2f86a14` C (4); `d00c1629`, `cbc9fc22` not confirmed (no run of their own) | `4b4687ed` is the APK certificate SHA-256 prefix, not a commit | A54 screenshots/logs not in repo |
| REM_016_2_SETTINGS_COPY_2026-12-18 | 016.1, .2 | `ddf23515` | head `ddf23515`: Rust workspace 50258201116, Platform shells 50258201192, Desktop 50258201148, Desktop smoke 50258201051 | impl | N (404) | none | none |
| REM_016_3_CONTRAST_AND_MOTION_2026-12-20 | 016.3 | none | none (host calculation) | n/a | none | none | none |
| REM_016_DESKTOP_PRIVACY_CLAIMS_AUDIT_2026-12-18 | 016 | none | none (audit) | n/a | none | none | none |
| REM_016_UI_WALKTHROUGH_2026-12-20 | 016.1, .3-.5, 013, 015.2 | fixes `caa4fdf4`, `1cfb1099`, `4565dbdc`, `56a176d3`, `df16265f`, `3fbf67b8`, `a4bb64d8` | `bd011b00` "Rust workspace and Platform shells passed"; fixes "passed CI on their own heads" | `bd011b00` docs-only (verified) | C: `bd011b00` (2), `caa4fdf4` (6), `1cfb1099` (4), `4565dbdc` (8), `56a176d3` (10); `df16265f`, `3fbf67b8`, `a4bb64d8` no run of their own | none | A54 and desktop session notes, not archived |
| REM_017_1_SCALE_REPLAY_2026-12-18 | 017.1 | `48418577`, `b6ed0b5f`, `90a40afa` | 17 run IDs; `afdae16c` stands in for `90a40afa` | impl | N | none | `tmp/scale-run`: probe output, regenerable with the command in the doc, not durable |
| REM_017_2_A54_FULL_LIBRARY_2026-12-20 | 017.2, .3, .5 | `4d0c92c6` | none cited | n/a | `4d0c92c6` C (3) | `4b4687ed...` APK cert prefix | `tmp/a54-perf/` (`search-runs.tsv`, `open-runs.tsv`, `packs.tsv`): scratch, **not durable**; phone microSD library |
| REM_017_3_WARM_SEARCH_PROFILE_2026-12-18 | 017.2, .3 | `c3654b47`, `90a40afa`, `f804b56d` | exact head `c3654b47`, 6 IDs | impl | N | none | none |
| REM_017_4_STARTUP_MEASUREMENTS_2026-12-21 | 017.4, .5 | `86a944e4`, `cea0d4d2` (APK build point) | none | n/a | `86a944e4` C (4); `cea0d4d2` C (2) | `76ba24e7...` (APK), `9fb45d6f...` | timings from the A54, not archived |
| REM_018_1_DOC_RECONCILIATION_2026-12-18 | 018.1 | `4579c996` | head `4579c996`, 7 IDs; the REM_018_2 register says "records no CI (docs-only)" | contradictory, see Gaps | N | none | none |
| REM_018_2_REQUIREMENTS_REGISTER_2026-12-18 | 018.2, .3 | none (register); cites older SHAs `8d7e2d65`, `9fd0525a`, `f41492d6`, `ddf23515`, `d0327dba` and others | 17 run IDs, all older than 2026-12-18 | n/a | `d0327dba` C (5); others N or no run | none | none |
| REM_018_DOCS_RECONCILIATION_2026-12-20 | 018 | none | none; the doc says "I did not query GitHub" | n/a | none | none | none |
| REM_019_1_RELEASE_CANDIDATES_2026-12-20 | 019.1, .4, .5 | `7a8e20eb`, `cea0d4d2`, `86a944e4`, `75196eb1` | run 50755755865 on `7a8e20eb` | `7a8e20eb` docs-only (verified) | C (run 50755755865 success; 3 success on `7a8e20eb`) | APK `76ba24e7...` (92,904,987 B), `9fb45d6f...`, `3c988cac...`, certificate prefix `797b70c4...` | candidate APK, Linux and desktop packages were local builds and the doc says they predate `a5857fc5`; not in the repo |
| REM_020_1_COVERAGE_DISPOSITIONS_2026-12-20 | 020.1 | none (register); names `fa673bc0`, `32457ee4` | none; "complete once ... its exact-head CI is checked" | n/a | `fa673bc0` C (5), `32457ee4` C (5) | none | none |
| OWNER_DECISIONS_2026-12-18 | 003, 008.x, 011.x, 013.x, 014.x, 015.x, 017.x, 018.2 | decisions only; names `2c43bab2`, `3f028182`, `cf171340`, `ff7e2657` | none | n/a | `cf171340` C (4); `ff7e2657` C (2), but it is a data commit (555 files), not docs-only; `2c43bab2`, `3f028182` no run of their own | none | none |

## Gaps

1. **Older CI receipts are not confirmable.** GitHub returns 404 for every run ID cited in the docs dated 2026-12-14 to about 2026-12-18 midday, and no runs exist for those commits. Affected: REM_001, 002, 003, 004, 005 (both), 006 (both), 007_2, 007_3, 007_4, 008_SAVED_STORE_MIGRATION, 009_1, 009_2, 010_1, 011_2, 013_2, 013_3, 016_2, 017_1, 017_3, 018_1, 018_2. Their "all passed" and run IDs are recorded only in the doc itself. REM-018.4 needs a decision on whether that is enough (for example, saving the `gh run view` JSON into the repo going forward).
2. **No SHA and no exact-head CI:** REM_007_1 (says run IDs are in a "session report" that is not in the repo), REM_002_5, REM_009_3, REM_013_1, REM_013_4, REM_017_2, REM_017_4, REM_018_DOCS_RECONCILIATION (says it did not query GitHub), REM_020_1, OWNER_DECISIONS.
3. **Survey and proposal docs with no tested commit** (nothing to qualify): REM_008_SAVED_STORE_DESIGN, REM_008_5 (both), REM_014_1_SURVEY, REM_014_2_PROPOSAL, REM_014_3_SURVEY, REM_016_3, REM_016_DESKTOP_PRIVACY_CLAIMS_AUDIT.
4. **Cited commits with no run of their own on GitHub:** `82c798e4`, `d00c1629`, `cbc9fc22`, `df16265f`, `3fbf67b8`, `a4bb64d8`, `3f028182`, `e2b48163`, `2c43bab2`, `b069e119`. These were pushed as part of a later head, so their CI is that later head's. I did not trace each later head.
5. **Hex strings in docs that are not commits** (so they do not resolve with `git rev-parse`, and should not be read as missing commits): in REM_007_1 and 007_2 the 16-hex identity digests; in REM_013_4 `608ed50b`/`4093476c` (image volume digests); in REM_014_3 `29aa3b94`/`744a22a4` (upstream font repo); in REM_014_A54 and REM_017_2 `4b4687ed` (APK certificate); in REM_017_4 and REM_019_1 `76ba24e7`, `9fb45d6f`, `797b70c4` (APK digests); `ee24d083334a607f` (signing key id).
6. **Internal inconsistencies:** REM_001 heads its CI section with `89981128` but cites runs "at `5cd48f44`" (a later test commit). REM_018_1 lists 7 run IDs on `4579c996` (a REM-009.1 test commit), yet REM_018_2 says REM_018_1 "records no CI (docs-only)". REM_013_2 still says "TODO (qualification needs exact-head CI evidence)" in its body while citing CI.
7. **Not docs-only despite the name:** `ff7e2657` ("docs(rem-013): commit the core-science manifests") touches 555 files, 554 of them outside `docs/`. Its CI is C (2 success). It is a data commit, not a docs-only qualification commit.
8. **`d5dacec0` CI failure is deliberate** (REM-010.5 gate probe, run 50684027661, branch only). Master never carried it.
9. **Raw data outside the repo is not durable:** `tmp/scale-run`, `tmp/a54-perf/`, `tmp/a54-test/job` are gitignored scratch. The science-series packs and jobs live on the build microSD card, the A54 and one backup folder under `~/foundation-wikipedia-backups/`. A54 device logs, screenshots and cold-start timings are not archived in the repo. Only `data/science-series/enwiki-20261101/` (manifests, definitions) and the digests quoted in the docs are durable.
10. **Not checked:** I did not re-read every doc end to end. CI-section contents come from `grep` of each doc's CI text, the SHAs they name and the checks above. `272b856d` (REM-017.4 docs and script) was not diffed for docs-only. Doc-by-doc counts of run IDs per head were not re-added.
