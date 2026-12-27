# REM-022: old and new build, reads during the same install job on the A54

27 December 2026, 04:36 to 06:32. A like-for-like follow-up to [the first device checks](REM_022_A54_READS_DURING_WRITES_2026-12-26.md) of [reads that do not wait for writes](REM_022_READS_DURING_WRITES_2026-12-26.md) ([ADR 0015](adr/0015-reads-on-their-own-connections.md)): the build before the change and a build with it, the same ten packs, the same probe list, a cool phone. Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No code changed and no checklist box is ticked.

## Verdict

One run of each build.

- **Opening an article during installs is much better** (measured): median 6.6 s → 1.4 s, 90th percentile 31 s → 9 s, worst 37 s → 13 s.
- **A typical search during installs is not better** (measured): median 4.7 s old, 6.1 s new. At the same point of the job with the same query (19 pairs), the new build was faster 8 times. The worst search fell from 39 s to 14 s (16 s during finishing); searches over 10 s were 5 of 19 old and 7 of 33 new over the whole job.
- **Multi-second reads remain.** In the new build they are inside the store call, with the reading thread asleep in the kernel on the card, not waiting for an application lock and not short of processor (measured by thread sampling).
- **Installs were slower with the new build** (1,034 s against 821 s) and so was finishing (278 s against 175 s). The new run also completed more probes, so it carried more read load; the cause is not separated.

## Builds, phone and method

| | Commit | Test APK SHA-256 |
|---|---|---|
| Old | `dec70336` | `5091546268995f2aa158cdcf348155f8c9947689b2f954ee6ea1e70d1f92cebc` |
| New | `16c39445` | `2e61a81f32a2d279563270ce7565e371d9c7b83f2156505252097c320c1335b1` |

- Package name checked with `aapt` before each install; switched with `install -r` (no `-d` needed), after Home, 10 s and `kill -9` of the test app's process. The old build opened the library the new one had used: 49 packs, search and article open worked.
- Library on the SD card, 49 version 3 packs. USB power, screen on, no call at any guard check, no accessibility service.
- Order: an uncounted dry pass (one pack), new, old.

| Arm | Time | Battery temperature | Thermal status |
|---|---|---|---|
| New | 04:49 to 05:41 | 31.1 to 32.7 °C | 0 at every reading |
| Old | 05:43 to 06:27 | 31.0 to 32.7 °C | 0 at every reading |

- **One arm:** 6 searches and 6 opens idle; remove `biology-02` to `-05`, `chemistry-01`, `cs-01`, `earthspace-01`, `maths-01`, `physics-03`, `physics-04`; wait until the app's processor use stopped; import the folder `Download/foundation-v3-2026-12-25` (read only); probes until the job ended; wait; 6 and 6 idle again.
- **Probes:** one every 20 s, search and open of its first result alternately: "Pythagoras theorem", "Muriatic acid", "Periodic table", "Photosynthesis", "Theory of general relativity", "Turing machine", "black hole", "Isaac Newton", "plate tectonics", "prime number", "DNA", "Fourier transform", "cell membrane", "electromagnetic induction", "volcano", "sorting algorithm", repeating. A probe that ran late pushed the schedule past the slots it covered.
- **No `uiautomator dump` in the processes that were probed**: taps by fixed coordinates, the first result row found from a `screencap`. Dumps were used in throwaway processes to remove packs and in the system file picker.
- **Times:** "input to result" is from just before `input` on the device to the app's log line (`Offline search found`, or `Showed the page`). "Store call" is the app's own `… in N ms`: for a search it covers `listPacks()` and `search()` including the hop to an I/O thread and back (`ArticleReader.kt:590`), for an open `openReaderPage` (`ArticleReader.kt:410`).
- A thread sampler (`run-as`, `/proc/<pid>/task/*/stat`, `wchan`, `schedstat`, about every 0.35 s) ran in both arms from about 170 s after the Install tap. It used about 14% of one core.
- Scripts, readings and logs: `tmp/rem022-ab/` (not committed).

