# REM-021.6: the single service start on the A54

26 December 2026. Device checks 1 to 3 of [the service design](REM_021_6_LONG_JOB_SERVICE_DESIGN_2026-12-26.md), follow-on to [the earlier check](REM_021_6_A54_FINISHING_FIXES_CHECK_2026-12-25.md). Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No code changed and no checklist box is ticked.

## Result

- **No foreground-service timeout or refusal after any of three `kill -9`.** No `timed out`, `Time limit already exhausted` or `ForegroundServiceStartNotAllowedException` in the whole session's log.
- **A killed job does not always go on by itself.** In one of the two finishing kills Android started no process for 11 minutes, until the app was opened (defect 1). In the other two kills it did within 0.2 s and the work went on with the app unopened.

## Build and method

- `dec7033612db51dca6cc79324e68628c5bcf445c`; test APK SHA-256 `5091546268995f2aa158cdcf348155f8c9947689b2f954ee6ea1e70d1f92cebc`; `install -r` over the 49-pack version 3 library on the SD card.
- `/proc/uptime` before the checks: **766,285 s** (8.9 days), far over the 21,600 s the old defect needed. No control run with the old build was made.
- The phone had run the old build. The first job here was started with the app in front, which by the design's reading resets the system's total (inferred; the total cannot be read).
- Version 3 packs from `Download/foundation-v3-2026-12-25`, read only. Notification permission granted for the run.
- Times below are the last digits of the epoch (179827….). Scripts and raw logs: `tmp/rem0216f/` (not committed). Screenshots: `tmp/restyle-shots/device-r5/`.
- Each case is one run unless it says otherwise.

## The job

Nine packs removed (`biology-02` to `-05`, `chemistry-01`, `earthspace-01`, `maths-01`, `physics-03`, `physics-04`), then a folder import of the version 3 folder.

At the first start the log has two `Background started FGS: Allowed` lines 9 ms apart, both `startForegroundCount:0`, and the service record then read `startForegroundCount=1`. After no later restart was there another such line, and the count stayed 1.

## Kill during an install (check 2)

Home at `Installing 3 of 49: enwiki-biology-03.wpack…`, `kill -9` 13 s later.

| | Observed |
|---|---|
| Gap with no process | 0.19 s (`am_proc_died` 6202.844, `am_proc_start … bound-service` 6203.036) |
| Foreground service | Kept: the record stayed `isForeground=true`; no timeout, refusal or freeze |
| Work without opening the app | **Yes.** Library opened after 30.7 s, then `1 of 49`, `3 of 49`, and on to the finishing phase |
| Notification | Stayed, ongoing, `Installing 3 of 49: …` at the kill and just after. For about 30 s after the restart it had no `N of 49` text (the text then was not recorded) |
| Twice or skipped | 49 files and 49 distinct rows at the end; `biology-03`, cut off, was installed by the restarted job |

## Kill during finishing (check 1), first run

The app had not been in front since the first kill (13 minutes). `kill -9` at `Step 11`.

```
7001.633  kill -9 29366
7005.684  am_proc_died [29366 … 200 …]          (prcp FGS; 4 s after the kill)
7005 to 7670   no process: 11 minutes, no am_proc_start, no restart scheduled
7670.314  app opened
7670.538  am_proc_start [13768 … next-top-activity]
7673.066  WM-SystemFgDispatcher: Started foreground service
7696.799  Opened the offline library in 25179 ms; the merge runs
```

| | Observed |
|---|---|
| Work without opening the app | **No**, not in the 11 minutes waited |
| Foreground service | Not put to the test: nothing restarted. The record stayed (`app=null`, `isForeground=true`, `stopIfKilled=true`) and no timeout followed, also not on opening |
| Notification in the gap | Ongoing, `Finishing: preparing search` / `Step 11. Searches may be slow until this ends.`, clock running (11:08 some 11 minutes after the finishing began) |
| JobScheduler | Job `u0a720/9` waiting, 30 s back-off long passed, `Unsatisfied constraints:` empty, `readyNotRestrictedInBg: false`, `BACKGROUND_NOT_RESTRICTED` not among the satisfied dynamic constraints; standby bucket 10; `RUN_ANY_IN_BACKGROUND allowed` |
| After opening | Same title throughout; text `Searches may be slow until this ends.` then `Step 1. …` (the count starts again) |

## Kill during finishing, second run

App opened, then Home at `Step 23`, `kill -9` 13 s later.

