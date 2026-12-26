# REM-021.6: why the long job lost its service, and the service design

26 December 2026, Android. Follows [the finishing job after a kill](REM_021_6_FINISHING_AFTER_KILL_2026-12-25.md) and [the A54 check of its fixes](REM_021_6_A54_FINISHING_FIXES_CHECK_2026-12-25.md). No device or emulator was used for this work. No checklist box is ticked.

## Cause

**Android miscounts the app's `dataSync` time.** It is a defect in the platform, set off by the way WorkManager starts its service. The six hours in 24 were not used up.

The accounting is in `services/core/java/com/android/server/am/ActiveServices.java` with `ServiceRecord.TimeLimitedFgsInfo`, read at branches [`android15-release`](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android15-release/services/core/java/com/android/server/am/ActiveServices.java), `android16-release` and [`android17-release`](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android17-release/services/core/java/com/android/server/am/ActiveServices.java). `startForeground` on a `dataSync` service that is already in the foreground does this:

1. `setServiceForegroundInnerLocked`: the app is in front, so `TimeLimitedFgsInfo.reset()` sets the total, and the time of the last start, to 0.
2. `maybeUpdateFgsTrackingLocked`: the service already had a time-limited type, so `updateTotalRuntime(now)` adds `now - mLastFgsStartTime`, which is now `now - 0`: **the whole time since the phone started**.
3. The timeout is posted for `now + max(0, 6 h - total)`, which is at once once the phone has been up six hours.

WorkManager 2.10.1 calls `startForeground` twice for every `setForeground` (`WorkForegroundUpdater` sends `ACTION_START_FOREGROUND` and then `ACTION_NOTIFY`, and `SystemForegroundDispatcher.handleNotify` starts the service for each). So every job start in front leaves the count wrong.

Nothing shows while the process lives: `onFgsTimeout` sees that the app was in front within six hours and posts the timeout again for that time plus six hours. A new process has never been in front (`getLastTopTime` is `Long.MIN_VALUE`). The service record survives the old one, the new process starts it again, the posted time is already past, and the service times out at once. `setTimeLimitExceededAt` then refuses every later start until the app is opened.

The logs of both runs fit this (`tmp/`, not committed; times are the last digits of the epoch):

```
Run 2, kill.logcat
370.989  Background started FGS: Allowed … uidState: TOP … startForegroundCount:0
371.001  Background started FGS: Allowed … uidState: TOP … startForegroundCount:1     <- the second call
565.441  Background started FGS: Allowed … uidState: FGS … startForegroundCount:1     <- new process
565.458  am_foreground_service_timed_out: […,11,…]                                     <- 11 ms
565.484  ForegroundServiceStartNotAllowedException: Time limit already exhausted …
575.710  am_freeze

Run 1, run1.logcat
393.277  Background started FGS: Allowed … uidState: TOP … startForegroundCount:1
501.599  am_foreground_service_timed_out: […,14,…]                                     <- 14 ms
```

The number in the timed-out event is the time since the service's count began: 11 and 14 ms, not six hours.

| Statement | Standing |
|---|---|
| Android 15, 16 and 17 sources add the uptime to the total on a second `startForeground` in front | **Established** (read in the source) |
| WorkManager 2.10.1 makes that second call, and both runs made it with the app in front | **Established** (source and logs) |
| Both timeouts came 11 and 14 ms after the count began | **Established** (logs) |
| This is what happened on the A54 | **Inferred.** It predicts everything seen, but the system's total cannot be read from a phone, and Samsung's build of `ActiveServices` was not read |
| The phone had been up more than six hours at both failures | **Inferred**; uptime was not recorded |
| With the change below the restarted job keeps its service | **Needs the device** (checks below) |

