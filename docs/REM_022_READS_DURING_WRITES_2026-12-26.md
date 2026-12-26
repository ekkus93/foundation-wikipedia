# REM-022 — reads no longer wait for writes (2026-12-26)

Covers the measured half of REM-022.5 on the host. Nothing was run on a device. No checklist box is changed.

## The problem and why the store was built that way

On the owner's A54, library on an SD card, 49 packs and 233,000 articles:

| | search | open an article |
|---|---|---|
| Nothing writing | 0.3–0.8 s | 0.1–0.3 s |
| Packs installing | 2.7–18.4 s (median 4.2) | 1.9–16.9 s (median 6.1) |
| Final search merge | 3–7 s | up to 11.7 s |

The store had one connection behind one mutex, in `locking_mode=EXCLUSIVE` with WAL. ADR 0012 §2 (commit `5a88f743`, 2026-12-11) gives the reason: "so no shared-memory file has to be mapped through FUSE". In that mode no second connection can read. The A54 comparison with a rollback journal that the ADR asked for was never recorded.

## The new design

[ADR 0015](adr/0015-reads-on-their-own-connections.md). In short: one writer and three readers. On Unix (Android, Linux, macOS) all use SQLite's `unix-excl` VFS, which locks other processes out and keeps the log's index in memory, so no `-shm` file is needed. Windows maps a `-shm` file and falls back to the one old connection if it cannot. A new `library.lock` keeps one owner per directory. `wiki-ffi` and the pack format and schema are unchanged.

Code: `crates/wiki-store/src/library/connections.rs` and the read paths that call `Library::reader`.

