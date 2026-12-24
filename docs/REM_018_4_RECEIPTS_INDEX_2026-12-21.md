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

## Update 2026-12-23

Added on master at `2939e21bb8d54ce98b760cae77c70b7b46a214fc`. Everything above is kept as written on 2026-12-21. This section covers the evidence docs added or changed after `98f7c3a6c60588c3363fb355a6fb4a96fcaf3aec`.

**Method.** Run IDs, workflow names and outcomes were read on 2026-12-23 with `gh run list --commit <full SHA>` and `gh api .../actions/runs/<id>`. A count such as 6/7 is runs that concluded `success` out of runs on that exact head, after any re-run (so a failed first attempt that passed on re-run counts as passed).

### Older receipts lost since 2026-12-21

GitHub returned no run on 2026-12-23 for several commits that the table above marks **C**, among them `c25fe03f3eec5bec5ae0a27e85fc0c1fe8fe7123` (REM-014.2), `d0327dba1ba9c4c7208742035c37c9d4f07d6df3`, `30b1550e5cfef8274b8d13fdf47ba53c953e1ea7`, `0ed6a022f733f5d939ec359d353932d1ec195373`, `94e61e6f141bcf56a736effb4dfc3f97355e56ed`, `5a044c7f8d90184bc8e088da38127fd938cae7dd` (REM-014.1), `e8d63365f24de617f249616956bb30182c63eb21`, `385a0738a75a95db15fde875c387ebfc96a5dd7a`, `d542b2c94eaa7abcc7b585c15da896d89bdcc002` and `965ecbdd83f320f2e347bc8a0298f261a3c214f8`. Their **C** now means "confirmed on 2026-12-21, no longer confirmable". The cause was not determined. The run IDs written in the docs are the remaining record (gap 1 above).

### Docs-only qualification heads

For each, `git log <head> -- . ':(exclude)docs' ':(exclude)*.md'` gives the implementation commit shown, so everything after it up to the head changes only documents.

| Docs-only head (CI ran here) | REM item | Last code or test commit it qualifies |
| --- | --- | --- |
| `52d3277b17f9d7a6928d12c49a4c58f59dea35a5` | REM-013.4 | `ea4dee68595412839ea7109e0dee1dd51d2842a9` |
| `482a5d78ddf5303cc289727072ce6cae17d2b1ee` | REM-013.3 | `865ddef0500dfe9189a822a5da29717ca7026fb6` |
| `6ec943e6e4ff26bb7ef6c429ddef9e7c983f9d92` | TRUST-002 | `6103d5d8e975f0c8f29d2635a9503d16a9d18a38` |
| `2ee94da5de9c8964ac61d9a666a5f79c05d2f531` | REM-018.2 work offline | `7281e9e02aa41a1d9efe87f1b5f6bbe64103372c` |
| `05735d859d5e462c17ac047733c2fe6e75c6bb5c` | review fix | `89166b97e079e64bf98a91258bfd8d8e11e8f8b3` |
| `6556aabebf98d90fc792d5a89d4f72a23d61d03d` | REM-017.3, 019.4 | `0cc8501d3f99b936569382dee4fe4a170a152a3b` |
| `0a6b6a626327a23b7f50596ce2c4c6ac54039245` | REM-016.3 desktop | `ad52bcc9d9e7530df0faa47b657bcbd400d87dbd` |
| `232723a25947275359d08c74d757cf785876a87a` | REM-013.4, 008.4 | `a574a0785e360103705569071fe1a92f7c1a757f` |
| `4e787433b168c860deeb5e915b79c7b8e1f151a8` | REM-015.5 | `ecd527c1ebe86ed57a572e747ac42484a2854afc` |
| `7f021adb1bf7784f4367c440783d8e53f73febd7` | REM-016.3 | `0d1479bf6268a670649e66312fcd9d939674e580` |
| `9d177d52261aae029f34b935ffa4bed0f2500491` | REM-014 pack saves | `126d64d3a1ce21e2a5d067016dc8c2fe1d8bbed5` |
| `c3eb9c5bd86e271483b7a2d4bb40f64d94effe2a` | REM-014, decision 18c | `ac5fbfda8ed809c1a5fce3300c4aa5875737b174` |
| `134c77c63d38f752a0dc49a11783ea526979313f` | REM-002.5 | `5a3922e2ff0d050cf967b85cda1914f076ba101d` |
| `f13bec03d62bcf0b4ec792aa3fd46fe93f479f4e` | REM-009.3 | `3384098e23a466a882f23421cba8eac964ddc9e7` |
| `13e01a39b2eb65f6668d85b836b930f259acbe06` | REM-016.3 | `0e526de0d9c3f378be2a03752a0e6446d8fdc479` |
| `7518c619d198e1d17bcc08f0b5921d8008dae8f6` | REM-009.5 | `4a4057340252c799937da0e0a342d10f334bc586` |
| `e904d220cbaaab4a472420def9eed74a0a6aa4fa` | REM-008.5 | `66ef8c66e9b73628c6cde72a72f35da9e1985b0c` |
| `ab892df9f54ee2807630a7a762e4de7e8235cabb` | REM-014.3 | `d9366dfa002c6cca08576ac8f4d31b475b9b42b1` |
| `c31d437fb97555fa6713531a5bc81cfee49cef9f` | REM-008.5 | `8eba78a402f6da26e170353cb914ed5b8f4bb187` |