**The earlier explanations.** The six-hour limit was not reached: the count is documented to start over when the app is in front ([time limits](https://developer.android.com/develop/background-work/services/fgs/timeout)), it was in front 11 s before run 1, and the longest single service in the logs was 6,429 s (1.8 h). The app's true total over the 24 hours before each run cannot be made from the logs kept; it was hours of imports, and it does not matter here. The earlier guess that the record kept its bookkeeping over the process death was half right: the record did survive, and the bookkeeping in it was already wrong.

## Options

The job is local, started by the person, and can take 2.5 hours.

| Option | Rules (API 35 to 37) | Verdict |
|---|---|---|
| **`dataSync`, started once** | "Local file processing" and "import or export" are its [listed uses](https://developer.android.com/develop/background-work/services/fgs/service-types). 6 h in 24, counted again from the app being in front. No new permission | **Chosen** |
| `dataSync` as it was | The count goes wrong as above | Lost |
| `mediaProcessing` | For work on media such as transcoding, which this is not. Its own 6 h, in the same code with the same defect | Lost |
| `specialUse` | No time limit, so it misses the defect too. Meant for uses no other type covers, and `dataSync` covers this one. Needs a manifest permission and a written justification, reviewed by Google Play | Lost. Kept as the fallback if the device checks fail; the owner would have to agree |
| `shortService` | About 3 minutes, not sticky | Lost |
| User-initiated data transfer job | For network transfers. `JobInfo.Builder.build` throws without a network constraint ([documentation](https://developer.android.com/develop/background-work/background-tasks/uidt)) | Lost |
| WorkManager with no foreground service, expedited or not | A run is limited to minutes by job quota; on [Android 16](https://developer.android.com/about/versions/16/behavior-changes-all) also while a service runs. The process is cached and [frozen](https://source.android.com/docs/core/perf/cached-apps-freezer) | Lost |
| A wake lock | Keeps the processor awake, not the process out of the freezer. WorkManager already holds one for foreground work | Lost: adds nothing |
| The app's own service instead of WorkManager's | Same type and limit. The job would no longer be resumed by WorkManager, which stops a job that is not in its foreground every few minutes, so the whole runner moves | Lost: much more change for the same result |
| Leaving the merge to a later, separate run | Needs the same protection the installs do | Lost: moves the problem |

Play: the app is shipped as a signed APK from GitHub Releases. Publishing on Play would need a foreground-service declaration for `dataSync` too.

## What changed

- `PackJobService` extends WorkManager's `SystemForegroundService`. While it is already in the foreground with the asked type, `startForeground` only replaces the notification.
- `PackJobComponents`, the app's `appComponentFactory`, gives Android that class where WorkManager's is named. It works from Android 9; the limit exists only from Android 15. WorkManager's class is marked as library-internal, so a WorkManager update must be checked against this; `PackJobServiceTest` runs on the JVM and on the CI emulator.
- A job that only has the merge left is titled "Finishing: preparing search" from the start, also when its service is refused, and never says "Starting…".
- Single install from a file: the question becomes a progress dialog with no buttons. Its Cancel did nothing once Install was pressed. The question for a download closes when answered, so that the download's card shows.
- Single removal: the button says "Removing…", and a card over the bottom of the list shows progress and then the result, wherever the list is scrolled to.
- Searches are told "installing" during a single install and "preparing" during a removal, through the existing note. A merge is now said after 3 steps, not 10 (a settled library takes one or two).

## Tests

- `PackJobServiceTest` (JVM): a second start reached the platform before the change; also that the app's factory makes the class and is in the merged manifest.
- `PackJobServiceTest` (instrumented): Android really creates the subclass. The CI count is now 98.
- `JobNoticeTest`: a finishing job's titles. `SearchMergeFinishTest`: the note during a removal and after a few merge steps. `PackProgressTest`: the progress dialog and the removal card.
- None of these can show the platform's miscount: no test environment here runs `ActiveServices`.

Local: 398 Android unit tests, lint, both APKs, 706 script tests. No Rust changed.

## What Android does not allow

- After a phone restart, a `dataSync` service may not be started from the background. The job runs as ordinary work, slowly and in pieces, until the app is opened. Same after a force stop, where nothing runs at all.
- After the process is killed, Android decides when it comes back: 60 ms in run 1, 275 s in run 2. The notification stays up meanwhile and the app cannot remove it.
- At the real limit (more than 6 h without the app being in front) the service ends. The person is told to open the app, and the job goes on slowly until then.

So "goes on without the person reopening the app" holds for a killed process whose service Android restarts, and cannot be promised otherwise.

## Device checks to run next

Test app only. Record `adb shell cat /proc/uptime` before each: **the first value must be over 21600**, or the old defect would not have shown either.

1. **Kill during finishing**, app in the background (`run-as <package> kill -9 <pid>`), and leave it. Expect: no `timed out`, no `Time limit already exhausted`, no `am_freeze`; the merge's writes go on; the notification's step moves. Record the gap with no process. Then nothing ongoing 5 minutes after the end.
2. **Kill during an install**, the same way. Expect the same, with no pack installed twice.
3. **The four fixes**: single install (progress dialog, no buttons, then the result); a removal from far down the list (button, card, result, Dismiss); the title of the restricted notice and of the first notification after reopening a finishing job; the search note during and after both.
4. **The limit**, only with the owner's agreement, because the setting applies to **every app on the phone**: `adb shell device_config put activity_manager data_sync_fgs_timeout_duration 120000`, start a long import, press Home. Expect about two minutes later `FGS (dataSync) timed out`, no ongoing notification, the dismissible notice, and the service back on opening the app. Then `adb shell device_config delete activity_manager data_sync_fgs_timeout_duration` and check `device_config get` answers `null`.
5. **To confirm the cause**, optional: restart the phone and repeat check 1 with the old build (`e2b8184a`) while the uptime is under six hours. The explanation predicts no timeout at the restart.

A phone that ran the old build keeps the wrong total until the app next starts the service while in front, or the phone restarts.

## For the owner

- Nothing needs deciding now. If check 1 still shows a timeout, the choice is `specialUse`: it removes the limit and the miscount, at the price of declaring a "special use" that `dataSync` already describes, which Play may refuse later.
- The platform defect is worth reporting on the Android issue tracker. Nothing was filed.
