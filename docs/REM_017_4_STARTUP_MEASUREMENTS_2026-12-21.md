# REM-017.4: app start-up measurements (2026-12-21)

The first start-up measurements of the v0.1 release candidates, and a repeatable script for the Android one. **REM-017.4 stays open:** no CI job measures start-up yet (see "Continuing checks"), and the owner has not set budgets (REM-017.5).

## Android release APK on the A54

| | |
|---|---|
| Device | Samsung Galaxy A54 (SM-A546E), Android 17 |
| Build | Release APK `76ba24e7…` from `86a944e4`, signed with the release key (see `REM_019_1_RELEASE_CANDIDATES_2026-12-20.md`) |
| Storage | Library on the SD card: 75 installed packs (49 article packs, 26 image volumes), about 30 GB |
| Dataset | The owner's real library, unchanged |
| Method | `android/scripts/measure-cold-start.sh R5CW31AX4FL`: `am force-stop`, a 2 s wait, then `am start -W`. The figure is `TotalTime`, the time until the first frame of `MainActivity`, which shows the reader's start screen. 5 runs, 3 s apart, with the phone idle and charging. |

| Run | 1 | 2 | 3 | 4 | 5 | Median |
|---|---|---|---|---|---|---|
| TotalTime (ms) | 992 | 508 | 486 | 499 | 534 | **508** |

An earlier set of three, taken straight after the update install, gave 934, 649 and 557 ms. The first start after an install or a long idle is slower, about 0.9–1.0 s. Repeated cold starts take about 0.5 s.

**What this does not cover:** opening the library and loading the search index happen after the first frame, so they are not in `TotalTime`. The app logs that time as "Opened the offline library in N ms". Time to the first search result is measured in `REM_017_2_A54_FULL_LIBRARY_2026-12-20.md`.

## Desktop Linux AppImage

| | |
|---|---|
| Host | AMD Ryzen 7 5825U (16 threads), 27 GB RAM, NVMe; Debian 13 x86_64 |
| Build | `Foundation Library_0.1.0_amd64.AppImage` `9fb45d6f…` from `cea0d4d2`, release profile |
| Display | Xvfb 1400×1000×24 (software rendering) under `dbus-run-session` |
| Dataset | First run: `HOME` and every `XDG_*` folder pointed at an empty folder |
| Method | Time from launching the AppImage (`APPIMAGE_EXTRACT_AND_RUN=1`) until `xdotool search --name Foundation` finds its window, polled every 0.5 s |

The window appeared after **3.1 s** (one run). That includes extracting the 141 MiB AppImage to a temporary folder, which a mounted AppImage or the installed .deb does not do. So this is an upper bound for a first run, not a warm start.

## Continuing checks

- **Android:** `android/scripts/measure-cold-start.sh <serial> [package] [runs]` repeats the method above on any connected device. It needs only adb, and changes nothing but the app's running state. Rerun it on each release candidate and add the result here.
- **CI:**
  - The `Android install smoke` workflow already installs and starts the app on an emulator for every push that touches Android, so a build that fails to start is caught. It does not time the start.
  - Emulator timings on shared CI runners vary too much to gate on, so a per-push timing budget is not proposed. Instead, the device script runs per release candidate.
- **Desktop:** the `Desktop launch smoke` workflow starts the app on Linux, and `Desktop Windows and macOS` starts it on Windows and macOS. Neither times it. A timed run like the one above, on the installed packages, is still to do on each OS.
