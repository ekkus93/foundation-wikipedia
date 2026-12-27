# REM-022: reads during writes on the A54

26 December 2026, 08:02 to 10:45. Device checks of [reads that do not wait for writes](REM_022_READS_DURING_WRITES_2026-12-26.md) ([ADR 0015](adr/0015-reads-on-their-own-connections.md)) with the library on the SD card. Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No code changed and no checklist box is ticked.

## Result

- The existing 49-pack library opened on the new build. `library.lock` is there; no `library.sqlite-shm` was seen at any check. No `SQLITE_BUSY`, "database is locked", storage error or "damaged" message was found in the log.
- **Searches and article opens still take seconds during installs and finishing:** up to 13.0 s and 11.5 s during installs, and 15.4 s and 6.0 s during finishing. The medians during installs are lower than the old record's, but the job was different and the phone was hot, so **this run does not show how much the change helps**. No old-build run of the same job was made.
- **The app crashed twice with `OutOfMemoryError`** (Java heap, 256 MB) after many article opens in one process. The second time nothing was writing. `android/` did not change between the old and new builds, so this is read as an app defect that predates this change (inferred; the old build was not run to the crash).
- **A process that died was not restarted by Android**, three times out of three (one crash, two `kill -9`), for 6.5 to 10 minutes. JobScheduler read `Restricted due to: thermal.` Each time, opening the app resumed the job.
- After all of it: 49 packs, all version 3, none twice.

## Build, phone and method

- `30d0e81b0a199fcc20720c5bfb0971aeaa425a70`; test APK SHA-256 `cb48772369e14beda8a4924c410878199e91ef3faf4dbe0b35870b168d0f5fdf`; package name checked with `aapt`; `install -r` over the 49-pack version 3 library on the SD card. The build it replaced was `dec70336`.
- **The phone was hot.** Thermal status read 3 ("severe") between about 09:00 and 09:30 and again at the end, 2 in between; it was not read before 09:00. Battery temperature went from 39 to 44 °C (the update record: 33 to 37 °C). The battery fell from 100 to 90% on USB power. Screen on, no call.
- One reading each time: search, then open the first result, one JSON line each. Sixteen queries in turn, among them the three redirect titles.
  - "Input to result": from `input keyevent 66` or `input tap` on the device to the app's log line (`Offline search found` or `Showed the page`), as in earlier A54 records.
  - "Library read": the app's own `Opened an article … in N ms`.
- Reads ran back to back, with a `uiautomator dump` in each and a sampler about every 5 s (`/proc` counters, file sizes, notification, `dumpsys meminfo`). That is **more load on the writer than earlier runs**, which probed every 5 to 10 minutes.
- Version 3 packs from `Download/foundation-v3-2026-12-25`, read only. Notification permission granted for the run.
- Each case is one run. Scripts, samples and logs: `tmp/rem022-a54/` (not committed).

## Read times

Seconds, median / longest (count).

| When | Search, input to result | Open, input to result | Article library read |
|---|---|---|---|
| **Old**, idle (task record) | 0.29 to 0.77 | 0.12 to 0.26 | – |
| Old build `dec70336`, idle, this morning | 0.41 / 0.60 (5) | 0.98 / 1.58 (5) | 0.10 / 0.17 |
| New, idle, start | 0.56 / 0.76 (5) | 1.10 / 1.45 (5) | 0.15 / 0.19 |
| New, idle, end | 0.48 / 1.34 (27) | 1.31 / 5.71 (25) | 0.17 / 0.31 |
| **Old**, during installs | 4.2 / 18.4 (13; least 2.7) | 6.1 / 16.9 (13; least 1.9) | – |
| New, during installs | 2.67 / 12.99 (27; least 0.82) | 4.21 / 11.49 (26; least 0.44) | 2.81 / 10.62 |
| New, install resumed after a kill | 7.13 and 11.08 (2) | 1.26 and 1.31 (2) | 0.21 and 0.26 |
| **Old**, during finishing | 3 to 7; 5.5 and 19.2 in the update run | up to 11.7 | – |
| New, during finishing | 5.40 / 15.45 (14; least 0.82) | 2.02 / 5.99 (13; least 1.01) | 0.90 / 4.42 |