Earlier commits of the same work are named in each evidence doc: REM-008.5 `4e73f506fae35c251de2225967e010d17b4fd8bc`, `66ef8c66e9b73628c6cde72a72f35da9e1985b0c` (installer), `876924f75c3e83aa7d302b1623a4e755e779e9f1`, `8eba78a402f6da26e170353cb914ed5b8f4bb187` (activation and Wikidata lookup); TRUST-002 `727c76981256be3978961f96e82756da2bb1b88a`; REM-009.5 `4c215d2e60de53e0a63bdc5679520dbee3d5cf3a`, `e625d797c938e06908886a9e24f310ebfe3bae12`.

### Exact-head CI records

"Recorded in" lists the evidence docs that quote at least one of the run IDs.

| Head | Head is | Passed | Workflows and run IDs | Recorded in |
| --- | --- | --- | --- | --- |
| `87d8a03bc0e8cabea225eb863d21a26b56f3643d` | code/test | 3/3 | Platform shells 50881968105, Rust workspace 50881968168, Android FFI bridge 50881968231 | REM_002_5_WIKIDATA_EDIT_LINK_2026-12-21 |
| `52d3277b17f9d7a6928d12c49a4c58f59dea35a5` | docs-only | 4/4 | Pack inputs on Windows and macOS 50864647563, Platform shells 50864647593, Android FFI bridge 50864647670, Rust workspace 50864647737 | REM_013_4_REBUILD_AND_RESUME_2026-12-20 |
| `971e4cb507082cf6bcaebd9bbe0a0aa7e4f91fa8` | code/test | 4/4 | Rust workspace 50902072690, Desktop Windows and macOS 50902072711, Platform shells 50902072764, Desktop launch smoke 50902072835 | REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21 |
| `482a5d78ddf5303cc289727072ce6cae17d2b1ee` | docs-only | 3/4 | Platform shells 50910095234, Android FFI bridge 50910095350 **failure**, Rust workspace 50910095391, Pack inputs on Windows and macOS 50910095500 | REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21 |
| `1376d638785a5f3adf7648cd55f56917ec8369d3` | code/test | 4/4 | Android FFI bridge 50901898353, Pack inputs on Windows and macOS 50901898357, Platform shells 50901898439, Rust workspace 50901898516 | REM_013_4_REBUILD_AND_RESUME_2026-12-20 |
| `6ec943e6e4ff26bb7ef6c429ddef9e7c983f9d92` | docs-only | 4/4 | Rust workspace 50896117199, Platform shells 50896117253, Desktop Windows and macOS 50896117274, Desktop launch smoke 50896117332 | TRUST_002_TRUST_STATUS_QUALIFICATION_2026-12-21 |
| `2ee94da5de9c8964ac61d9a666a5f79c05d2f531` | docs-only | 5/5 | Platform shells 50903504010, Rust workspace 50903504029, Android FFI bridge 50903504063, Desktop Windows and macOS 50903504113, Desktop launch smoke 50903504228 | REM_018_2_WORK_OFFLINE_CANCELS_2026-12-21 |
| `0ae81539a9639775710bbb7c9cccc98f1820d9ad` | code/test | 5/5 | Desktop launch smoke 50911444233, Platform shells 50911444368, Android FFI bridge 50911444370, Desktop Windows and macOS 50911444456, Rust workspace 50911444526 | REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21, REM_018_2_WORK_OFFLINE_CANCELS_2026-12-21 |
| `05735d859d5e462c17ac047733c2fe6e75c6bb5c` | docs-only | 4/4 | Desktop Windows and macOS 50911843121, Rust workspace 50911843130, Platform shells 50911843149, Desktop launch smoke 50911843452 | REM_018_2_WORK_OFFLINE_CANCELS_2026-12-21 |
| `272b856d400fa0f18a02564f998d7385db40394c` | code/test | 4/4 | Platform shells 50758118086, Rust workspace 50758118124, Android install smoke 50758118205, Android FFI bridge 50758118253 | REM_017_4_STARTUP_MEASUREMENTS_2026-12-21, REM_019_1_RELEASE_CANDIDATES_2026-12-20 |
| `6556aabebf98d90fc792d5a89d4f72a23d61d03d` | docs-only | 9/9 | Android FFI bridge 50930077889, Android Rust ABI qualification 50930077921, Rust workspace 50930077940, Platform shells 50930077944, Desktop Windows and macOS 50930078027, Android install smoke 50930078044, Pack inputs on Windows and macOS 50930078088, Android record codec probe 50930078116, Desktop launch smoke 50930078166 | REM_017_3_FIRST_SEARCH_WARM_2026-12-21, REM_019_4_LICENCE_BRANDING_REVIEW_2026-12-21 |
| `0a6b6a626327a23b7f50596ce2c4c6ac54039245` | docs-only | 4/4 | Rust workspace 50930945967, Desktop launch smoke 50930945978, Platform shells 50930945983, Desktop Windows and macOS 50930945989 | REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21 |
| `7a843d62ee4337f43a5e99a4bee6dc72b192f88c` | code/test | 4/4 | Rust workspace 50925421488, Platform shells 50925421498, Android install smoke 50925421508, Android FFI bridge 50925421540 | ANDROID_BOOKMARK_TEST_RACE_2026-12-21 |
| `8c1850696706108549bfaf08a5816b36a802c17a` | code/test | 4/4 | Android FFI bridge 51066627871, Rust workspace 51066627874, Platform shells 51066627967, Android install smoke 51066627982 | none (queried 2026-12-23) |
| `232723a25947275359d08c74d757cf785876a87a` | docs-only | 4/4 | Rust workspace 51034742674, Pack inputs on Windows and macOS 51034742689, Android FFI bridge 51034742705, Platform shells 51034742779 | REM_008_4_MIXED_LIBRARIES_2026-12-22, REM_013_4_REBUILD_AND_RESUME_2026-12-20 |
| `4e787433b168c860deeb5e915b79c7b8e1f151a8` | docs-only | 8/8 | Rust workspace 51037538567, Android Rust ABI qualification 51037538632, Pack inputs on Windows and macOS 51037538698, Desktop Windows and macOS 51037538797, Platform shells 51037538828, Desktop launch smoke 51037538843, Android install smoke 51037538852, Android FFI bridge 51037538936 | REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22 |
| `7f021adb1bf7784f4367c440783d8e53f73febd7` | docs-only | 3/4 | Android install smoke 51047263591, Platform shells 51047263604, Android FFI bridge 51047263740 **failure**, Rust workspace 51047263950 | REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22 |
| `5573bd4ca797a74d267bcda70dfd5d480d3aba07` | code/test | 4/4 | Platform shells 51054759755, Rust workspace 51054759763, Android FFI bridge 51054759787, Android install smoke 51054759824 | REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22 |
| `9d177d52261aae029f34b935ffa4bed0f2500491` | docs-only | 9/9 | Desktop Windows and macOS 51056299574, Pack inputs on Windows and macOS 51056299686, Android FFI bridge 51056299720, Android record codec probe 51056299721, Desktop launch smoke 51056299723, Android install smoke 51056299759, Android Rust ABI qualification 51056299801, Rust workspace 51056299822, Platform shells 51056299844 | REM_014_SAVE_FROM_PACKS_2026-12-22 |
| `ffa8a47870a856b47fe2d99ebe71b01de9625dd2` | code/test | 5/5 | Rust workspace 51046491816, Android FFI bridge 51046491879, Android Rust ABI qualification 51046491970, Pack inputs on Windows and macOS 51046491999, Platform shells 51046492095 | REM_014_3_VISUALS_EVIDENCE_2026-12-20 |
| `c3eb9c5bd86e271483b7a2d4bb40f64d94effe2a` | docs-only | 9/9 | Desktop Windows and macOS 51063900070, Android record codec probe 51063900081, Android install smoke 51063900092, Desktop launch smoke 51063900162, Platform shells 51063900256, Pack inputs on Windows and macOS 51063900264, Android Rust ABI qualification 51063900282, Android FFI bridge 51063900329, Rust workspace 51063900351 | REM_014_SAVE_FROM_PACKS_2026-12-22 |
| `134c77c63d38f752a0dc49a11783ea526979313f` | docs-only | 6/7 | Desktop launch smoke 51069740316, Desktop Windows and macOS 51069740331 **failure**, Platform shells 51069740361, Pack inputs on Windows and macOS 51069740444, Android FFI bridge 51069740450, Android Rust ABI qualification 51069740451, Rust workspace 51069740631 | REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22 |
| `b46449ef89c53d7c86d6d7f0c45a0c50fbce0b22` | code/test | 2/4 | Rust workspace 51075275187 **failure**, Desktop Windows and macOS 51075275207 **failure**, Desktop launch smoke 51075275253, Platform shells 51075275287 | REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22 |
| `55d4dcf8ed88df036ec386534c010edbfd938405` | code/test | 5/5 | Platform shells 51079430024, Pack inputs on Windows and macOS 51079430057, Rust workspace 51079430099, Android FFI bridge 51079430401, Desktop Windows and macOS 51084471952 | REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22 |
| `16018f7dd19e2f8ed14d123061bbee78d64d80fd` | code/test | 4/4 | Rust workspace 51072076253, Platform shells 51072076258, Android FFI bridge 51072076375, Android install smoke 51072076415 | REM_014_SAVE_FROM_PACKS_2026-12-22 |
| `f13bec03d62bcf0b4ec792aa3fd46fe93f479f4e` | docs-only | 5/6 | Rust workspace 51072513675 **failure**, Android Rust ABI qualification 51072513680, Android FFI bridge 51072513708, Platform shells 51072513775, Android install smoke 51072513915, Pack inputs on Windows and macOS 51072515484 | REM_009_3_INTERRUPTED_IMPORTS_2026-12-22 |
| `8ffb079dff12bd805290de79f51529851f28e9e4` | code/test | 4/4 | Android install smoke 51076727770, Rust workspace 51076727810, Platform shells 51076727898, Android FFI bridge 51076727932 | REM_009_3_INTERRUPTED_IMPORTS_2026-12-22 |
| `23318514a6e6a3ab1e15fbb46216725ee283d106` | code/test | 4/4 | Android FFI bridge 51164339666, Android install smoke 51164339714, Platform shells 51164339834, Rust workspace 51164339851 | REM_009_3_INTERRUPTED_IMPORTS_2026-12-22 |
| `13e01a39b2eb65f6668d85b836b930f259acbe06` | docs-only | 3/4 | Android install smoke 51176786992, Platform shells 51176787374, Android FFI bridge 51176787661 **failure**, Rust workspace 51176787665 | REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22 |
| `8dab20ed8491f56852352e761d753846b0907439` | code/test | 4/4 | Android FFI bridge 51182470982, Android install smoke 51182470998, Platform shells 51182471026, Rust workspace 51182471140 | REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22 |
| `7518c619d198e1d17bcc08f0b5921d8008dae8f6` | docs-only | 7/7 | Android Rust ABI qualification 51192114057, Pack inputs on Windows and macOS 51192114064, Platform shells 51192114071, Rust workspace 51192114091, Android record codec probe 51192114226, Android FFI bridge 51192114228, Desktop Windows and macOS 51192117160 | REM_009_5_FAILURE_COVERAGE_2026-12-22 |
| `97d3c6de3f1138b6934094200af23f2d811dc500` | code/test | 3/4 | Platform shells 51200962628, Android FFI bridge 51200962782 **failure**, Rust workspace 51200962890, Android install smoke 51200962910 | none (queried 2026-12-23) |
| `c16f3bd39caff0423d74f1dde6362b4e311be410` | code/test | 4/4 | Android FFI bridge 51201470225, Rust workspace 51201470238, Platform shells 51201470262, Android install smoke 51201470278 | REM_009_4_A54_LIBRARY_MOVE_2026-12-21 |
| `e904d220cbaaab4a472420def9eed74a0a6aa4fa` | docs-only | 7/7 | Desktop Windows and macOS 51204128923, Pack inputs on Windows and macOS 51204129899, Android Rust ABI qualification 51204129901, Rust workspace 51204129939, Android FFI bridge 51204129959, Platform shells 51204130013, Android record codec probe 51204130088 | REM_008_5_RETIREMENT_2026-12-22 |
| `ab892df9f54ee2807630a7a762e4de7e8235cabb` | docs-only | 6/6 | Pack inputs on Windows and macOS 51204682007, Rust workspace 51204682033, Platform shells 51204682091, Android FFI bridge 51204682113, Android Rust ABI qualification 51204682222, Android record codec probe 51204682253 | REM_014_3_CREDITS_AND_FIXTURES_2026-12-22 |
| `57d045a5bde41c79bdd66c455c4d8c9d91a5ae4f` | code/test | 4/4 | Android FFI bridge 51301376386, Android install smoke 51301376466, Rust workspace 51301376516, Platform shells 51301376520 | none (queried 2026-12-23) |
| `34dd8e8dc086645bd371fa60662b654469476cf5` | code/test | 7/7 | Android FFI bridge 51306783676, Android Rust ABI qualification 51306783784, Pack inputs on Windows and macOS 51306783796, Rust workspace 51306783827, Platform shells 51306783869, Android record codec probe 51306783922, Desktop Windows and macOS 51306806705 | REM_008_5_RETIREMENT_2026-12-22 |
| `62f707d5945c7cb8f7bef8ac77d942733938f5a5` | code/test | 3/4 | Android install smoke 51307318613, Android FFI bridge 51307318641 **failure**, Platform shells 51307318714, Rust workspace 51307318810 | none (queried 2026-12-23) |
| `c19a024806fcb1a91289a2947076f8c5b67f8931` | code/test | 3/4 | Platform shells 51315648592, Android FFI bridge 51315648602 **failure**, Rust workspace 51315648627, Android install smoke 51315648889 | none (queried 2026-12-23) |
| `d79328404d2f9a1215b8ae94c931062e26bbee3e` | code/test | 4/4 | Desktop launch smoke 51316549053, Platform shells 51316549062, Rust workspace 51316549092, Desktop Windows and macOS 51316549770 | none (queried 2026-12-23) |
| `2adc3cacfc77eb8e5ab09da23b64086f3267fb1d` | code/test | 7/7 | Android FFI bridge 51321051788, Platform shells 51321051838, Rust workspace 51321051840, Android install smoke 51321051851, Android FFI bridge 51349447198, Android FFI bridge 51349461430, Android FFI bridge 51349476873 | none (queried 2026-12-23) |
| `c31d437fb97555fa6713531a5bc81cfee49cef9f` | docs-only | 7/7 | Platform shells 51371015709, Android record codec probe 51371015728, Pack inputs on Windows and macOS 51371015740, Android FFI bridge 51371015784, Rust workspace 51371015785, Android Rust ABI qualification 51371015786, Desktop Windows and macOS 51371109101 | REM_008_5_RETIREMENT_2026-12-22 |

