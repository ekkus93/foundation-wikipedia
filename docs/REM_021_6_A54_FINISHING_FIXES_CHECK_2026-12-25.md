# REM-021.6: the finishing fixes on the A54

25 December 2026. Checks [the fixes for a killed finishing job](REM_021_6_FINISHING_AFTER_KILL_2026-12-25.md) on the phone. Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No code changed and no checklist box is ticked.

The session was cut short: the owner needed the phone, and the last finishing merge was stopped with "Stop for now".

**Main result: after `kill -9` in the background, the merge did not carry on until the app was opened.** The restarted job lost its foreground service at once, the process was frozen, and no job was left scheduled (defect 1).

## Build and method

- `e2b8184a`; test APK SHA-256 `ded2c84da0a28bb59539893c94f343ef8c88a1945db586c45d520d8bdd162944`; installed with `install -r` over the 49-pack version 3 library on the SD card. Android 17; the app targets 35.
- Version 3 packs from `Download/foundation-v3-2026-12-25`, one version 2 pack from `Download/foundation-updates-2026-12-23`; both folders read only.
- Bytes are `/proc/<pid>/io` `wchar`, sampled about every 4 s. "Writes end" is the last sample that grew by more than 0.2 MB. UI probes add some load.
- Notification permission granted for the run. Scripts and raw logs: `tmp/rem0216d/` (not committed).
- Each case below is **one run** unless it says two.

## Before the checks

49 packs, all version 3 (every row read). Idle, five each: search 0.26 to 0.51 s, open and show 0.62 to 2.11 s.

## One pack removed and installed (`enwiki-cs-01`, 3,051 articles, 44.1 MB; two runs)

| | Run 1 | Run 2 |
|---|---|---|
| Removal: tap to the pack file gone | 11.5 s | 10.8 s |
| Removal: writes end / written | +20 s / 25.7 MB | +22 s / 23.6 MB |
| Install: tap Install to the pack file in place | 54.9 s | 62.8 s |
| Install: tap to "Installed …" read from the screen | 58 s | 70 s |
| Install with its merge: writes end / written | +72 s / 245 MB | +87 s / 244 MB |

The database went from 1,288,077,312 to 1,286,610,944 bytes in run 1 and then stayed; the log stayed at 50,581,272 bytes. No "preparing search" note was seen on the pack screen after either operation (search was not tried during them).

**During a removal** the pack stays listed and the buttons are greyed; nothing else in view says anything is happening. "Removed enwiki-cs-01." appears at the top of the pack screen, out of view from the row that was removed.

**Removals of biology packs** (about 70 MB; confirm to file gone, several in a row) took 10 to 42 s: 11.8, 27.2, 10.0, 42.0, 30.5, 13.1, 42.0, 34.8, 24.2, 27.9, 23.7, 34.7, 39.7, 35.4 s. Why they vary was not established.

## Updating one pack (`enwiki-biology-01`, version 2 to 3)

- Version 2 installed as a single file over nothing: 49 s to the pack in place, writes end +97 s, 377 MB.
- Then a folder import of version 3, where it is the first pack: tap Install to "Installing 2 of 49" **122.6 s, 622 MB written**. This includes reading the folder's packs before the first install, and no merge.
- The pack screen said **"44 packs installed"** in all 39 reads during the replacement, never 45. (44 is the count with five other packs removed.)

## A batch without a kill (5 installs, 1 update)

About 8.5 min of installs and 2 min of finishing.

| Where | Seen |
|---|---|
| Notification title | `Finishing: preparing search` |
| Notification text (from `dumpsys`) | `Step 78. Searches may be slow until this ends.` |
| Collapsed notification | Title, running clock, moving bar |
| Card | `Step 77, 01:54 so far. The number of steps is not known.` / `The packs are in place. This is the last part of the job: searches may be slow until it ends.` / `Stop for now` |
| Summary | `Installed 5 packs.` / `Updated 1 pack.` / `43 were already installed.` / `Their articles are now in offline search.` |
| Notifications 6 min after the end | none |

## `kill -9` during finishing, app in the background (one run, 10 installs)

About 14.6 min of installs. Home at step 5 or later, then `run-as … kill -9` 13 s after, at step 17. Times are the last digits of the epoch (1798269….).

