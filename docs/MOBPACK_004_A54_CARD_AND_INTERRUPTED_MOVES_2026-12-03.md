# MOBPACK-004 — the owner's A54 with its card, and interrupted moves (2026-12-03)

This follows [the first MOBPACK-004 evidence](MOBPACK_004_MICROSD_STORAGE_2026-12-02.md), which left two things open: the owner's Galaxy A54 with its new card, and a move interrupted part-way. Code: `84031e5e`.

**Device:** Samsung Galaxy A54 (SM-A546E), with a new 64 GB microSD card. Android mounts it as exFAT through Samsung's `sdfat` driver (`fs=exfat`, `fmask=0007,dmask=0007`), behind the platform's FUSE layer; the app's folder reports the FUSE filesystem type.

The app's data was backed up to the computer before anything was installed (`run-as … tar`, 633 MB).

## Interrupted moves

Reading the move code for a process killed part-way found three stopping points:

1. **During the copy:** the old location stayed in use, but a half copy (`offline-library.moving`) was left on the target until the next move.
2. **After the copy was renamed into place, before the new location was saved:** the old location stayed in use, but the target now held an `offline-library` folder. Every later move there was then refused ("already has an offline library folder"), so the user was stuck.
3. **After the switch, while the old copy was being deleted:** the new location was in use and complete, but the half-deleted old copy wasted space and blocked moving back.

**The fix: a move journal** (`LibraryLocation`).

- **Before copying,** after the target is checked to hold no library folder, the move records its source and target and the phase "copying".
- **At the switch,** the new location and the phase "switched" are saved in one commit.
- **At the end,** the journal is cleared.
- **`recoverInterruptedMove`** runs whenever the library folder is opened, and before every move:
  - **Still copying:** it removes this move's half copy and any `offline-library` it renamed into place, keeping the old location.
  - **Switched:** it removes the old copy.
  - **Card out:** a location that is not available is left, with the journal, for later.
- A library deliberately left on a card by "Start over on phone storage" has no journal, so it is never touched.

**Tests:** `LibraryMoveRecoveryTest` (5 instrumented tests) interrupts a move by throwing an `Error`, which skips the move's own clean-up just as a kill does. It covers:
- killed while copying;
- killed after the copy but before the switch (then a new move to the same place succeeds);
- killed while removing the old copy (finished on recovery);
- a failed check after copying (old location kept, nothing to recover).

When a card is mounted, the target is on the card. On the A54 the moves went to `/storage/05D9-2CD6/Android/data/org.foundationlibrary.reader/files/…`.

**A real kill on the A54:**
- In Settings › Storage, Move here was started for the real 582 MB library, then the app was force-stopped 4 s in.
- At that point 166 MB had been copied to `offline-library.moving`, and the journal said "copying".
- On relaunch the half copy was gone, the journal cleared, and the phone's library unchanged (569,420 KB, as before).

## exFAT file times read as a replaced file

On the A54's card the library installed and activated a pack, but search failed with `Storage`. `RemovableStorageLibraryTest` failed there, and 19 of 30 `wiki-ffi` library tests failed when run on the card.

**Cause:** the store reads the active-pack pointer and compares the file's metadata before, during and after the read, to catch a file replaced mid-read. Device probes on the card showed the file's times change with nothing changing the file:
- Right after a write or replacement, the kernel reports the times to the nanosecond, e.g. change time `…761.768387063`.
- About 20 ms later, once FUSE refreshes the attributes from the card, they read rounded: change time `…761.0`, and the modification time even a second earlier (`…762.0` → `…761.0`).
- The inode, link count, size and bytes were unchanged.
- So `current()` reported `CorruptCurrentPointer` for about 20 ms after every activation, long enough for an immediate search or pack removal to fail.

**Fix** (`wiki_pack_format::filesystem`):
- `timestamps_unreliable(path)` holds on the filesystems already exempt from permission bits: FAT, exFAT and, on Android, FUSE.
- `same_file_identity` compares device, inode, single link and size everywhere, and both file times only where they are reliable.
- The three identity checks use it: installed-object hashing (`objects.rs`), export (`export.rs`) and the active-pack pointer (`activation.rs`).
- A replaced file is still a new inode and is still refused (unit test). A same-size in-place rewrite cannot be told from times on such a card at all. The app's folder there is closed to other apps by Android, and concurrent hostile writers stay out of scope (TRUST-003).
- Internal storage and the desktop are unchanged.

## On the A54 after the fixes

- **Instrumented:** `LibraryMoveRecoveryTest` and `RemovableStorageLibraryTest` gave `OK (6 tests)`: install, activate, search, open and reopen on the card, plus the five interrupted moves.
- **Rust store and FFI test binaries on the card** (cross-compiled, temporary folder on the card, run as the shell user because SELinux forbids running them as the app):
  - `android_library`: 27 of 30 pass, down from 19 failures to 2. One test needs a symlink, which exFAT cannot hold; one reads a fixture from the build machine's path.
  - `pack_images`: all but the fixture-path test pass (image packs install and serve from the card).
  - `offline_search`, `activation_kill_harness`, `catalog_manifest_audit` and the media-ownership integration tests pass, except tests that need symlinks, hard links or permission bits.
  - **Expected failures elsewhere:** the `wiki-store` unit tests of `MediaObjectStore` fail on the card because it publishes with hard links, which exFAT lacks. That store is not on the app's path: the app's shared images use `shared_media`, which takes only its lease from that module. The other failures read fixtures or models from the build machine's path, need symlinks or permission bits, or need the app's TLS setup.
- **The real move:** Move here moved the real library (three packs, their images and a 550 MB on-device chat model; "Moved 582 MB of offline data to SD card. Every file was checked.").
  - The phone copy was removed, and the choice saved as the card (`05D9-2CD6`).
  - After a force-stop and relaunch, a search for Moon in the active pack (`simplewiki-sample-images`) listed Moon, Tide, Gravity, Water and Albert Einstein.
  - Moon opened as "offline copy" with its photograph, read from the card.
  - At the owner's request the library now stays on the card.

## Tests

- Rust: 1,576 workspace tests; the `filesystem`, `objects` (a replaced file is refused with and without times), activation and export tests pass.
- Android: 69 instrumented tests in CI (5 new; the workflow's expected count is now 69); unit tests and lint pass.

## CI

`84031e5e`: [Rust workspace 47076846788](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846788), [Platform shells 47076846574](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846574), [Android FFI bridge 47076846561](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846561), [Pack inputs on Windows and macOS 47076846843](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846843), [Android Rust ABI qualification 47076846622](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846622), [Android install smoke 47076846623](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846623), [Android record codec probe 47076846845](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47076846845) passed; the Android FFI bridge ran `OK (69 tests)`.

## Not yet

- **Removing the card on the A54:** it was not taken out by hand. Card removal was handled on the emulator (earlier evidence).
- **FAT32 file size:** FAT32 cannot hold a file over 4 GiB; the A54's card is exFAT.