Code heads in this table are their own tested implementation: REM-008.5 shard reader removal is `34dd8e8d`, the image viewer fix is `62f707d5`, the dark-mode image backing is `d7932840`, and the emulator timeout diagnostics are `8c185069`, `57d045a5`, `c19a0248` and `2adc3cac`.

### Failures and re-runs on these heads

| Head | What failed | Disposition |
| --- | --- | --- |
| `482a5d78` | Android FFI bridge 50910095350: corrupt NDK download, then on re-run `SavedContentUiTest.bookmarkingAndOpeningHistoryReturnToTheReader` | Recorded in REM_013_3; test race fixed at `7a843d62` (ANDROID_BOOKMARK_TEST_RACE_2026-12-21) |
| `9d177d52` | Android FFI bridge 51056299720, first attempt, same bookmark test; passed on re-run | Recorded in REM_014_SAVE_FROM_PACKS |
| `7f021adb` | Android FFI bridge 51047263740: touch-target check | Fixed at `5573bd4c` |
| `134c77c6`, `b46449ef` | Desktop Windows and macOS (Windows) 51069740331, 51075275207; Rust workspace 51075275187 | Fixed by `55d4dcf8` (REM_002_5 GUI/CLI) |
| `f13bec03` | Rust workspace 51072513675: JUnit signature check | Fixed at `8ffb079d` |
| `13e01a39` | Android FFI bridge 51176787661: restored-bookmark scroll timing | Fixed at `8dab20ed` |
| `97d3c6de` | Android FFI bridge 51200962782: `ReaderRestoreUiTest.recreationKeepsTheOpenChatAndItsQuestion` | Flake; not reproduced on the A54 (REM_016_3 Android). Diagnostics added at `57d045a5`, `c19a0248` |
| `ab892df9` | Android FFI bridge 51204682113, first attempt, 2 of 94; passed on re-run | Recorded in REM_014_3 credits doc |
| `62f707d5` | Android FFI bridge 51307318641, both attempts: first `PackImagesUiTest` (2 tests) and `VolumeArrivesLaterUiTest`, then `PackSaveUiTest.aPackArticleIsSavedWithWorkOfflineOn` | **Not recorded in any evidence doc.** The same workflow passed on the later `2adc3cacfc77eb8e5ab09da23b64086f3267fb1d`, which contains the fix |
| `c19a0248` | Android FFI bridge 51315648602: `OfficialPacksUiTest.theDisclosureComesFirstAndOfflineModeBlocksTheRequest` | Diagnostics added at `2adc3cac`, which passed, as did three manual repeats (51349447198, 51349461430, 51349476873) |