| Time | Observed |
|---|---|
| 288.9 | `Process … (pid 10248) has died: fg+50 FGS` |
| 288.9 to 564.0 | **No process for 275 s.** The ongoing `FOREGROUND_SERVICE` notification stays, at "Step 17" (service record with `app=null`). The job was listed READY and not started |
| 564.0 | Android starts the process for the job |
| 565.4 | Foreground service `Allowed` (`uidState: FGS`) |
| 565.46 | `FGS (dataSync) timed out`, on the service record from before the kill; `ForegroundServiceStartNotAllowedException: Time limit already exhausted` |
| 565.5 | Worker stopped (`reason -128`), notification cancelled |
| 565.9 | New start `Disallowed` (`uidState: CEM`); one dismissible notice |
| 575.7 | `am_freeze`: the process is frozen 12 s after it started |
| to 855 | Still frozen (`isFrozen=true`), no CPU time, no writes after 576, **no job in JobScheduler** |
| 864.7 | App opened: unfrozen, service `Allowed`, ongoing notification back, card "Step 0, 00:07 so far" |

| Check | Result |
|---|---|
| Work resumes by itself | **No.** A process came back after 275 s, but the merge did not go on |
| Foreground service | Granted, ended at once as timed out, then refused |
| "Android is limiting this work…" notice | **Appeared.** `ONLY_ALERT_ONCE, AUTO_CANCEL, SILENT`, not ongoing. Titled "Installing offline packs" (defect 3). Swiping it away was not tried |
| Opening the app | **Pass.** Service requested again and granted; the merge ran |
| Nothing ongoing after the end | **Pass after Stop** (no notification of ours within 8 s). The natural end of this run was not reached |

This is the second time the unexplained time limit was reported right after a restart (the first is in the earlier record).

### Stopping

The merge ran 8 min 18 s after reopening (step 224, about 1.25 GB written) and had not ended. "Stop for now" then gave:

`Installed 10 packs.` / `39 were already installed.` / `Search is still being prepared, so searches may be slow. It continues when the app next starts.`

This merge also carries what the ten removals before it left, so its length is not the cost of ten installs.

## Defects

**1. A killed finishing job does not go on in the background.** Start a folder import large enough to have a finishing phase, press Home during "Finishing: preparing search", `run-as <package> kill -9 <pid>`, and do not open the app. Result: the table above. The notice asks the person to open the app, and until then nothing runs.

```
565.458 E ActivityManager: FGS (dataSync) timed out: ServiceRecord{1ae7866 … SystemForegroundService}
565.484 W WM-SystemFgService: ForegroundServiceStartNotAllowedException: Time limit already exhausted for foreground service type dataSync
565.534 W FoundationLibrary: The system stopped the pack job: reason -128
565.875 E ActivityManager: Background started FGS: Disallowed … uidState: CEM
575.710 I am_freeze: [22148,org.foundationlibrary.reader.remtest]
```

**2. An ongoing notification with no process behind it** for 275 s after the kill, its clock still set. The system holds it; the app is not running and cannot remove it.

**3. The restricted notice is titled "Installing offline packs"** when only the finishing is left. Reproduction as 1.

**4. After reopening, the notification first reads "Installing offline packs" / "Starting…"** (seen at 6 s) while the card says "Finishing: preparing search". At 35 s it was right ("Step 10").

**5. The "Install official pack?" dialog stays up for the whole single-file install**, with Install and Cancel enabled (seen 22 s after tapping Install; installs took 55 to 63 s). Import a `.wpack` file and tap Install. From reading `OfflinePacksSection.kt` (not tried): the dialog is cleared only when the import ends, so Cancel would do nothing.

Also noted: during long batches JobScheduler stopped the job about every seven minutes (`onStopJob`); WorkManager ignored it because the worker was in the foreground, and the job carried on.

## State the test library was left in

49 packs installed, imported from the version 3 folder (the rows were not all re-read at the end). **The search merge is deferred**: it continues when the test app next starts. `library.sqlite` 1,430,036,480 bytes (1,288 MB at the start), log 64,589,272 bytes. The notification permission was revoked again.

## Not covered

- Letting the merge finish, and nothing ongoing 5 minutes after the end of the killed run.
- A second kill run, `am kill`, swiping the app away, the screen off, the six-hour limit itself.
- Dismissing the notice, and tapping it.
- Search during a single removal or install.
- Screenshots of a scrolled article, an article in landscape, a pack row with volumes expanded, and the finishing card.
- Power loss, a nearly full card, image volumes, the real app.