| | Observed |
|---|---|
| Gap with no process | 0.06 s (`am_proc_died` 7757.613, `am_proc_start … bound-service` 7757.677) |
| Foreground service | Kept; no timeout, refusal or freeze during the job |
| Work without opening the app | **Yes.** Library opened after 9.8 s; steps 6, 12, 19, 24 within the first minute, 173 at six minutes; ended at 8207 (`am_foreground_service_stop … STOP_FOREGROUND`), 7.5 minutes after the restart |
| Ongoing notifications of ours after the end | None at 93 s, 274 s and 314 s |

The process was frozen 10 s after the end (`am_freeze`, a finished job) and reclaimed at 138 s after that.

**End summary: not seen.** The app was opened after the process had gone, and no summary was shown (defect 2).

## The four fixes (check 3)

**Single install from a file** (two runs). The review dialog (`Install official pack?`) is replaced by `Installing enwiki-earthspace-01…`, a moving bar, and `The pack is being checked and installed. A large pack takes a minute or two. Keep the app open until it is done.` No buttons; Back and a tap outside did nothing. Then `Installed enwiki-earthspace-01. Its articles are now in offline search.`

| Pack | Tap Install to the file in place |
|---|---|
| `earthspace-01` (76.0 MB) | 82.5 s (dialog gone by 85.8 s) |
| `cs-01` | 43.7 s |

**Removal** (eleven). The row's button says `Removing…`; a card over the bottom of the list says `Removing <pack>…`, a moving bar and `This can take a minute.`, then `Removed <pack>.` and `Dismiss`. Seen for a row near the top and for the last row, where the list had moved on to the sections below it. `Dismiss` took the card away. Leaving the pack screen during a removal (once): the removal completed, and on return there was no card and no result.

Confirm to the pack file gone: 17.8, ≤40.5 (the file's time was missed), 13.2, 12.6, 31.7, 51.0, 46.3, 69.5, 29.1 s; later `earthspace-01` 19 to 28 s and `cs-01` 34 to 39 s.

**Titles.** After reopening the killed finishing job the notification never read `Installing offline packs` or `Starting…` (sampled every 2 s): the earlier defect 4 is not seen. The restricted notice never appeared, so its title was **not observed**.

**Search note.**

| When | Seen |
|---|---|
| During a single install | Not reachable: the dialog covers the app |
| After a single install | `Search is still being prepared: results are complete but may be slow.` on the pack screen and above the results; gone within 75 s of the install |
| During a removal | **Not observed.** One search was sent during a removal; it took 10.1 s, and its results, read after the file was gone, had no note |
| After a removal | No note on searches 3 s and about 25 s after two removals. After the second, almost nothing was written, so there was probably no merge to announce (inferred) |

## Defects

**1. A killed finishing job may wait until the app is opened.** Start a folder import with a finishing phase, leave the app in the background for several minutes, `run-as <package> kill -9 <pid>` during `Finishing: preparing search`, and do not open it. Seen once of two finishing kills. The ongoing notification stays with no process behind it, and its clock runs. The cause is not established: JobScheduler reported the app as restricted in the background, and why was not found. The two quick restarts were of processes that had been in front 13 s earlier; the earlier record's 275 s gap was too, so that is no rule.

**2. The end summary is lost if the process is reclaimed before the app is opened.** Let a folder import finish with the app in the background, wait until the process is gone (here 148 s after the end), open the app: no `Installed …` summary. From reading `FolderImport.kt`: the finished summary is held in memory, and the pending record is cleared.

Also seen: the job's 10-minute JobScheduler limit passed during the installs (`Client timed out while executing`) and the job carried on.

## State left

49 packs, all version 3 (every row read), the merge ended (no note, database unwritten for 4 minutes): `library.sqlite` 1,379,504,128 bytes (1,318,752,256 at the start), log 64,589,272. Notification permission revoked. Night mode, font scale 1.1, stay-on 15, rotation settings unchanged. Real app 0.1.0, last updated 2026-12-22 06:54:39. The events log buffer was cleared once, after the install.

During the second finishing run the Google Assistant overlay came up, not from these checks; after 8 minutes with no user activity, Home was pressed once.

## Not covered

- Check 4, the six-hour limit itself, and check 5, the old build after a restart of the phone.
- The restricted notice, its title, dismissing and tapping it.
- The summary after a killed job; the search note during a removal, and the installing note during a folder import.
- A second kill during an install; `am kill`, swiping the app away, the screen off, power loss, the real app.