Also, `f8492dc828cab76e34ef6be206101cabc9f4aa48` (docs-only, desktop update record) had Platform shells 51308716934 fail while Robolectric was downloading an artifact (`MavenArtifactFetcher`, `IOException`). It was not re-run and qualifies nothing.

### Evidence docs added or changed

| Doc | REM items | Exact-head CI |
| --- | --- | --- |
| REM_002_5_WIKIDATA_EDIT_LINK_2026-12-21, REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22 | 002.5 | `87d8a03b`; `55d4dcf8` |
| REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21 | 002.5 | none in the doc. Its commit `98f7c3a6c60588c3363fb355a6fb4a96fcaf3aec` had Desktop Windows and macOS 50817341067 fail; `6365394a66550824d5e3884c1e431eba03742ae7` passed 6/6 |
| REM_008_4_MIXED_LIBRARIES_2026-12-22 | 008.4 | `232723a2` |
| REM_008_5_RETIREMENT_2026-12-22 | 008.5 | `e904d220`, `34dd8e8d`, `c31d437f` |
| REM_009_3_INTERRUPTED_IMPORTS_2026-12-22 | 009.3 | `f13bec03` (failed), `8ffb079d`, `23318514` |
| REM_009_4_A54_LIBRARY_MOVE_2026-12-21 | 009.4 | `c16f3bd3` |
| REM_009_5_FAILURE_COVERAGE_2026-12-22 | 009.5 | `7518c619` |
| REM_013_3_IMAGE_CACHE_CLEANUP_2026-12-21 | 013.3 | `971e4cb5`, `482a5d78`, `0ae81539` |
| REM_013_4_REBUILD_AND_RESUME_2026-12-20 | 013.4 | `52d3277b`, `1376d638`, `232723a2` |
| REM_014_SAVE_FROM_PACKS_2026-12-22, REM_014_3_VISUALS_EVIDENCE_2026-12-20 | 014, 014.3 | `ffa8a478`, `9d177d52`, `c3eb9c5b`, `16018f7d` |
| REM_014_3_CREDITS_AND_FIXTURES_2026-12-22 | 014.3 | `ab892df9` (test `d9366dfa`) |
| REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22 | 015.5 | `4e787433` |
| REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21 | 016.3 | `0a6b6a62` |
| REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22 | 016.3 | `7f021adb` (failed), `5573bd4c`, `8dab20ed`. None recorded for the viewer fix `62f707d5` |
| REM_017_3_FIRST_SEARCH_WARM_2026-12-21 | 017.3 | `6556aabe` |
| REM_017_3_INDEX_MERGE_2026-12-21 | 017.3 | none in the doc. `a11f63ee33959b9dc921b406c8c25e3046a891b1` 8/9 (Desktop Windows and macOS 50832540828 failed); `f25ae342f7049a0640bf08456aae9c12a844db62` 6/6. APK SHA-256 `c9b64e95...` and `319237e0...` |
| REM_017_3_FIRST_SEARCH_PROFILE_2026-12-21 | 017.3 | none in the doc; `01d5a1ab76806f90f64aeb323fa6d6d0802d169b` 6/6 |
| REM_017_4_STARTUP_MEASUREMENTS_2026-12-21 | 017.4 | `272b856d` (this settles the "not confirmed" `272b856d` row above: a code commit, 4/4) |
| REM_018_1_CODE_DOCS_2026-12-21 | 018.1 | none in the doc; `4c1e35bfc0ff442ed310892a91d274ab7b9359f8` 3/3 |
| REM_018_2_DESKTOP_PRIVACY_TESTS_2026-12-21 | 018.2 | none in the doc; `ce80eecab1fa0cdab8df3e11bd833e0266bd1295` 4/4 |
| REM_018_2_REQUIREMENTS_REGISTER_2026-12-22, REM_018_3_STATUS_DISCREPANCIES_2026-12-22 | 018.2, .3 | none in the docs; pushed under `07f7a799f894eb81ebce91d6d79c0287508bc4bc`, 2/2 |
| REM_018_2_WORK_OFFLINE_CANCELS_2026-12-21 | 018.2 | `2ee94da5`, `0ae81539`, `05735d85` |
| REM_019_1_RELEASE_CANDIDATES_2026-12-20 | 019.1 | packaging CI as above (50755755865, `272b856d`). The desktop update sections are manual runs with no CI of their own |
| REM_019_1_OWNER_INSTALL_CHECKLIST_2026-12-23 | 019.1 | checklist only (decision 18h); no result yet |
| REM_019_4_LICENCE_BRANDING_REVIEW_2026-12-21 | 019.4 | `6556aabe` |
| TRUST_002_TRUST_STATUS_QUALIFICATION_2026-12-21 | TRUST-002 | `6ec943e6` |
| ANDROID_BOOKMARK_TEST_RACE_2026-12-21 | test fix | `7a843d62` |
| OWNER_DECISIONS_2026-12-18 | 18a–18h | decisions only |

