# REM-021.6: pack install and update times on the A54, before and after the ingest fix

Phone measurements for [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021), in the side-by-side test app (`org.foundationlibrary.reader.remtest`) only. The real app and its library were not opened or changed. No checklist box is ticked.

## Results

Minutes per pack, ten biology packs (70–77 MB each). Each figure is one run.

| Build, library location | Fresh install | Update (version 2 → 3) |
|---|---|---|
| OLD `b75896a8`, SD card | 0.81 | 3.8 (8 of 10; 2 failed) |
| NEW `1278d535`, SD card | 0.68 | 1.07 |
| NEWEST `ab7ef30d`, SD card | 0.69 | 0.84 |
| NEWEST `ab7ef30d`, phone storage | 0.20 | 0.23 |

- The write-path fix (OLD → NEW) made updates on the card about 3.6 times faster at this size. Fresh installs gained little (16%).
- The other 39 version 3 packs installed into the 10-pack library with NEW in 55.9 min (mean 86 s, median 73 s, longest 162 s), followed by a 12.9 min search merge.
- Upgrading that 49-pack library to schema 8 took 10.2 min on first open, with nothing on screen saying so.
- No pack took the 14–23 minutes seen on 23 December. Slow packs remain (below).

## Device, builds, method

- Samsung Galaxy A54 (SM-A546E, `R5CW31AX4FL`), Android 17. SD card: exFAT through FUSE. About 10 GB free internally and 20–23 GB on the card at the start of phases.
- Three test builds with the same settings: Rust `--release` (no profile overrides), arm64, with the dot-product variant, which is the one the phone loaded; debug Kotlin app with `applicationIdSuffix = ".remtest"`; NDK 28.2; **Gradle 9.5.0** (the `gradle` on this computer, not CI's 8.11.1). Each APK's package name was checked with `aapt` before installing. APKs are in `tmp/rem0216/` (not committed).
  - OLD = `b75896a8`, before `4530e6a4` (no merge during a batch) and `50e6c319` (write path).
  - NEW = `1278d535`, with both.
  - NEWEST = `ab7ef30d`, also with the schema 8 migration (`5eba7bd0`) and the title candidate change.
- Packs: version 2 from the build card; version 3 (redirect names) from `tmp/series-v3-redirects-2026-12-24/packs/`. Article packs only, pushed to folders in `Download/` on the card and installed with **Import a folder of packs**. The source folder was on the card in every phase, including the phone-storage one.
- The app logs no per-pack line. Times come from the folder import's progress notification in the system event log (one per pack start), the WorkManager start line (batch start; Android holds back the first notification for 10 s) and the notification's removal (batch end). To get these, notification permission was granted to the test app for the runs and then revoked.
- A monitor over `adb` sampled `/proc/<pid>/io`, the database files and the notification text every 2–3 s. "Written" is `wchar`, the bytes the app passed to write calls, including its copy of each pack. The sampling itself costs a little CPU in every phase.
- A "merge" time is how long the app kept writing after a batch ended.

## Ten packs: OLD, NEW, NEWEST

The test app's data was cleared before each of A, B, E2 and D (at the start this also removed small test packs left in it from 23 December). Seconds per pack. D is its second run, which had both the fresh installs and the updates.

### Fresh install (version 2)

| Pack | A: OLD, card | B: NEW, card | E2: NEWEST, card | D: NEWEST, phone storage |
|---|---|---|---|---|
| biology-01 | 40 | 31 | 27 | 21 (01 and 02) |
| biology-02 | 29 | 16 | 19 | ↑ |
| biology-03 | 33 | 62 | 73 | 13 |
| biology-04 | 64 | 26 | 26 | 11 |
| biology-05 | 34 | 28 | 21 | 13 |
| biology-06 | 86 | 89 | 115 | 17 |
| biology-07 | 39 | 24 | 15 | 11 |
| biology-08 | 52 | 26 | 19 | 11 |
| biology-09 | 46 | 88 | 80 | 15 |
| biology-10 | 61 | 16 | 18 | 10 |
| **Total** | **485** | **406** | **412** | **122** |
| Median | 44 | 27 | 24 | |
| Longest | 86 | 89 | 115 | |
| Written, batch / merge, GB | 3.5 / 0.5 | 2.2 / 0.6 | 2.1 / 0.6 | 2.1 / 0.6 |
| Merge after the batch, s | 116 | 50 | 59 | 15 |
| Database + log after, MB | 278 + 42 | 302 + 67 | 277 + 67 | |

In D the first pack finished inside the 10 s without a notification, so packs 01 and 02 are one figure. D's first run, fresh installs only, took 116 s in all.

### Update (version 3 over version 2)

| Pack | A: OLD, card | B: NEW, card | E2: NEWEST, card | D: NEWEST, phone storage |
|---|---|---|---|---|
| biology-01 | 263 | 56 | 45 | 15 |
| biology-02 | 266 | 40 | 36 | 11 |
| biology-03 | 349 | 91 | 81 | 16 |
| biology-04 | 215 | 35 | 30 | 12 |
| biology-05 | 188 | 54 | 38 | 13 |
| biology-06 | 171 | 109 | 103 | 20 |
| biology-07 | 204 | 43 | 27 | 12 |
| biology-08 | 181 | 42 | 30 | 12 |
| biology-09 | failed (26 s) | 116 | 77 | 19 |
| biology-10 | failed (23 s) | 54 | 37 | 11 |
| **Total** | **1886** (8 installed) | **640** | **505** | **141** |
| Median | 196 | 54 | 37 | 13 |
| Longest | 349 | 116 | 103 | 20 |
| Written, batch / merge, GB | 5.6 / 0 | 3.1 / 0.2 | 2.7 / 0.9 | 2.7 / 1.3 |
| Merge after the batch, s | none seen | 31 | 163 | 45 |
| Database + log after, MB | 466 + 169 | 573 + 67 | 513 + 67 | 360 + 67 |

OLD merges between packs, so its merge work is inside the per-pack times.

**OLD failed two updates.** `enwiki-biology-09` and `-10` version 3 ended with "Storage error. Check free space and try again." with 18 GB free on the card and 10 GB internally. Version 2 of both stayed installed. **Retry 2 failed packs**, pressed once, failed the same way (52 s and 23 s). NEW and NEWEST installed both into their own libraries. The app logged nothing about the error, and the cause was not investigated.

## C: the full library (NEW, card)

The 39 remaining version 3 packs, imported into B's library, giving 49 packs at version 3. Seconds per pack.

| Pack | s | Pack | s | Pack | s |
|---|---|---|---|---|---|
| 1. biology-11 | 73 | 14. earthspace-01 | 56 | 27. earthspace-14 | 81 |
| 2. biology-12 | 36 | 15. earthspace-02 | 132 | 28. earthspace-15 | 85 |
| 3. biology-13 | 104 | 16. earthspace-03 | 59 | 29. earthspace-16 | 159 |
| 4. biology-14 | 48 | 17. earthspace-04 | 151 | 30. maths-01 | 74 |
| 5. chemistry-01 | 44 | 18. earthspace-05 | 60 | 31. maths-02 | 65 |
| 6. chemistry-02 | 43 | 19. earthspace-06 | 64 | 32. maths-03 | 153 |
| 7. chemistry-03 | 125 | 20. earthspace-07 | 144 | 33. maths-04 | 74 |
| 8. chemistry-04 | 47 | 21. earthspace-08 | 66 | 34. maths-05 | 72 |
| 9. chemistry-05 | 41 | 22. earthspace-09 | 77 | 35. maths-06 | 73 |
| 10. chemistry-06 | 44 | 23. earthspace-10 | 162 | 36. physics-01 | 148 |
| 11. chemistry-07 | 108 | 24. earthspace-11 | 79 | 37. physics-02 | 77 |
| 12. cs-01 | 51 | 25. earthspace-12 | 69 | 38. physics-03 | 152 |
| 13. cs-02 | 44 | 26. earthspace-13 | 144 | 39. physics-04 | 71 |

- Total 3,353 s (55.9 min); median 73 s, mean 86 s, longest 162 s (`earthspace-10`).
- Written 12.2 GB during the batch and 4.4 GB in the merge. The merge took 771 s (12.9 min) after the last pack.
- Database 1,790 MB + 67 MB log. The library folder was 4.9 GB.
- With B's ten updates, the path to 49 packs at version 3 from ten at version 2 was about 80 min including merges.

## Stalls

- Nothing like 14–23 minutes. In C no pack reached three times the median (219 s).
- C has a regular pattern: about one pack in three took 104–162 s against 36–85 s for its neighbours.
- At ten packs some exceeded three times the median on NEW and NEWEST (for example 89 s against 27 s, 115 s against 24 s), mostly the third, sixth and ninth.
- OLD updates were slow throughout rather than stalling: 171–349 s for each successful one.
- A watcher was set to record the app's threads for any pack over 170 s; none reached it. So what the slow packs were doing is **not established**. Index segment merges inside an install are a likely explanation, not a measured one.

## E1: upgrading the 49-pack library to schema 8

NEWEST was installed over C's library with `adb install -r` and the app opened.

| | |
|---|---|
| Time to open the library (app's log) | 611.6 s (10.2 min) |
| – folding the old log into the database | about 12 s |
| – reading only, the new file still 4 KB | about 225 s |
| – writing the new database | about 370 s |
| Read / written by the app | about 4.1 / 1.2 GB |
| Database before → after | 1,790 MB + 67 MB log → 1,201 MB |
| Free space on the card before | 14.7 GB |
| Peak memory (`VmHWM`) | about 230 MB before, 297 MB during, 412 MB just after opening, 443 MB after searches and an article |
| Packs listed afterwards | 49 |
| Article | "Electron" opened in 168 ms, shown in 1.1 s |

- **What the app showed meanwhile:** the reader's home screen with the source on "Wikipedia" and the online text, as if no packs were installed. The pack manager opened and responded, but showed neither packs, nor "No offline packs", nor progress. No ANR was logged.
- The migration ran with the app in front and the screen on. Being killed or put in the background during it was not tried.
- The owner's real library is about the size of this one, so a similar wait should be expected there. That is an inference; it was not measured.

## Searches on the 49-pack library

Source "Packs". Top five titles and the app's logged time.

### C: NEW

| Query | Top five | ms |
|---|---|---|
| DNA | DNA; DNA (cytosine-5)-methyltransferase 3A; DNA repair; DNA sequencing; DNA methylation | 39 |
| Water | Water; Water (journal); Water (data page); Water (classical element); Water (2006 film) | 945 |
| Gravity | Gravity; Gravity (software); Gravity assist; Gravity anomaly; Gravity wave | 334 |
| Evolution | Evolution; Evolution (TV series); Evolution Day; Evolution & Development; Evolution of ageing | 455 |
| Cell | Cell (processor); Cell (biology); Cell culture; Cell nucleus; Cell cycle | 377 |
| Electron | Electron; Electron diffraction; Electron configuration; Electron mobility; Electron microscope | 318 |

The first DNA search after the merge took 845 ms; the 39 ms above is a repeat. The named article is first for five of six. For "Cell", "Cell (processor)" is ahead of "Cell (biology)".

### E1: NEWEST, after the migration

| Query | Top five | ms |
|---|---|---|
| DNA | DNA; DNA repair; DNA sequencing; DNA profiling; DNA polymerase | 255 |
| Water | Water; Water (data page); Water pollution; Water purification; Water scarcity | 264 |
| Gravity | Gravity; Gravity assist; Gravity of Earth; Quantum gravity; GRAVITY (Very Large Telescope) | 189 |
| Evolution | Evolution; Human evolution; Theistic evolution; Evolution of ageing; Evolution of cetaceans | 219 |
| Cell | Cell (biology); Cell (processor); Cell membrane; Cell signaling; Cell culture | 218 |
| Electron | Electron; Electron microscope; Electron configuration; Electron mobility; Electron shell | 195 |

The named article is first for all six, with "Cell (biology)" for "Cell". These are warm-process times; cold search after a restart was not measured.

## Conditions

- Screen on throughout (`stayon usb`), app in front, USB power, battery 99–100%, no call.
- Battery temperature: A rose from 36.9 to 40.5 °C; later phases ran at 40–41.6 °C. So the fresh-install comparison does not favour NEW through temperature. Throttling was not checked.
- The real app's process was alive in the background and essentially idle (0.3 s of CPU during C, none seen in other phases).

## Shown and not shown

Shown, on this phone and card, once each:

- The write-path fix cuts update time on the card from minutes to about one minute a pack at ten-pack size, and no multi-minute stall appeared up to 49 packs.
- The library on phone storage installs and updates about 3.5 times faster than on the card. This moves the packs and the whole database together, so it does not measure REM-021.5's option of moving only the search index.
- The schema 8 migration works on exFAT through FUSE for a 1.8 GB library.

Not shown:

- OLD at full scale, or updates into a 49-pack library with any build (the 23 December case). The comparison with that day's 124 minutes for 18 updates is not controlled.
- Times with the screen off or the app in the background.
- A fresh 49-pack import into an empty library; C started from ten packs.
- Removal, syncs, cold search, power-loss and repair checks, and the cause of the slow packs or of OLD's two failures.
