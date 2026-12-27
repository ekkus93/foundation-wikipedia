# REM-022: space after removals, old and new build

27 December 2026. Follow-up to the anomaly in [the A54 old and new build comparison](REM_022_A54_OLD_VS_NEW_READS_2026-12-27.md): after removing the same ten packs, `library.sqlite` shrank with the old build (`dec70336`) and not with the new one (`16c39445`). Computer only; no phone run. No checklist box is ticked.

## Verdict

- **Not a regression from the read connections** (measured). On the same sequence the old and new store have the same `page_count` and `freelist_count` after every removal, install and merge.
- **Why the phone figures differed** (inferred from the arm's logs): the new build's merge after the removals never reached the step that gives space back before the reinstall used that space.
- **A separate, older defect in both builds** (measured, fixed): pages given back stayed in the file until a later checkpoint or a close.

## Where space is given back

A removal (`Library::remove`) deletes rows and marks its search entries deleted; freed pages go to SQLite's freelist. Only `reclaim_free_pages` (`library/schema.rs`) shortens the database, and only the end of `merge_search_index` calls it. It releases, in steps of 512 pages, what is free beyond the larger of 64 MiB and a sixteenth of the file. A merge that is stopped releases nothing; errors are returned (the apps then try again after the next change or open).

So a file can rightly stay the same size:

- less than the threshold is free: removing ten packs from a fully merged index frees little, because FTS5 keeps the deleted entries until 40% of a segment is deleted;
- the merge was stopped or the process killed before its end.

## Measurements

49 version 3 packs installed with the old build and merged. Then the same sequence with each build, on a copy of that library, with a second thread searching and opening articles every 200 ms. Pages are read from the database and its log, file size from the file system. Bytes of `library.sqlite` / `page_count` / `freelist_count`:

| Step | Old (`dec70336`) | New (`ad083548`) | New with the fix |
|---|---|---|---|
| Start | 1,226,309,632 / 299,392 / 4,941 | the same | the same |
| Remove 10, merge (0 steps) | 1,226,309,632 / 299,392 / 9,791 | the same | the same |
| Reinstall the 10, merge (117 steps) | 1,437,093,888 / 350,853 / 2,797 | the same | the same |
| Remove the same 10, merge (1 step) returns | **1,437,093,888** / 308,961 / 19,310 | **1,426,595,840** / 308,961 / 19,310 | 1,265,504,256 / 308,961 / 19,310 |
| Library closed | 1,265,504,256 / 308,961 / 19,310 | the same | the same |

- Both builds, fresh copy: remove 10, ask the merge to stop after 100 steps (it had none to do), reinstall: the reinstall filled the free pages first and the file grew only past them.
- The log was 30 to 90 MB during these runs, at some steps larger in the new build; it did not change what was released.
- Before the fix, the merge returned with `page_count` × 4,096 = 1,265 MB and the file still at 1,427 to 1,437 MB. The reclaim writes too little to start a checkpoint (8,192 log pages), and the apps do not close the library.

## The phone run

From the arm's samples (`tmp/rem022-ab/`, not committed), new build:

- The harness waited for the app's processor use to stay under 0.5 CPU-seconds in 10 s. A merge waiting on the card can be that quiet. The app's written bytes were still rising when the harness killed it at 05:02:31 and 05:09:25, and rose by 60 MB in the half minute before the Install tap (05:17:28).
- The batch install stops the merge. The reinstall used the free pages, and the merge after it had nothing left to give back.
- The old arm paused for six minutes among its removals (a harness failure). Its file shrank in steps during that pause and again after its removals, so its merge got to the end.
- The arms also started from different indexes: the old arm's ten packs had just been installed by the new arm. Recently installed packs sit in segments of their own, which removal empties and the merge drops.

This was not reproduced on the phone, and the app logs no line when a merge ends.

## Fix

`reclaim_beyond` ends with a `wal_checkpoint(PASSIVE)` when it released any page. A passive checkpoint holds back no read and no lock file or `-shm` file changes, so ADR 0015 is unaffected. Cost: one checkpoint (two syncs, and copying the last steps' pages) per merge that released something; none for a settled library. If a read that began before the last step is still running, the file gets shorter at a later checkpoint.

Test: `given_back_pages_leave_the_file_at_once`, committed failing first (16,584,704 bytes before and after the reclaim).

## Checks

On the fix, on this computer:

- `cargo fmt --check`, `clippy -D warnings` and `cargo test --workspace`: 1,889 passed, 12 ignored. Script tests: 706 passed. Fixture provenance verified.
- Kill sweep, long mode (`WIKI_KILL_SWEEP=long`, release, `sweep::`, every operation, both index layouts): 4 tests passed, 1 ignored (it needs real packs), 9,754 s on a busy machine. Step and recovery kills were the same in number as in [the reads during writes run](REM_022_READS_DURING_WRITES_2026-12-26.md) (401 and 697; 392 and 639). No kill point falls inside the new checkpoint, which is SQLite's own, like the one the log bound makes.

## Phone check

With the library on the card: remove several recently installed packs, then leave the app open until its written bytes (`/proc/<pid>/io`, `wchar`) have not moved for a minute, not only until the processor is quiet. `library.sqlite` should then be smaller if more than 64 MiB (or a sixteenth) was free, without restarting the app.

## Noticed and left alone

- The long merge after removals: `merge_search_index` sets `usermerge=2`, so it joins any two segments of a level however large, and the cost follows the index's layout, not the amount removed (from the code; the phone's index was not examined). The fully merged library here needed 0 and 1 steps.
- The merge ends without a log line in the apps, which is why the phone run cannot say when it finished.