### REM-019.1 desktop update digests

AppImages built locally and not kept in the repository; SHA-256 as recorded in the release-candidates doc.

| Check (2026-12-23) | Previous | Newer |
| --- | --- | --- |
| Small test library (recorded at `f8492dc828cab76e34ef6be206101cabc9f4aa48`) | `272b856d`, `4a8f450dd0e0a7a73f4a9e50a4dbbbb35f73f71af3defe11569342d48f882a8c` | `ab1490e5`, `20b2390dfe1eab80365f5fb5601a5f325da1e93ee350f4256ef0257a2c10e41b` |
| Official chemistry packs (recorded at `2939e21bb8d54ce98b760cae77c70b7b46a214fc`) | `272b856d`, `9f361f436fcae63fa031c61dd901ea143f2cdd056df4fd204cc2cba1761e9adb` | `7b2e0da7`, `8aea30ae96499d324907b3f672e34aeda4f7153201630c7e902a315117d8326e` |

## Update 2026-12-23 (evening)

Added on master after `78e120dafd98b54730d17a823d018aee09301079`. Everything above is kept as written. This section covers the morning pass `9637d0cad360447422d2f63464efebb8cc71b411` and the 31 commits after it, up to `78e120da`. It changes no code and ticks nothing.

**Method.** Each commit was listed with `gh run list --commit <full SHA> --json name,databaseId,status,conclusion,event` on 2026-12-23; failed runs were looked up with `gh api .../actions/runs/<id>/jobs`. Docs-only was checked by listing each commit's files (`git show --name-only`): every commit not marked code below changes only `docs/`. Counts are runs that concluded `success` out of runs on that exact head; hand-started (`workflow_dispatch`) runs are counted and marked.

