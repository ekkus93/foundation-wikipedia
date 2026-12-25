# REM-009.5: crash recovery of the new write path and schema 8 (2026-12-24)

The write path ([REM-021.3](REM_021_3_INGEST_WRITE_PATH_2026-12-24.md)) and schema ([REM-021.4](REM_021_4_SCHEMA_COMPACTION_2026-12-24.md)) changed after the earlier crash work ([REM-009.1](REM_009_1_LIBRARY_KILL_HARNESS_2026-12-18.md), [.2](REM_009_2_FAULT_INJECTION_2026-12-18.md), [coverage](REM_009_5_FAILURE_COVERAGE_2026-12-22.md)). This tests the claim that crash safety is unchanged, on a Linux host, by killing the process. **No checklist box is ticked**, and the power-loss decision in REM-009.5 is still open.

**Result: no crash-safety defect found, and no product code fixed.** Three behaviours worth knowing are listed under [Observed](#observed).

## Harness

`crates/wiki-store/src/library/tests/sweep.rs`, an extension of `kill.rs`. A child (the test binary again) runs one operation on a copy of a base library and is ended:

- **at named steps:** before each write, sync, rename, directory sync, removal and commit (`fault::arm_kill`, which aborts);
- **during recovery:** after such a kill, before each step of the next open;
- **at random times:** SIGKILL (TerminateProcess on Windows) after a delay drawn with splitmix64 from the seed and the operation's name. The delays repeat with the seed; where they land depends on the machine.

After every kill the parent opens the library and requires:

- its state (every authoritative table with packs named by digest, sampled reads through the API, every match of fixed queries) to equal one of the states the operation passes through when not killed, so no pack is half there;
- ready packs to pass `verify_files`, saved articles and their images to read;
- `PRAGMA integrity_check`, `foreign_key_check` and FTS5 `integrity-check` to pass, search entries to match the articles that claim them, no staging pack, rebuild table, stray pack file, saved object, `incoming/` file or migration file to be left;
- the rest of the operation, repeated, to reach the unkilled end state, and (synthetic packs) a rebuild then to give the same ranked results as a rebuild of the unkilled library.

Operations: install, adopting install (`install_file`), image volume, official update, custom replacement, batch of three installs with the merge, removal, merge, search rebuild, repair of a damaged index, restore of a missing pack, and the version 6 to 8 migration (the open itself). Synthetic packs hold 30 to 330 articles, the volume 2,100 images, so staging takes two batches.

Test-only additions to the library: the step trace in `fault.rs`, `fault::hit` before each merge and page-release step, and the log lengths after each `FULL` commit (`FLUSH_LOG`), used below. All are compiled out of the apps.

## Running it

An ordinary `cargo test` runs a short sample (update and removal, a few steps and one timed kill each, plus the log cuts of an update): about half a minute in a debug build on the host.

```
WIKI_KILL_SWEEP=long cargo test --release -p wiki-store --lib sweep:: -- --test-threads=1 --nocapture
# WIKI_KILL_ITERS (default 200), WIKI_KILL_SEED (default 24301), WIKI_KILL_OPS=a,b
# WIKI_KILL_STEPS (cap on non-write steps), WIKI_KILL_WRITE_STEPS (default 40)
```

The real-pack test is `#[ignore]`d; its documentation comment names the variables.

## Runs

Seed 24301, release build, Linux (ext4), loaded host. **Every run below passed.**

### Kills, synthetic packs

"Steps" is step kills made of the steps the operation has (all writes beyond the cap of 40 are sampled by kind); "recovery" is kills during the open after a step kill. Each row had 200 timed kills with one index file and 100 with the index apart.

| Operation | Steps | Recovery | Repairs needed, index apart |
|---|---|---|---|
| install | 50/50 | 95 | 4 |
| adopt | 10/10 | 11 | 1 |
| volume | 47/2126 | 92 | 0 |
| update | 43/43 | 79 | 0 |
| replace | 41/41 | 76 | 3 |
| batch | 70/2221 | 131 | 7 |
| remove | 2/2 | 1 | 2 |
| merge | 2/2 | 0 | 0 |
| rebuild | 4/4 | 0 | 0 |
| repair | 4/4 | 0 | 94 |
| restore | 29/29 | 29 | 1 |
| migrate | 9/9 | 58 | not run apart |

No run with one index file needed a repair. That is 2,400 timed kills with one file and 1,100 with the index apart.

The long runs were built on `8f725134`. `8e085b99` (REM-021.6, a change to how installs discard staging rows) landed during them, so install, adopt, update, replace and batch were run again on `c6a21536` with one index file: the same step and recovery counts and 200 timed kills each (1,000 more), all passing.

### Log cuts

Database states audited, "disk could hold" / "further back". The migration has no log cuts.

| Operation | One file | Index apart |
|---|---|---|
| install | 238 / 242 | 322 / 398 |
| adopt | 114 / 528 | 144 / 818 |
| volume | 322 / 16 | 486 / 20 |
| update | 204 / 308 | 294 / 502 |
| replace | 192 / 328 | 278 / 532 |
| batch | 274 / 246 | 358 / 410 |
| remove | 64 / 270 | 124 / 432 |
| merge | 334 / 0 | 502 / 0 |
| rebuild | 172 / 486 | 232 / 808 |
| repair | 172 / 486 | 232 / 808 |
| restore | 96 / 276 | 152 / 480 |
| **total** | 2,182 / 3,186 | 3,124 / 5,208 |

The only repairs asked for after a cut were 24, in the repair operation with the index apart, whose starting library is already damaged.

### Real packs

Signed official packs: a base of `enwiki-cs-01` (version 2) and `enwiki-maths-06` (version 3); `enwiki-cs-02` (version 3) installed; `enwiki-cs-01` (version 3) as the update. Step kills are a sample (the step cap 12, 14 for install, and 3 writes of each kind); there are no recovery kills or log cuts.

| Operation | Step kills / steps | Timed kills |
|---|---|---|
| install | 17 / 5,982 | 14 |
| adopt | 12 / 90 | 12 |
| update | 15 / 5,642 | 12 |
| batch | 15 / 11,652 | 12 |
| remove | 2 / 2 | 12 |
| merge | 12 / 21 | 12 |
| rebuild | 12 / 32 | 12 |
| migrate | 9 / 9 | 12 |

The real-pack runs were built on `8f725134`.

### Harness corrections made while running

Two failures were faults in the harness's expectations, not in the library. A real-pack install failed because it compared capped, ranked search results (see Observed 1); it now compares every match. The repair operation with the index apart failed because the harness expected a damaged index to stay as it was, where a kill between the two files' commits empties it (Observed 2).

## The `synchronous = NORMAL` commits and power loss

SQLite's documented WAL behaviour: at `NORMAL` a commit is not synced, so a power cut may lose the latest commits, always a suffix, without corrupting the database; a `FULL` commit syncs the log up to and including itself; a checkpoint syncs the log before copying it into the database. This rests on the device and filesystem honouring those syncs.

In this library the commits that may be lost are an install's pack row, titles, article batches, image rows and volume map (all belonging to a `staging` pack, discarded on open), merge steps (merged again) and released free pages (released again). The publishing commit, removals and state changes are `FULL`, and pack files are synced, renamed and their folder synced before the publishing commit.

`a_log_cut_back_to_any_commit_leaves_a_sound_library` imitates the loss: it ends a process without closing the library, then truncates the log to each commit boundary, inside the last frame, and drops it, with and without the unsynced files in `incoming/`. Cuts at or after the last `FULL` commit (states a disk could hold) must pass the full audit above. Cuts further back, which a disk that honours syncs cannot produce, must still open, pass the integrity checks and read every listed pack.

"Staging commits lost, files present" is covered by these cuts; "staging rows present, files lost" by dropping `incoming/`.

## Observed

Neither a half-installed pack nor a lost one in any run. These are not fixed:

1. **A killed install leaves search ranking slightly different until a rebuild.** Every match is the same, but the discarded pack's entries stay counted in bm25's statistics, as after any update or removal (noted in REM-021.3). In one real-pack case (killed at step 5,967 of 5,982 of a 3,199-article install into a 4,617-article library) the top 10 of six queries held the same articles with some moved, and one article changed in one query's top 100. Only a search rebuild clears it.
2. **With the search index in its own file** (REM-021.5), a kill between the two files' commits empties the index and search asks for a rebuild (counted as "repairs" above). This is the design. Neither app opens its library this way.
3. **A kill inside `install_file` after the file was moved into `packs/` and before the pack was published** removes it at the next open: the source file is gone, so a download or import copy must be made again. The library is unchanged, and repeating the install with a new copy succeeds. This predates the 12-24 changes.

## Not shown by this

- **Real power loss.** A killed process leaves the operating system's page cache intact, so everything written still reaches the disk. A missing `sync_all` or folder sync passes every kill test here. The log cuts imitate only the loss of whole or torn log frames at the end; not reordered or torn database pages, lost directory entries, or a drive that ignores flushes.
- **exFAT and SD cards**, including whether the migration's two renames and `statvfs` behave through FUSE.
- **Android process death during a real import**, and the Android and desktop shells around the library (WorkManager, folder imports, downloads).
- **Windows and macOS:** CI runs only the short sample there (it passed on `67bf81ee`); the long runs were on Linux.
- Kills **inside** one SQLite commit or checkpoint are reached only by timing. The synthetic libraries are too small to checkpoint mid-operation; only the real-pack run can.
- Concurrent use: a kill while a merge, a search and an install run on different threads.
