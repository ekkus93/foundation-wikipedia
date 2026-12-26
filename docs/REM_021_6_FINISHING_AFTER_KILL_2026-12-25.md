# REM-021.6: a killed finishing job, its notification and what the screen says

25 December 2026, Android. Follows the [update run on the A54](REM_021_6_A54_UPDATE_TO_VERSION_3_2026-12-25.md), whose log (`tmp/rem0216c/logs/run1.logcat`, not committed) is quoted here. The phone runs Android 17 (API 37); the app targets 35. No checklist box is ticked.

## The lost foreground service

Times are the last digits of the epoch (1798233….).

| Time | Log |
|---|---|
| 391.9 | The finishing job starts its `dataSync` service, app in front |
| 490.9 | The app goes to the background |
| 499.6 | `Process … (pid 12263) has died: fg+50 FGS` (`kill -9`) |
| 501.15 | The new process starts the foreground service: `Allowed`, `uidState: FGS` |
| 501.60 | `FGS (dataSync) timed out: ServiceRecord{c91dbe2 …}`; the record is the one from 391.9 (`am_foreground_service_stop` gives it 109,686 ms) |
| 501.63 | WorkManager stops the worker and runs it again at once |
| 501.79 | `Background started FGS: Disallowed … uidState: TRNB` |
| 501.80 | `ForegroundServiceStartNotAllowedException`; the worker carries on |

**The refusal at 501.79 is explained**: with its service gone the process was an ordinary background one, and Android 12 and later refuse it a foreground service.

**Why the system reported a time limit at 501.60 is not established.** The documented limit ([Android 15 time limits](https://developer.android.com/develop/background-work/services/fgs/timeout)) is six hours of `dataSync` in 24, and the count starts over when the person brings the app to the front. The app had been in front until 11 s before; the service record was 110 s old; the phone's `data_sync_fgs_timeout_duration` is the default six hours. So the day's hours of imports are **not** the cause. What the log and the AOSP source (`ActiveServices`) show, without proving it: the service record outlived the process with its time-limit bookkeeping, and the new process started the same record again. One occurrence.

## What the app did at the limit, and does now

The same path serves a real limit, reached in a long install batch. Before this change (read from the code and WorkManager 2.10.1, not run): WorkManager stops the worker; the pack being installed is abandoned and installed again; the worker runs again, is refused the service, and posts its progress with `notify()` as an **ongoing** notification that nothing removes. It goes on as ordinary background work, which the system may stop and delay, and opening the app did not ask for the service again.

Now:

| Case | Behaviour |
|---|---|
| Service refused or ended | No ongoing notification. One dismissible notice while the job runs: "Android is limiting this work while the app is in the background. Open the app to keep it going." |
| App brought to the front | A running job asks for the service again, and the limit's count starts over. A stopped job waiting for WorkManager's backoff is run at once, if the process that saw it stop is still there. |
| Run ends, however it ends | Its notification is cancelled. |
| Finishing | The notification is titled "Finishing: preparing search"; its text gives the step. |

The type stays `dataSync`: it is the documented one for importing and processing local files. A user-initiated data transfer job is for network transfers, and `specialUse` to escape the limit would be a workaround. **Consequence:** more than six hours of installing with the app never in front slows to ordinary background work until it is opened. The 49-pack update on the A54 took 2.1 hours.

The system's reason for stopping the worker is now logged (`getStopReason`).

## The other two defects

**"50 packs installed".** A replacement is published (`ready`) before the version it replaces is removed, in two transactions, so a listing between them returned both. The pack screen counts that listing. `Library::packs` now leaves out what a ready pack supersedes, by the same rule recovery uses. The observed instance is explained by this, not proven to be it.

**"Installed 49 packs" after an update.** A folder import now counts a newer official version of an installed pack as updated: "Updated 49 packs.", or "Installed 3 packs." and "Updated 46 packs." on two lines. Update all already said "updated".

## Tests

- `a_pack_being_replaced_is_listed_once` (store) failed with two packs listed.
- `JobNoticeTest`: three tests failed on the old behaviour (an ongoing notice after a refused start, a notice left after the end, one posted again after a stop); then the asking again.
- `FolderImportFinishingTest`: the notification's title and step.
- `PackFolderImportTest`, `PackReplacementTest`: the summary and what counts as an update.

Not covered by a test: the worker's wiring (it needs the native library) and `appShown`.

At `bca8dde0`, local: fmt, clippy, 1,876 workspace tests, 706 script tests, 387 Android unit tests, lint, both APKs. CI on that commit: all seven workflows passed.

## Not checked on the A54

**Nothing above has been seen on a phone.** The test APK of `bca8dde0` (SHA-256 `9a140cad550a43dbf74ef7dc5f0d9fe5776c07329fe1f04dad31c05c18481ee9`) was installed over the test app and not launched: the phone was in use for another app throughout, and no input was sent.

Still to do:

1. `kill -9` during finishing with the app in the background: whether the timeout recurs, the notice, and that nothing remains after the end.
2. Then open the app: whether the service and the ongoing notification come back.
3. The six-hour limit itself. Shortening `data_sync_fgs_timeout_duration` would test it, but that setting applies to every app on the phone, so it needs the owner's agreement.
4. A single removal and a single install, timed, with how long search is "preparing" after each.
5. The finishing title and "Updated N packs." on screen.
6. The screenshots still missing for the design review.