- The old idle "open" figure is not the same measure as input to result; [the earlier input-to-result figures](REM_021_6_A54_FINISHING_FIXES_CHECK_2026-12-25.md) were 0.62 to 2.11 s, in line with today's.
- The old install figures are from [an update of 49 packs](REM_021_6_A54_UPDATE_TO_VERSION_3_2026-12-25.md), which writes more per pack than today's install of 10 removed packs.
- Today's idle reads were slightly slower on the new build than on the old (n=5, one run each, warmer phone).
- **Why the slow reads are slow was not established** (card, throttled processor, or a wait inside the app). Threads were not sampled. Most of a slow open was the library read itself.
- Results looked complete for what was installed. All redirect checks gave their article first (`Pythagoras theorem`, `Muriatic acid`, `Theory of general relativity`). Three searches during installs returned 19, 19 and 13 results instead of 20; the note "packs not installed yet are not searched" was shown.

## Installs and finishing

Job 1: ten packs removed (`biology-02` to `-05`, `chemistry-01`, `cs-01`, `earthspace-01`, `maths-01`, `physics-03`, `physics-04`), then a folder import, with reads throughout. Removals took 10 to 45 s each (earlier: 13 to 70 s).

Seconds a pack, from the notification text sampled about every 5 s. "Earlier" is the nine-pack job of [the service start check](REM_021_6_A54_SINGLE_SERVICE_START_CHECK_2026-12-26.md) on `dec70336`, without these reads, temperature not recorded.

| Pack | Today | Earlier |
|---|---|---|
| biology-02 | 112 | 67 |
| biology-03 | 94 | cut by a kill |
| biology-04 | 88 | 115 |
| biology-05 | 93 | 80 |
| chemistry-01 | 78 | 66 |
| cs-01 | 78 | not in that job |
| earthspace-01 | 119 | 95 |
| maths-01 | 133 | 52 |
| physics-03 | 103 | 92 |
| physics-04 (last) | 131 | 86 |

For the eight packs in both: 857 s today, 652 s earlier. Installs were slower, and reads, heat and build all differ, so the cause is not separated.

- Job 1, tap to the finishing phase: 1,072 s.
- Job 1 finishing: about 1,170 s of running in three stretches (70 s to the crash, 500 s to the kill, 606 s to the end). The step count starts again each time, so this is **not a clean finishing time**.
- Job 2 (three packs, killed during install): finishing ran without interruption for about 335 s.
- Earlier finishing times for comparison: 689 s (fresh, 49 packs), 1,445 s (update).
- The end summary was shown both times ("Installed 10 packs. 39 were already installed.", then "Installed 2 packs. 47 were already installed.").

## Memory

| Stage | Peak `VmHWM` | Peak PSS |
|---|---|---|
| Idle, after the cold start | 530 MB | 354 MB |
| Job 1 installs with reads | 764 MB | 581 MB |
| Job 1 finishing | 676 MB | 625 MB |
| Job 2 | 597 MB | 416 MB |
| Idle, repeated opens, to the crash | 758 MB | 646 MB |

The old record is 578 MB (`VmHWM`, update run). The higher peaks go with the Java heap growth below; they also occur with nothing writing, so they say nothing about the reader connections' caches. (`VmHWM` fell twice without a new process, so these are the highest values sampled.)

## Files

In the app's library folder on the card, at the start and end:

| | Before `install -r` | After the first open | At the end |
|---|---|---|---|
| `library.sqlite` | 1,379,504,128 | 1,379,504,128 | 1,290,035,200 (largest seen 1,387,565,056) |
| `library.sqlite-wal` | 64,589,272 | 64,589,272 | 64,589,272 (never larger) |
| `library.lock` | absent | 0 bytes | 0 bytes |
| `library.sqlite-shm` | absent | absent | absent |
| `packs/`, `incoming/` | 49, empty | 49, empty | 49, empty |

First open on the new build: 8.1 s, with no upgrade step and the database size unchanged. All 49 rows read "version 3" at the end.

## Kills

`run-as … kill -9`, not `am force-stop`, with the app sent Home first (the method of earlier runs). The first death below was not planned.

| | When | Restarted by Android | After opening the app |
|---|---|---|---|
| Crash (`OutOfMemoryError`) | 08:57, job 1 finishing | No, in 10 min | Library opened, finishing went on from step 1, 49 packs |
| `kill -9` | 09:15, job 1 finishing | No, in 8 min | Library opened in 11.4 s; searches 6.0 to 6.5 s; finishing went on and ended |
| `kill -9` | 09:54, job 2 installing `chemistry-01` | No, in 6.5 min | Library opened in 31.1 s; 47 packs, `incoming/` empty; import went on and ended with 49 |

- `library.lock` did not leave the library locked in any of them.
- While no process ran, the ongoing notification stayed with its old text (checked for the crash and the install kill).
- The earlier record saw a restart within 0.2 s in two kills of three. Today's JobScheduler state was `Restricted due to: thermal.` each time it was read, `Unsatisfied constraints:` empty. That heat is why it did not restart is the system's stated reason; a cool phone was not tried.

## Defects and oddities

**1. The app runs out of Java heap after some 25 article opens.** Open large articles one after another in one process.

```
1798304221.500 E AndroidRuntime: java.lang.OutOfMemoryError: Failed to allocate a 1472656 byte allocation
  with 1365616 free bytes and 1333KB until OOM, target footprint 268435456, growth limit 268435456
    at kotlin.text.StringsKt__StringsJVMKt.replaceFirst$default(StringsJVM.kt:123)
    at org.foundationlibrary.reader.PageAdditionsKt.withImageNotice(PageAdditions.kt:123)
    at org.foundationlibrary.reader.ImageNoticeState.page-lhpF3nk(DismissedNotices.kt:100)
    at org.foundationlibrary.reader.ArticleReaderKt…(ArticleReader.kt:917)
```

The first crash came after about 40 opens in one process, during finishing. Repeated on purpose with nothing writing, from a new process: the Java heap read 21 MB after one open, 106 MB after 10, 195 MB after 20, 236 MB after 24 (it fell once, to 180 MB at 26), and the 27th open crashed with the same stack. The allocation that fails is the copy of the page made for the image notice; **what keeps the earlier pages was not established**.

Measured later the same day: [memory on many article opens](REM_022_A54_MEMORY_AND_RESULT_CARDS_2026-12-26.md).

**2. A dead job waits while the phone is hot** (table above).

**3. Harness faults, not app faults.** The UI dump failed or hung twice (one reading lost its rows, and the reading loop was restarted once). One reading after a restart submitted the previous query and is left out of the table. One idle open logged nothing and is not counted; why is not known.

## State left

49 packs, all version 3, the merge ended (no note above results, no ongoing notification): `library.sqlite` 1,290,035,200 bytes. The test app is not in front. Notification permission revoked. Night mode, font scale 1.1, stay-on 15 and rotation settings as found. Real app 0.1.0, last updated 2026-12-22 06:54:39. The two download folders were not changed. No log buffer was cleared.

## Not covered

- The same job on the old build under the same conditions, so no like-for-like comparison.
- A cool phone.
- The library in internal storage, and the storage move either way (left out because of the heat and the crash).
- Images: no image volume is installed, so articles showed "not available offline" and no image was read.
- Removing the card while the app is open; screen off; `am force-stop`; power loss.
- Reads during a removal or a single-pack install.
- The real app, and any second run.
