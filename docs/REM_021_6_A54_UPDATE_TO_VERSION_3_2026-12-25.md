# REM-021.6: updating the 49 packs from version 2 to version 3 on the A54

One run, 25 December 2026, of a folder import that replaces the 49 installed version 2 packs with their version 3 copies, on a build where [the final merge is part of the job](REM_021_6_FINAL_MERGE_VISIBLE_2026-12-25.md). Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No checklist box is ticked.

The run was cut short because the owner needed the phone. What was not covered is listed at the end.

## Result

The "fresh" column is [the earlier fresh import](REM_021_6_A54_BOUNDED_MERGE_IMPORT_2026-12-25.md) on the same phone. The two differ in build and starting state.

| | Update (this run) | Fresh import |
|---|---|---|
| Batch, tap on Install to the finishing phase | 6,124 s (102.1 min) | 2,528 s (42.1 min) |
| Finishing phase, time the job was active | 1,445 s (24.1 min), three stretches | 689 s (11.5 min) |
| Total active | 126.2 min | 53.6 min |
| Install time a pack: min / median / mean / max | 46 / 119 / 125 / 241 s | 21 / 43 / 52 / 137 s |
| Longest single install | `enwiki-earthspace-11` (34th) | `enwiki-earthspace-08` |
| Written by the app: batch / merge / all | 22.25 / 3.68 / 25.93 GB | 13.89 / 2.79 / 16.68 GB |
| Most written during one pack | 740 MB (`earthspace-08`) | 574 MB |
| `library.sqlite`: start / peak / final | 1,153 / 1,575 / 1,315 MB | – / 1,153 / 1,153 MB |
| Its WAL, peak | 51 MB | 43 MB |
| Peak memory (`VmHWM`) | 578 MB | 514 MB |
| Battery level / temperature | 97 → 96% / 33.0–37.1 °C | 61 → 71% / 34.9–37.6 °C |
| ANR, app crash, storage error in the log | none seen | none seen |

Tap to end was 132.3 min, including 6 min during which the merge was stopped on purpose. The finishing time is disturbed by the checks below, so it is not a clean merge time.

## Build and method

- `69171825`; test APK SHA-256 `84954c714dfe124d4ce3388e46dc49170bb4420cca1510eab6fa0580884e1d64`; installed with `install -r` over the existing 49-pack library on the SD card. Package name checked with `aapt`.
- The 49 version 3 packs (3,504,267,936 bytes) were pushed to `Download/foundation-v3-2026-12-25` on the card in 139 s (24.0 MB/s); all 49 matched `SHA256SUMS` on the phone.
- Method as in the earlier record: `/proc/<pid>/io` `wchar`, database file sizes and the event log, sampled every 4 s or so. Probes (`uiautomator`) ran about every 5 to 10 minutes and add load.
- Screen on, USB power, no call. Scripts and raw logs: `tmp/rem0216c/` (not committed).

## Waits

Input to the app's log line (results found; "Showed the page").

| When | Search, s | Open and show, s |
|---|---|---|
| During installs, 13 samples from minute 8 to 83 | 2.7 to 18.4 (median 4.2) | 1.9 to 16.9 (median 6.1) |
| Finishing, stopped | 1.3 | – |
| Finishing, running | 5.5 and 19.2 | – |
| Afterwards, idle, 8 searches | 0.31 to 1.00 | 0.63 to 2.07 |

## The finishing phase

| | Check | Result |
|---|---|---|
| a | Card and notification show a moving step and clock | **Pass.** Card: "Step 106, 03:14" then "Step 111, 03:32". Notification: clock and indeterminate bar move; the step shows when it is expanded. |
| b | Stop for now | **Pass.** 5.8 s from tap to the notification's removal. Summary: "Installed 49 packs. Search is still being prepared, so searches may be slow. It continues when the app next starts." Search answered in 1.3 s. **No note** above results while stopped, which is what the design says for a merge that is not running. |
| c | Finish preparing search now | **Pass.** It resumed. Step number and clock start again from zero. |
| d | Process killed | **Partial.** `am kill` did nothing (foreground service); `run-as … kill -9` did. The job restarted by itself without the app being opened, installed nothing again, and finished. It lost its foreground service and left a stale notification (defects 1 and 2). |
| e | Screen off for 2 minutes | **Not covered.** The phone has a PIN, so turning the screen off would have locked it for the rest of the run. |
| f | Finishing time and installed summary | 308 + 108 + 1,030 s. The card showed "Installed 49 packs. Their articles are now in offline search." (read from the UI; no screenshot). |

While the merge ran, the note "Search is still being prepared: results are complete but may be slow." was above new search results.

## After the update

- All 49 rows show version 3 and "Verified publisher". 233,145 articles.
- Redirect titles, top result and the article opened:

| Query | Result |
|---|---|
| Pythagoras theorem | Pythagorean theorem |
| Muriatic acid | Hydrochloric acid |
| Theory of general relativity | General relativity |

## Defects and oddities

**1. A killed finishing job comes back without its foreground service.** Start a large import, and `kill -9` the process during finishing with the app in the background.

```
501.150 WM-SystemFgDispatcher: Started foreground service
501.599 E ActivityManager: FGS (dataSync) timed out: ServiceRecord{c91dbe2 … SystemForegroundService}
501.638 WM-WorkerWrapper: Work [ … FolderImportWorker ] was cancelled
501.795 W FoundationLibrary: Pack import runs without a foreground notice
501.795 W FoundationLibrary: android.app.ForegroundServiceStartNotAllowedException: startForegroundService() not allowed
```

(Times are the last digits of the epoch, 1798233….) Why Android reported a timeout 0.45 s after the start was not established. Opening the app afterwards did not restore the service. The merge ran on as an ordinary job and ended successfully after 17 minutes, with the app in front for much of that; whether it would with the app in the background is not known.

**2. The notification stays after the job has succeeded.** Follows from 1. `Worker result SUCCESS` was logged at 1798234530. Nine minutes later the ongoing notification still read "Finishing: preparing search (step 471)", with its clock and bar running. The card showed the installed summary. Force-stopping the app removed it.

**3.** The notification's title stays "Installing offline packs" through the finishing phase, and collapsed it shows nothing about finishing.

**4.** Once during the update (about minute 74) the pack screen said "50 packs installed".

**5.** After an update the summary says "Installed 49 packs", not that they were updated.

**6.** Searches and article opening took up to 18 s during the update.

## Not covered

- Screen off, and a long stretch in the background.
- **Single-pack removal and reinstall timing**, so whether single operations need a visible job is still open.
- Power loss, a nearly full card, image volumes, fsync counts, the real app.
- Screenshots of a scrolled article, an article in landscape, the finished summary, and the Ask text field (with no model the sheet has none).
- A second run: every figure here is one run.
