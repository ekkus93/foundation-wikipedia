# REM-009.1 — Process-kill boundaries for the current library (2026-12-18)

**Remediation ID / requirement:** REM-009.1 / [R-009](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-009). **Exact tested code:** `4579c996` (`crates/wiki-store/src/library/tests/kill.rs`, registered from `library/tests.rs`).

## Harness

The `wiki-store` unit-test binary re-executes itself as a child (`library::tests::kill::kill_child`, a no-op in ordinary runs). The child repeats one `Library` operation and announces its first completed operation. The parent then SIGKILLs it after a staggered delay (`700 µs × (kill mod 8) + 137 µs × kill`), 12 times per operation. After each kill the parent reopens the library as an app does at launch and audits what a reader sees.

After every kill, every reopen must also show:
- no staging left in `incoming/`;
- no `saved_files` row left (nothing pending or released);
- exactly one file in `saved-objects/` per `saved_objects` row.

| Test | Child repeats | Audit after each kill |
| --- | --- | --- |
| `a_killed_install_or_removal_leaves_only_whole_readable_packs` | install numbered custom packs; every third, remove the previous one | every listed pack is `ready` and its article reads; one `.wpack` per listed pack; search `Ready` |
| `a_killed_official_supersede_leaves_exactly_one_readable_version` | install successive signed official versions of one family | exactly one version is listed and `ready`, and it never goes back; its revision reads; one search hit; one pack file |
| `a_killed_custom_replacement_leaves_exactly_one_readable_version` | install successive custom versions, each naming the previous for replacement | same as above |
| `a_killed_restore_leaves_the_pack_ready_or_missing_never_damaged` | delete the pack file, `verify_files`, re-import the same pack | the pack is `ready` (file present, reads, searches) or `missing` (file absent, nothing read or searched). Never damaged or untrusted. Both states were observed. Re-importing restores it afterwards. |
| `a_killed_save_or_removal_leaves_every_listed_save_readable_and_no_orphans` | save articles over 16 pages with shared images; every fifth, remove one | every listed save opens at its recorded revision, and all its images read |
| `a_killed_migration_keeps_every_save_readable_and_finishes_later` | migrate 800 old-layout saves (batches of 64) | every save reads, from the store if its row is committed, otherwise from the old layout. The moved count never decreases, and at least one kill must land mid-migration (12 of 12 did). A final run moves all 800, and no old saves remain. |
| `a_killed_search_rebuild_keeps_the_published_index_answering` | rebuild the search index repeatedly | the deep check is `Ready`, and every query returns the same answers as before |

These are distinct from the retired v1 harnesses (`tests/pack_install_kill_harness.rs`, `tests/activation_kill_harness.rs`), which exercise the snapshot store REM-008.5 will retire. They test abrupt process death only, not power loss, which stays with REM-009.5 and the owner's STORE-002/003 gate.

## Results

**No product defect found:** all eight tests pass locally and in CI.

**Two harness mistakes, corrected before commit:**
- The first draft expected a custom pack to retire its older version. By design (`Library::install`), a custom pack replaces only the packs the caller names. Official supersede and named custom replacement are now tested separately.
- The first migration run finished inside the first child, so the kills landed after it was done. The harness now uses more saves and fails unless a kill lands mid-migration.

## CI

Exact head `4579c996241399a85f3954739916bacad7b3b0a9`, all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50272823201 |
| Platform shells | 50272823199 |
| Android FFI bridge | 50272823316 |
| Android Rust ABI qualification | 50272823090 |
| Android record codec probe | 50272823146 |
| Android install smoke | 50272823117 |
| Pack inputs on Windows and macOS | 50272823278 |

## Remaining

- Kill points come from timing, not instrumented boundaries, so a narrow window may be missed in a given run.
- These cover the core library only. Process kills in the desktop and Android shells (folder imports, WorkManager) belong to REM-009.3.
- REM-009.2 (injected ENOSPC, short writes, sync/rename failures) is separate. Only the database-full cases exist so far (REM-008.4 follow-up).