## Read times

Seconds, median / 90th percentile / worst (count). Every search counted in a table returned a result list; all had 20 results except one old search during installs (18). No counted probe failed to finish.

### Idle (start and end of each arm together)

| | Old | New |
|---|---|---|
| Search, input to result | 0.55 / 0.75 / 0.83 (12) | 0.53 / 0.84 / 0.94 (12) |
| Open, input to result | 0.94 / 1.57 / 1.65 (12) | 1.03 / 1.62 / 1.68 (12) |

The open store call was 0.14 s (median) in every idle set.

### During installs

| | Old | New |
|---|---|---|
| Search, input to result | 4.73 / 13.69 / 39.27 (15) | 6.08 / 11.98 / 13.51 (26) |
| Search, store call | 4.64 / 13.59 / 39.20 | 6.01 / 11.90 / 13.44 |
| Open, input to result | 6.61 / 30.95 / 36.65 (13) | 1.38 / 8.99 / 12.82 (25) |
| Open, store call | 5.95 / 30.40 / 35.14 | 0.43 / 8.18 / 11.90 |

The old build's figures are probably **favourable to it**: while a probe was blocked for 30 to 40 s no other probe was made, so its slow periods are sampled once each.

### During finishing

| | Old | New |
|---|---|---|
| Search, input to result | 4.65 / 8.23 / 8.23 (4) | 1.20 / 15.73 / 15.73 (7) |
| Open, input to result | 6.86 / 8.66 / 8.66 (4) | 1.00 / 7.37 / 7.37 (7) |

Too few to compare closely.

## The job

| | Old | New |
|---|---|---|
| Removals, each (s) | 9 to 55, sum 259 | 13 to 37, sum 229 |
| Install tap to finishing | 821 s | 1,034 s |
| Seconds a pack, in the order above | 101, 121, 94, 64, 80, 63, 73, 77, 74, 74 | 125, 104, 100, 84, 90, 69, 127, 122, 118, 95 |
| Finishing | 175 s | 278 s |
| Bytes written during installs | 2.93 GB | 3.28 GB |
| Peak `VmHWM`, job process | 574 MB | 532 MB |
| Peak PSS sampled | 468 MB | 445 MB |
| `library.sqlite` during the arm | 1,290 MB, down to 1,042 MB after removals, grown back by the installs | 1,290 MB throughout |
| `library.sqlite-wal` | 64,589,272 bytes throughout | the same |

The first pack's time includes skipping the one before it. Pack times are from the number of files in `packs/`, sampled about every 3 s.

## Where the remaining seconds go (new build)

### Outside the store call: little

Medians during installs. Search: 6.01 of 6.08 s is the store call, 0.08 s the rest. Open: store call 0.43 s, input to the call 0.19 s (worst 1.18 s), rendering in the WebView 0.31 s (worst 1.07 s). In every open over 3 s the store call was nearly all of it. The time to draw search results after the log line was not measured.

### Inside the store call: asleep on the card

Probes during the job with a store call over 3 s, sampled. "Reading thread" is the non-idle I/O-dispatcher thread other than the one with the most processor time over the job, which is taken to be the writer (inferred).