**Limits of this pass.**

- The `gh` token on the development computer was found invalid during this pass. The run lists above were read without authentication, until GitHub's limit for unauthenticated clients (60 requests an hour) was reached. Because of that, the older heads were **not** re-checked; the "Older receipts lost" note above is the latest check of them.
- Logs of the failed runs could not be read: downloading a job log needs an authenticated client. The failed step is known from the job record; the cause is stated only where an evidence doc already records it.

### Code commits and the head their CI is on

| Code or test commit | Work | Ran CI itself | Docs-only head that recorded it | Exact-head CI |
| --- | --- | --- | --- | --- |
| `6678fda37e5b163db9f5bfb0591ec0804af932a4` | REM-015.5 tests (full-text toggle, failed on-device model) | no; pushed with its doc | `2f8a98668fc61f00351497a526941d1a1579aec7` | 6/8 on `2f8a9866`: **Android FFI bridge and Pack inputs failed**. Not recorded in the REM-015.5 doc |
| `0c0a9b4e37d3f937229fc11bd9f3703e459fac15` | reader: open a saved article by exact title | yes | none (handoff notes only) | 9/10 (one hand-started): **Pack inputs failed** |
| `455768c4c4c9ec789843f19b73a221f110b9958d` | reader: micro periodic table as small cells | yes | none (handoff notes only) | 6/6 (one hand-started) |
| `c262b75c`, `de528a75`, `dab3a083`, `b814f049` (tests); `e5dc8e7b`, `ad7cc779`, `265be92c` (fixes) | REM-016.3 desktop keyboard pass | no; pushed together | `1cd65e3829e51514b75da36c346c07a44d29f8cb` | 3/5 on `1cd65e38`: **Desktop Windows and macOS failed twice** (Windows, CRLF test defect) |
| `d02260222e864f4dd81a9fcac46a8f4af0be8937` | REM-016.3 test fix (`/\r?\n/`) | yes | `12fdc8231b6c5797d79c742547c0522236360ebc` | 5/5 (one hand-started) |
| `2475ed6956f5100ef677e8be022096aaac586034` | converter: version above a pre-versioning registry (REM-007 scope, found under REM-019.3) | yes | `ce747a1869546ccd3b9b5768717075dd42b3d949` | 4/5 (one hand-started): **Pack inputs failed** (missing test model, recorded in REM_019_3) |
| `6b0c5bf99f0ad09cc2286e0d3b6b9b95a9c704c5` | CI: fetch the test chat model for Pack inputs | yes | `aa8fd33dba2df9cc183c8a098802896010404e91` | 3/3 |
| `1c3b1a6e261aadf52b6871e0e23708620f2959a4` | `wiki-pack add-image-map` | yes | `189f8081e46f681bc1719ac3283eb897d5326e42` | 5/5 (one hand-started) |

`1c3b1a6e` is the first head that contains all of today's code and on which every workflow that ran passed (Rust workspace, Pack inputs, Android FFI bridge, Platform shells, Desktop Windows and macOS). The path-filtered workflows Desktop launch smoke, Android install smoke, Android Rust ABI qualification and Android record codec probe did not run there.

### Exact-head CI records