Found on the way: in the old code, a second `Library::open` in the same process was refused but left the first library unlocked (closing the header-reading file handle drops the process's POSIX locks), so another process could then open it. The new test `a_library_that_is_open_is_not_opened_again` failed on the old code for that reason. `library.lock` is now taken first.

## Tests

In `library/tests/concurrent_reads.rs`. Committed first and seen failing on the old code:

- reads complete, and see the last committed state, while the writer holds a write transaction;
- the same with `library.sqlite-shm` made a directory, so no shared-memory file can be made (Unix);
- a library that is open is opened neither again in the process nor by another process.

Added with the fix (they use the new internals, so were never run on the old code): a removed pack's file outlives earlier reads; a pack being replaced is read, searched and listed exactly once; searches go on across an index rebuild; the log stays bounded under four searching threads (without the bound it reached 4.9 MB against a limit of 1 MB, three runs of three); a long read delays the checkpoint and nothing else; readers rank as a freshly opened library does; reader settings, and none for a split index; on Windows only, the fallback without a shared-memory file.

The FUSE case itself cannot be constructed on this host. The design does not depend on it: on Unix no `-shm` file is opened at all, and the one lock is the kind the old mode took.

## Measurements

Host: 16 cores, NVMe, ext4, shared with other builds and an emulator throughout (load average 5–29), so times are noisy and byte and sync counts are the steadier figures. 49 version 3 article packs into an empty library, then the final merge, then 30 s with nothing writing. "Before" is `dec70336`, "after" the fix. Tool: `crates/wiki-store/examples/read_latency.rs`. Waiting time is the time a read waited for a connection, from a timer patched into both builds for the run (not committed). No image reads were measured (article packs only).

### Reads

"Search" is the app's search with each hit's pack; "open" is reading one article; "list" lists the packs. Milliseconds, p50 / p95 / longest.

Independent reads (200 ms before each of the three; load 5–13; one run each):

| | before: took | before: waited | after: took | after: waited |
|---|---|---|---|---|
| install, search | 100 / 416 / 822 | 72 / 368 / 765 | 70 / 168 / 272 | 0 / 0 / 0 |
| install, open | 22 / 217 / 573 | 21 / 216 / 571 | 1.7 / 6 / 21 | 0 / 0 / 0.1 |
| install, list | 15 / 230 / 592 | 14 / 230 / 591 | 1.3 / 6 / 21 | 0 / 0 / 0 |
| merge, search | 297 / 942 / 949 | 201 / 782 / 843 | 99 / 177 / 190 | 0 / 0 / 0 |
| merge, open | 37 / 283 / 289 | 35 / 277 / 287 | 2.6 / 4 / 4 | 0 / 0 / 0 |
| merge, list | 33 / 267 / 325 | 32 / 266 / 323 | 1.5 / 2 / 3 | 0 / 0 / 0 |
| nothing writing, search | 32 / 66 / 173 | 0 / 0 / 0 | 29 / 49 / 100 | 0 / 0 / 0 |
| nothing writing, open | 1.9 / 3 / 4 | 0 / 0 / 0 | 2.0 / 3 / 4 | 0 / 0 / 0 |

Installs took 374 s before and 395 s after in this pair, and the merge 41 s and 31 s.

Same, an earlier run of each on a busier machine (load rose from 16 to 22 during "after"):

| | before: took | before: waited | after: took | after: waited |
|---|---|---|---|---|
| install, search | 88 / 369 / 846 | 58 / 336 / 748 | 79 / 190 / 461 | 0 / 0 / 0.1 |
| install, open | 21 / 277 / 656 | 20 / 276 / 655 | 1.9 / 8 / 98 | 0 / 0 / 0 |
| install, list | 21 / 291 / 769 | 20 / 291 / 768 | 1.4 / 8 / 57 | 0 / 0 / 0 |
| merge, search | 287 / 818 / 973 | 196 / 676 / 867 | 158 / 297 / 620 | 0 / 0 / 0.9 |
| merge, open | 42 / 238 / 630 | 40 / 237 / 623 | 3.7 / 15 / 23 | 0 / 0 / 0 |

Two earlier runs of each with the three reads back to back (so the open rarely met the writer; search only shown):

| | before | after |
|---|---|---|
| install, search | 113 / 490 / 1148 and 119 / 490 / 1496 | 68 / 171 / 571 and 49 / 125 / 281 |
| install, search waited | 84 / 433 / 1076 and 85 / 457 / 1408 | at most 0.1 |
| merge, search | 283 / 802 / 1054 and 250 / 607 / 1402 | 191 / 370 / 565 and 80 / 172 / 190 |

The wait for the writer is gone. What remains is the read itself sharing the disk and processors with the install.

### Writes

Nothing reading (one run each):

| | before | after |
|---|---|---|
| installs, s | 414 | 422 |
| bytes written | 19,131,969,536 | 19,132,375,040 |
| syncs | 1,109 | 1,109 |
| largest database / log, bytes | 1,226,309,632 / 43,404,232 | the same |
| peak resident memory, kB | 67,368 | 68,032 |

With reads going on (four runs of each, the ones above):

| | before | after |
|---|---|---|
| bytes written | 19.13 GB | 19.11–19.14 GB |
| syncs | 1,109 | 1,161–1,265 (up to 14% more) |
| largest log, bytes | 43,404,232 | 47,965,072–67,967,672 |
| peak resident memory, kB | 72,032–74,324 | 78,484–88,540 (6–16 MB more) |

The extra syncs and the longer log come from checkpoints that a running read keeps from finishing. The 128 MiB bound was not reached.

The final merge alone. Its times in the runs above ranged 28–72 s on either side, so it was repeated on the same unmerged library, alternating the builds:

| | before | after |
|---|---|---|
| 20 packs, merge s, six each | 22.7, 21.8, 18.4, 16.6, 22.8, 16.9 (mean 19.9) | 24.5, 18.7, 15.1, 18.0, 20.2, 12.2 (mean 18.1) |
| 49 packs, two each: bytes / syncs | 2,833,276,928 / 140 | 2,833,276,928–2,833,383,424 / 140 |

In the two 49-pack pairs "after" took longer (33.5 and 43.7 s before, 48.6 and 56.7 s after) with the same bytes and syncs while the load was rising; the six 20-pack pairs show no difference.

## Kill sweep and verification

Kill sweep, long mode (`WIKI_KILL_SWEEP=long`, release build, every operation), once, on the final code (`b02188a5`): 4 tests passed, 1 ignored (it needs real packs), 4,625 s.

| | one index file (with readers) | index in its own file (no readers) |
|---|---|---|
| operations | 14 | 13 |
| step kills (large operations are sampled) | 401 of 4,663 | 392 of 4,654 |
| kills during recovery | 697 | 639 |
| timed kills (mid-operation) | 2,800 (2,395) | 2,600 (2,196) |
| log-cut states, newest / further back | 2,880 / 3,470 | 4,060 / 5,668 |
| repairs, kills / log cuts | 0 / 0 | 257 / 24 |

The split layout, which neither app uses, asks for repairs as it did before (REM-009.5, Observed 2). 195 of its 257 are in the `repair` operation itself.

No kill point falls inside the checkpoint that the log bound makes, and the sweep's libraries are too small to reach the bound. That checkpoint is SQLite's own.

## Not verified on a device: what to run

On the A54, once with the library in internal storage and once on the SD card, with the full science library:

1. **Opens at all.** Open the existing library after updating. In the library folder expect `library.lock` and no `library.sqlite-shm`.
2. **Idle.** Time a fixed set of searches and article opens; expect no worse than 0.3–0.8 s and 0.1–0.3 s.
3. **During a batch install and during finishing.** The same set, repeatedly. The old figures are in the table at the top. Expect some slowdown from sharing the card, but no multi-second waits. If there are any, record them: they are the card, not the lock.
4. **Images.** Open an illustrated article during an install.
5. **Kill during install** (`am force-stop`), then time a cold open; then search, open, and resume the install.
6. **Kill during finishing**, likewise.
7. **Memory.** `dumpsys meminfo` at the peak of a batch with reads going on. The last figure was 578 MB; expect up to about 24 MB more.
8. **Storage move** (Settings › Storage) both ways; the library must open afterwards.
9. **Card removed** while the app is open: the message must be the same as before.

Also unverified: macOS and Windows beyond CI; a Windows data folder on a network share; exFAT power loss.

## For the owner

Nothing needs a decision to ship. Two judgements you may want to revisit after the device checks: three readers with 8 MiB caches, and up to 14% more syncs during an install that is being read from.

## Noticed and left alone

- While a pack that changes articles is installing, a search can return fewer than its limit: the staged entries take places in the ranking and are then filtered out. The old code did the same between its transactions.
- Reading a saved article while the same save is removed or replaced can report it damaged. This was so before.