| | 20 searches, 161 s | 7 opens, 49 s |
|---|---|---|
| Reading thread's processor time | 2% of the time | 1% |
| Waiting for a processor | 1% | under 1% |
| `filemap_update_page` (a page being read in) | 59% of samples | 29% |
| `fsapi_map_clus` (the exFAT driver finding a file's cluster) | 15% | 62% |
| `request_wait_answer` (a FUSE request) | 13% | 8% |
| `sdfat_get_block`, other uninterruptible sleep, running | 12% | 1% |
| `futex_wait` (a lock in the app) | 1% | 0% |
| Writer thread meanwhile | 44% FUSE request, 27% page wait, 21% futex | 76% FUSE request, 16% futex |

- **Not a queue in the app.** A call that waits for a reader connection or a mutex sleeps in `futex_wait`. There are three readers (`connections.rs:37`) and one probe at a time.
- **Not processor saturation.** Over the install phase the eight cores were 51% idle and 10% in I/O wait; the app used about one core. `/proc/pressure/io` "some" was about 23%.
- **The card.** One open, "Theory of general relativity" (11.9 s): the writer thread was in one FUSE request for all 35 samples with no processor time, and the reading thread was in `fsapi_map_clus` for 29 of them. **Suspected:** a long flush by the writer keeps reads that need the card waiting inside the exFAT driver. The kernel's locking was not examined, and which system call the writer was in was not read.
- **Old build, for contrast** (a few sampled slow reads): one thread was in a FUSE request for nearly all of a 10 to 14 s read while a second slept in `futex_wait` and read pages only at the end. That fits a reader waiting for the writer's flush behind the mutex (inferred). So the new build removes the wait at the mutex; a read that finds its pages cached now returns at once, and a read that needs the card still waits.
- **Why searches gained nothing: suspected only.** A search reads much more than an article open (ADR 0015: some 4 MB of length records), and each new reader's 8 MiB cache is emptied by every commit (`connections.rs:41`), while the old build's reads shared the writer's 32 MiB cache. The operating system's cache was not examined.

### Most likely next fix

**Suspected, not established:** shorten the stretches in which the card is busy with the writer's flushes (less unflushed data per flush), and for search, keep the ranking data in memory across commits so that a search during an install reads less from the card. Cheap checks to make first: time the writer's `fsync` calls on the device against the slow reads, and run the same job with the library in internal storage, which would show how much is the card.

## Anomalies

- **The new build's database file did not shrink.** Removing ten packs, the old build's file went from 1,290,035,200 to 1,042,276,352 bytes; the new build's stayed at 1,290,035,200 through removals, waiting and reinstall. The store gives back free pages above 64 MiB or a sixteenth of the file at the end of a merge (`schema.rs:683`). Why it did not here is **not established**; it should be looked at. It also means the two install phases did not do the same file work: the old build grew the file again, the new one reused free pages.
- **The library sometimes took 20 to 36 s to open**, in both builds (`Opened the offline library in 36291 ms`), and at other times 1.9 to 5.3 s. Not investigated.
- **The merge after removals is long.** In the new arm the app stayed busy for about 14 minutes across two processes before the import was started.
- **Harness, old arm:** the removal loop gave up at `maths-01` (`no remove button`; a "Removed …" card lay over the bottom of the list, where the scroll gesture started: inferred). It was resumed with the three remaining packs 75 s later.
- **Harness, old arm:** two opens were tapped with no search before them after a long block (Photosynthesis, sorting algorithm) and are left out.
- No `OutOfMemoryError`, `FATAL`, `SQLITE_BUSY` or "database is locked" line in the log.

## State left

New build installed. 49 rows on the Packs screen, all version 3, no preparation note; search and open work. `library.lock` present, no `library.sqlite-shm`, `incoming/` empty, no pending import record. Test app stopped, launcher in front. Night mode, font scale 1.1, stay-on 15, both rotation settings 0 and no accessibility service, as found. The notification permission was asked for and refused (`Don't allow`, so both jobs ran without it); its user-set flags were cleared. Real app 0.1.0, last updated 2026-12-22 06:54:39. No log buffer was cleared.

## Not covered

- A second run of either build, so no measure of run-to-run spread; the order was not reversed.
- The separate three-pack run for the breakdown (the sampling in the two arms was used instead), and thread stacks: kernel wait names only, no user-space stacks.
- The writer's system calls and flush times; per-read card latency; `top -H`; per-thread I/O counters.
- The library in internal storage; images (none installed); screen off; kills; power loss.
- A notification-permitted job, as in earlier runs.
- The drawing of search results, and reads during removals or a single-pack install.
