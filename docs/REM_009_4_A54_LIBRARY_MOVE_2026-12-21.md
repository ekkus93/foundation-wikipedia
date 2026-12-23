# REM-009.4: library moves on the A54 (2026-12-21)

The library move (`LibraryLocation.move`, MOBPACK-004) was exercised on the owner's Galaxy A54 (SM-A546E, Android 17) in the side-by-side test app (`org.foundationlibrary.reader.remtest`, a debug build of `87d8a03b`), through Settings › Storage. The real app was not touched.

## Library

3.1 GB in 20 files: 8 article packs, 7 image volumes, `library.sqlite` and its WAL, and the on-device chat model (537 MB with its marker files). The SD card is the phone's exFAT card (`05D9-2CD6`, 28 GB free).

Before anything was moved, every file was hashed with `sha256sum` over adb (`run-as`). Packs, image volumes and the model (18 files) are compared exactly below. `library.sqlite` and its WAL change whenever the app has the library open, so they are checked by using the library instead (search and open).

## Results

| Step | What was done | Outcome |
|---|---|---|
| 1. Killed while copying to the card | "Move here" on SD card; at 681 MB of 3.1 GB the process was killed (`kill -9`) | The journal read `copying` with the partial `offline-library.moving` on the card. On reopening, the partial copy was removed, the journal cleared and phone storage stayed chosen. All 18 files identical to before; search found KeePassDX. |
| 2. Full move to the card | "Move here" on SD card, left to finish | "Moved 3.1 GB of offline data to SD card. Every file was checked." All 18 files on the card identical to the originals; the internal copy was gone; the choice read `05D9-2CD6`; no journal left. |
| 3. Reopen on the card | Force-stopped, then reopened | Search found KeePassDX; the article opened ("Revision 1359376000 · offline copy"). |
| 4. Killed while copying back | "Move here" on Phone storage; at about 790 MB the process was killed | On reopening, the partial internal copy was removed, the journal cleared and the SD card stayed chosen. All 18 files on the card intact. |
| 5. Full move back | "Move here" on Phone storage | "Moved 3.1 GB of offline data to Phone storage. Every file was checked." in about 50 s (polled every 10 s). All 18 files identical to the originals; the card folder empty. |

No partial library ever appeared as the chosen one, and nothing outside the move's own folders changed.

## Not covered on the device

- **Killed after the switch, before the old copy is removed.** The window is the `deleteOld` call right after one `commit()`, too short to hit by hand. `LibraryMoveRecoveryTest.killedWhileRemovingTheOldCopyIsFinished` covers it on the emulator through the `deleteOld` hook (and `killedAfterTheCopyButBeforeTheSwitchIsUndoneAndCanMoveAgain` the moment just before the switch).
- **Card removed or remounted.** Unmounting the card would also take away the real app's library, which lives on the same card, so it was not done without the owner's say. Owner decision 2026-12-21: skip this test on the device.
  Host check instead (2026-12-22), `LibraryLocationAbsentCardTest` (Robolectric, 3 tests, written after the behaviour and passing on first run):
  - a move to a card interrupted while copying, with the card then out: the journal is kept and nothing is touched; once the card folder is back, the partial and renamed copies are removed, the journal cleared and the phone-storage library left intact;
  - a move off a card interrupted after the switch, with the card out: the new library is kept, the journal waits; with the card back, only the old copy on it is removed;
  - a chosen card that is out: opening the library throws `LibraryUnavailableException` naming the card, the choice stays the card, and no library is created on phone storage in its place.
- Power loss (REM-009.5).

## CI for the host check (2026-12-22)

Exact head `c16f3bd39caff0423d74f1dde6362b4e311be410` (`LibraryLocationAbsentCardTest`, and the Escape fix `97d3c6de`): Rust workspace 51201470238, Android FFI bridge 51201470225, Android install smoke 51201470278, Platform shells 51201470262 passed.