| Head | Head is | Passed | Workflows and run IDs | Recorded in |
| --- | --- | --- | --- | --- |
| `9637d0cad360447422d2f63464efebb8cc71b411` | docs-only (morning REM-018 pass) | 2/2 | Rust workspace 51381666856, Platform shells 51381666979 | this section |
| `2f8a98668fc61f00351497a526941d1a1579aec7` | docs-only on `6678fda3` | 6/8 | Desktop launch smoke 51385031317, Platform shells 51385031162, Android install smoke 51385031266, Android FFI bridge 51385031271 **failure**, Pack inputs on Windows and macOS 51385031291 **failure**, Rust workspace 51385031344, Android Rust ABI qualification 51385031222, Desktop Windows and macOS 51385031258 | none |
| `0c0a9b4e37d3f937229fc11bd9f3703e459fac15` | code | 9/10 | Android install smoke 51385668902, Android record codec probe 51385668785, Rust workspace 51385669000, Desktop Windows and macOS 51385668807 and 51385667796 (hand-started), Pack inputs on Windows and macOS 51385668923 **failure**, Android FFI bridge 51385668946, Android Rust ABI qualification 51385669018, Platform shells 51385668960, Desktop launch smoke 51385669040 | HANDOFF_2026-12-22_LATE (fix only, no CI) |
| `455768c4c4c9ec789843f19b73a221f110b9958d` | code | 6/6 | Rust workspace 51388020407, Android FFI bridge 51388020418, Desktop Windows and macOS 51388020347 and 51388018158 (hand-started), Desktop launch smoke 51388020193, Platform shells 51388020593 | HANDOFF_2026-12-22_LATE |
| `1cd65e3829e51514b75da36c346c07a44d29f8cb` | docs-only on the keyboard pass | 3/5 | Desktop Windows and macOS 51388701663 **failure** and 51388791620 (hand-started) **failure**, Desktop launch smoke 51388699730, Platform shells 51388699319, Rust workspace 51388701076 | REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21 |
| `c017fd17075e5081db42ad6ecdb13c9540d46de0` | docs-only (handoff) | 2/2 | Platform shells 51389163070, Rust workspace 51389163054 | this section |
| `d02260222e864f4dd81a9fcac46a8f4af0be8937` | test | 5/5 | Rust workspace 51392005297, Platform shells 51392005398, Desktop Windows and macOS 51392005338 and 51392003964 (hand-started), Desktop launch smoke 51392005259 | REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21 |
| `be63b4476c280285e3059e61d47f88b794518d18` | docs-only (owner ticks 009.4, 013.4) | 2/2 | Rust workspace 51392947510, Platform shells 51392947805 | this section |
| `2069be47ba775bf153b2a5b338c027aef7c57eba` | docs-only (owner tick REM-002) | 2/2 | Platform shells 51393909265, Rust workspace 51393909167 | this section |
| `8ae96d8b738d181c3628489db1f3de12d481e998` | docs-only (owner tick 014.3) | 2/2 | Rust workspace 51394047858, Platform shells 51394047623 | this section |
| `573237846796d01d77506977a67b44be25aad997` | docs-only (owner tick REM-014) | 2/2 | Platform shells 51394099906, Rust workspace 51394099964 | this section |
| `12fdc8231b6c5797d79c742547c0522236360ebc` | docs-only | 2/2 | Rust workspace 51396757009, Platform shells 51396756897 | this section |
| `2475ed6956f5100ef677e8be022096aaac586034` | code | 4/5 | Android FFI bridge 51399182805, Platform shells 51399181948, Rust workspace 51399182458, Pack inputs on Windows and macOS 51399181694 **failure**, Desktop Windows and macOS 51399179410 (hand-started) | REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23 |
| `ce747a1869546ccd3b9b5768717075dd42b3d949` | docs-only | 2/2 | Platform shells 51400112593, Rust workspace 51400112504 | this section |
| `6b0c5bf99f0ad09cc2286e0d3b6b9b95a9c704c5` | CI workflow | 3/3 | Pack inputs on Windows and macOS 51403691455, Rust workspace 51403691651, Platform shells 51403691982 | REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23 |
| `d801de65d3f9179bb5272fe7e76cee30f89a116d` | docs-only | 2/2 | Rust workspace 51403741299, Platform shells 51403741306 | this section |
| `aa8fd33dba2df9cc183c8a098802896010404e91` | docs-only | 2/2 | Platform shells 51407324279, Rust workspace 51407324250 | this section |
| `b55455c320cbb4ea8650578bd526b12b21932d5b` | docs-only | 2/2 | Rust workspace 51411313241, Platform shells 51411313178 | this section |
| `1c3b1a6e261aadf52b6871e0e23708620f2959a4` | code | 5/5 | Platform shells 51413313301, Desktop Windows and macOS 51413312612 (hand-started), Pack inputs on Windows and macOS 51413313287, Rust workspace 51413313346, Android FFI bridge 51413313427 | REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23 |
| `2d0d25b07b08941a863f24bcefcf38fa94f87fdd` | docs-only | 2/2 | Platform shells 51415263275, Rust workspace 51415263061 | this section |
| `ad4785f4b3885a1270a58283dd0520dc8b7902dd` | docs-only | 2/2 | Platform shells 51415884099, Rust workspace 51415884315 | this section |
| `189f8081e46f681bc1719ac3283eb897d5326e42` | docs-only | 2/2 | Platform shells 51417258220, Rust workspace 51417258328 | this section |
| `9887774c1df5e2afc0f8f7c7d11cfce9cbb70b6e` | docs-only (handoff) | 2/2 | Platform shells 51423093911, Rust workspace 51423093746 | this section |
| `78e120dafd98b54730d17a823d018aee09301079` | docs-only (handoff ETAs) | 2/2 | Platform shells 51423593545, Rust workspace 51423593466 | this section |

No run of its own: `6678fda3`, `c262b75c`, `de528a75`, `dab3a083`, `b814f049`, `e5dc8e7b`, `ad7cc779`, `265be92c` (each pushed under a later head, named above).

