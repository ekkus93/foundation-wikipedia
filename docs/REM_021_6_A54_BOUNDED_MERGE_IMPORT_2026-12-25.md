# REM-021.6: the 49-pack import on the A54 with bounded merging

One run, 25 December 2026, of the fresh 49-pack import on the phone, on a build with [bounded merging during a batch](REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md). Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No checklist box is ticked.

## Result

| | |
|---|---|
| Batch, tap on Install to the progress notification's removal | 2,528 s (42.1 min) |
| Final search merge after it | 689 s (11.5 min) |
| **Total** | **53.6 min** |
| Install time a pack: min / median / mean / max | 21 / 43 / 52 / 137 s |
| Longest single install | `enwiki-earthspace-08` (31st), 137 s |
| Written by the app: batch / merge / all | 13.89 / 2.79 / 16.68 GB |
| Most written during one pack | 574 MB (`earthspace-08`) |
| `library.sqlite`, peak and final | 1,153 MB (1,149 MB when the batch ended) |
| Its WAL, peak and final | 43 MB |
| Peak memory (`VmHWM`) | 514 MB with a probe; 295 MB before the first probe |
| Errors, retries, pauses, worker restarts | none seen |

- **No install took minutes on end.** The longest was 2 min 17 s. On the host, before the fix, the 49th pack of a fresh import wrote 2.5 GB in one install; here it wrote 239 MB in 42 s. That old build was not run on the phone in this way.
- **Some installs are still well above the median:** packs 14–16, 31–32 and 45–47, at 70–137 s (1.6 to 3.2 times it) and 340–575 MB written. The host run with the fix writes more in the same places (table below), so these look like the bounded merge steps paying off a large level. That reading is an inference from the match.
- **Searches during the import were slow:** up to 9.9 s.

## Device, build, method

- Samsung Galaxy A54 (`R5CW31AX4FL`); library on the SD card (exFAT through FUSE), source folder `Download/foundation-updates-2026-12-23` on the same card.
- Build `08ac5d2a`, test APK SHA-256 `fdbace6006876651f8dfa526ac2ebe3050665a4fd691bf75ab4253aeea2b4987` (Rust release profile, debug Kotlin app, `.remtest` suffix; package name checked with `aapt`).
- The test app's data was cleared, the APK installed, and the empty library moved to the card with **Settings › Storage › Move here**. The database was then at `/storage/05D9-2CD6/Android/data/org.foundationlibrary.reader.remtest/files/offline-library/library/library.sqlite`.
- The folder held 49 article packs and `SHA256SUMS`, **no image volumes**. The dialog said "Install 49 packs?". One batch, by **Import a folder of packs**.
- Pack times are the gaps between the progress notification's updates in the system event log. The first pack counts from the tap and the last ends at the notification's removal.
- A monitor over `adb` sampled `/proc/<pid>/io` and `status`, the database files and the notification about every 2.7 s. "Written" is `wchar`, including the app's copy of each pack. A short peak of the log between samples could be missed. The merge is taken to end at the last sample where `wchar` grew by more than 0.3 MB.
- `/proc/<pid>/io` does not count syncs, so **fsyncs were not measured** (5.4 million write calls).
- Screen on (`stay_on_while_plugged_in` 15, as found), app in front, USB power, no call. Notification permission was granted to the test app for the run and then revoked.
- Scripts and raw logs: `tmp/rem0216b/` (not committed).

## Each pack

"MB" is written during that pack on the phone; "host MB" is the same pack in the host's fresh import with the fix.