### Failures on these heads

| Head | What failed (failed step) | Disposition |
| --- | --- | --- |
| `2f8a9866` | Android FFI bridge 51385031271, job `android-ffi-bridge`, step "Run Rust bridge instrumented tests on API 35 emulator". It was the first head with `ChatReviewFullTextUiTest` and the new required count `OK (95 tests)` | **Not recorded in any evidence doc; cause not read** (log needs authentication). The next head `0c0a9b4e`, which does not touch Android tests or that workflow, passed the same workflow (51385668946), so the new count passed there. Not re-run on `2f8a9866` |
| `2f8a9866`, `0c0a9b4e` | Pack inputs on Windows and macOS 51385031291, 51385668923, both systems, step "Downloads, interrupted imports and mixed libraries" | **Not recorded in any evidence doc.** Same step and systems as the `2475ed69` failure, whose cause REM_019_3 records: the new REM-015.5 test (`6678fda3`) needs `models/test-stories260K.gguf`, which that workflow did not download. That this is the same cause is an inference: the logs were not read. Fixed in the workflow at `6b0c5bf9` (3/3) |
| `1cd65e38` | Desktop Windows and macOS 51388701663, 51388791620 (Windows only) | Test defect (stylesheet split on `"\n"` under CRLF), recorded in REM_016_3 desktop; fixed at `d0226022` (5/5) |
| `2475ed69` | Pack inputs on Windows and macOS 51399181694 | Recorded in REM_019_3 (missing test model); fixed at `6b0c5bf9` |

### Evidence docs added or changed

| Doc | REM items | Tested commits | Exact-head CI in the doc | Digests and data |
| --- | --- | --- | --- | --- |
| REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22 (section "Two test gaps closed") | 015.5 | `6678fda3` | **none.** The section still says the instrumented test "was compiled locally, not run" | synthetic fixture `fixtures/synthetic/wpack/android-long-passage.wpack` with its provenance sidecar |
| REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21 (keyboard pass) | 016.3 | `e5dc8e7b`, `ad7cc779`, `265be92c`, test fix `d0226022` | `1cd65e38` (3/5, failure recorded), `d0226022` (5/5) | screenshots not committed (development-computer scratch) |
| REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23 (new) | 019.3; also 007.2 (defect), 013.1 | `2475ed69`, `6b0c5bf9`, `1c3b1a6e` | all three, failures recorded | SHA-256 of all 49 version 2 article packs (7 chemistry, 16 earth and space, 26 core) in the doc and in `series-v2-chemistry.sha256`, `series-v2-earthspace.sha256`, `series-v2-core.sha256` beside the packs on the build card; signing key id `ee24d083334a607f`; registry versions |
| DEVELOPMENT.md | 018.1 (docs currency) | `add-image-map` usage line, added with `1c3b1a6e` | (covered by `1c3b1a6e`) | |
| WIKIPEDIA_AI_READER_REMEDIATION_TODO.md | 002, 009.4, 013.4, 014, 014.3 | owner ticks `be63b447`, `2069be47`, `8ae96d8b`, `57323784` | each 2/2 (docs-only) | |
| HANDOFF_2026-12-22_LATE, HANDOFF_2026-12-23 | — | name `0c0a9b4e`, `455768c4` with CI for `455768c4` only | | |

### Artifacts and records that are no longer available

Gap 9 above said the raw data on the build card was not durable. The disk clean-up of 2026-12-23 (owner's OK, recorded in HANDOFF_2026-12-23) removed some of it:

| Removed | Evidence doc that cites it | What is left |
| --- | --- | --- |
| `scratch/rem-007-1/`, `scratch/rem-007-2/`, `scratch/rem-007-3/` on the build card (input `SHA256SUMS`, converter reports, verbatim CLI output, test libraries, registries) | REM_007_1, REM_007_2, REM_007_3 ("Build card `scratch/rem-007-*`") | The verbatim output quoted in each doc; the permanent tests in `convert_v2/tests.rs` |
| `scratch/a54-transfer-2026-12-17/` (including `earthspace-verify.txt`) | REM_013_1 (earth and space row) | The result as stated in REM_013_1 |
| `enwiki-20261101/rem013-4-rebuild` on the card | REM_013_4 (rebuild comparison) | The comparison counts and digest prefixes quoted in REM_013_4 |
| The 12 December chemistry article packs and the 14 December earth-and-space article packs (version 1 of the official v2 series), deleted once their version 2 replacements verified | REM_013_1 (v2 table), REM_019_1 (chemistry update check) | Copies installed on the A54 until the pending import retires them; maths, physics, CS and biology version 1 stay in `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` |
| v1 job outputs for maths, physics, CS and biology (already gone, now confirmed by REM_019_3) | REM_013_1 | Job folders, definitions and manifests in `data/science-series/` |

Also not durable:

- **The official registry**, which decides every future version number, is `tmp/series-v2/registry.json` in the main checkout (gitignored scratch), with copies beside the packs in `series-v2-core-2026-12-23` and `series-v2-earthspace` on the card. Earlier registries are kept beside it (`registry.2026-12-14.json`, `registry.before-map-2026-12-23.json`). No copy is in the repository or the backup folder.
- **The maths, physics, CS and biology image volumes** (14 volumes, 12.5 GB) exist only in `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` and on the A54. They are not on the card.
- **Scratch libraries** used for the upgrade checks in REM_019_3 were not kept; the row counts are in the doc.
- **The logs of the failed runs** 51385031271, 51385031291 and 51385668923 were not read (see "Limits of this pass"). The runs were still listed on 2026-12-23.