| # | Pack | s | MB | host MB |
|---|---|---|---|---|
| 1 | biology-01 | 30 | 439 | 185 |
| 2 | biology-02 | 23 | 252 | 270 |
| 3 | biology-03 | 27 | 246 | 252 |
| 4 | biology-04 | 26 | 206 | 253 |
| 5 | biology-05 | 26 | 220 | 244 |
| 6 | biology-06 | 38 | 252 | 296 |
| 7 | biology-07 | 41 | 248 | 288 |
| 8 | biology-08 | 25 | 217 | 241 |
| 9 | biology-09 | 35 | 220 | 266 |
| 10 | biology-10 | 39 | 248 | 285 |
| 11 | biology-11 | 31 | 248 | 296 |
| 12 | biology-12 | 45 | 235 | 290 |
| 13 | biology-13 | 35 | 198 | 231 |
| 14 | biology-14 | 101 | 498 | 555 |
| 15 | chemistry-01 | 120 | 495 | 543 |
| 16 | chemistry-02 | 70 | 338 | 367 |
| 17 | chemistry-03 | 34 | 206 | 272 |
| 18 | chemistry-04 | 29 | 133 | 186 |
| 19 | chemistry-05 | 29 | 186 | 265 |
| 20 | chemistry-06 | 24 | 170 | 214 |
| 21 | chemistry-07 | 33 | 213 | 250 |
| 22 | cs-01 | 21 | 177 | 185 |
| 23 | cs-02 | 33 | 216 | 235 |
| 24 | earthspace-01 | 35 | 220 | 285 |
| 25 | earthspace-02 | 44 | 262 | 290 |
| 26 | earthspace-03 | 51 | 303 | 325 |
| 27 | earthspace-04 | 44 | 251 | 327 |
| 28 | earthspace-05 | 30 | 211 | 241 |
| 29 | earthspace-06 | 44 | 288 | 329 |
| 30 | earthspace-07 | 70 | 383 | 524 |
| 31 | earthspace-08 | 137 | 574 | 617 |
| 32 | earthspace-09 | 132 | 572 | 570 |
| 33 | earthspace-10 | 65 | 299 | 351 |
| 34 | earthspace-11 | 60 | 293 | 347 |
| 35 | earthspace-12 | 43 | 246 | 315 |
| 36 | earthspace-13 | 46 | 232 | 296 |
| 37 | earthspace-14 | 43 | 292 | 333 |
| 38 | earthspace-15 | 43 | 246 | 321 |
| 39 | earthspace-16 | 50 | 235 | 349 |
| 40 | maths-01 | 46 | 234 | 232 |
| 41 | maths-02 | 43 | 255 | 332 |
| 42 | maths-03 | 38 | 185 | 314 |
| 43 | maths-04 | 55 | 285 | 292 |
| 44 | maths-05 | 41 | 240 | 455 |
| 45 | maths-06 | 136 | 570 | 612 |
| 46 | physics-01 | 121 | 507 | 649 |
| 47 | physics-02 | 106 | 399 | 427 |
| 48 | physics-03 | 44 | 204 | 282 |
| 49 | physics-04 | 42 | 239 | 388 |

Probes (below) ran during packs 15–16, 31 and 39–40 and during the final merge; their effect on those times was not separated.

## Waits during and after

From the input to the app's log line: results found for a search, "Showed the page" for opening the first result. Drawing the result list is not included.

| When | Query | Search, s | Open and show, s |
|---|---|---|---|
| 10 min, pack 15 | DNA | **9.9** | 2.8 |
| 21 min, pack 31 | Water | 7.5 | 3.4 |
| 31 min, pack 39 | Gravity | 3.0 | 3.2 |
| merge | Evolution (1.2 M characters) | 2.3 | 7.2 |
| finished | Electron | 0.7 | 2.2 |
| finished | Benzene | 0.4 | 1.2 |
| finished | Topology | 0.7 | 0.6 |
| finished | Water | 1.1 | 1.4 |
| finished | Gravity | 0.5 | 1.2 |

The app stayed usable and each probe returned to the pack manager with the import still running. These are single samples with different queries and library sizes, not cold starts.

## The finished library

- "49 packs installed · 3.2 GB", and "Installed 49 packs. Their articles are now in offline search."
- Source "Packs", top five:

| Query | Top five |
|---|---|
| Electron | Electron; Electron diffraction; Electron configuration; Electron mobility; Electron microscope |
| Benzene | Benzene; Benzene (data page); Bis(benzene)chromium; (Diacetoxyiodo)benzene; Dewar benzene |
| Topology | Topology; Topology (chemistry); General topology; Polar topology; Topology optimization |
| Water | Water; Water (data page); Water politics; Water scarcity; Water security |
| Gravity | Gravity; GRAVITY (Very Large Telescope); Gravity assist; Gravity of Mars; Massive gravity |

- Electron, Benzene and Topology articles opened and showed, as did Water and Gravity.
- **Images were not tested:** no image volumes were in the folder, and each article said so ("N images in this article are not available offline: …").

## Space, memory, heat

| | Start | End |
|---|---|---|
| Free on the card (`df`, 1 KiB blocks) | 23,873,152 | 19,535,104 (4.44 GB less) |
| Library folder on the card (`du`) | – | 4,567,168 KiB (4.68 GB) |
| Battery level | 61% | 71% after the merge |
| Battery temperature | 35.3 °C | 37.5 °C (range 34.9–37.6) |

The two space figures differ by about 0.24 GB; why was not looked into. Peak memory, 514 MB, came at 10.8 min, just after the first probe opened the 737,000-character "DNA" article during an install. During the merge the largest resident size sampled was 447 MB, also with a probe. Android's low-memory killer reaped other processes during the run, never the app (one process ID throughout). The real app had no process in any sample.

## Against the earlier phone run

The [24 December record](REM_021_6_A54_INSTALL_TIMING_2026-12-24.md): "The other 39 version 3 packs installed into the 10-pack library with NEW in 55.9 min (mean 86 s, median 73 s, longest 162 s), followed by a 12.9 min search merge." This run's packs 11–49 are those 39 packs in the same order.

| The same 39 packs | 24 December (`1278d535`) | Now (`08ac5d2a`) |
|---|---|---|
| Total install time | 3,353 s | 2,217 s |
| Median / mean a pack | 73 / 86 s | 44 / 57 s |
| Longest | 162 s | 137 s |
| Packs over 100 s | 12 | 7 |
| Merge afterwards | 771 s | 689 s (of all 49) |
| `library.sqlite` + WAL at the end | 1,790 + 67 MB | 1,153 + 43 MB (all 49) |

**This is not a controlled comparison.** The builds differ by more than the merging (the schema 8 change, which makes the database much smaller, and ranking changes came in between), the earlier run started from a 10-pack library, and temperatures and probes differ. It does not show how much of the difference bounded merging made.

**What bounded merging cost in total time cannot be told from the phone:** there is no fresh 49-pack run of a build that differs only in this. On the host it cost 9% more bytes written and about half as many syncs again, with shorter installs (644 → 516 s) and a longer merge (32 → 41 s).

## Against the host

| Fresh, with the fix | Host | A54 |
|---|---|---|
| Installs, all / longest | 516 s / 16.3 s | 2,528 s / 137 s |
| Merge after the batch | 41 s | 689 s |
| Written in the merge | 2.83 GB | 2.79 GB |
| Most written by one pack | 650 MB | 574 MB |
| Peak database / WAL | 1,226 / 38 MB | 1,153 / 43 MB |

The phone takes about 5 times as long for the installs and 17 times as long for the merge. Byte counts are from different tools and are only roughly comparable.

## What looked wrong

- **The 11.5 minute merge is invisible.** The pack manager says the packs are installed, the progress and the notification are gone, and nothing says the app is still writing. Searches work meanwhile. What happens if the app is put away or killed then was not tried.
- Searches during the import took up to 9.9 s with no sign beyond the wait.
- The first probe's log has two "Opened an article" lines for the one tap (1,462 ms, then 600 ms). Not investigated.

## Not measured

- An update of an existing library.
- Power loss or a killed app during the batch or the merge.
- A nearly full card.
- The real app and its library.
- Image volumes, fsync counts, screen off or app in the background, cold search after a restart.
- A second run: every figure here is one run.
