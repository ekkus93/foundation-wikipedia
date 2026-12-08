# MOBPACK-004: the Storage screen said there was no card (2026-12-07)

## The gap

On the A54, with the whole maths series installed on the microSD card, Settings › Storage said: "No memory card is available. Insert one formatted as portable storage to keep offline data on it."

The card was mounted. `sm list-volumes` showed `public:179,1 mounted 05D9-2CD6`, and the library sat on it: 74 packs, 48,310 files.

**The cause.** `StorageSection` listed no locations until it had added up the size of every file in the library (`LibraryLocation.treeBytes`). It did that in the same step as the listing. Until then the list was empty, and an empty list was displayed as "no card".
- **Timing:** the app started at 21:22:09. The locations appeared at 21:33:43, about 11 minutes later.
- **The final screen:** "✓ SD card · 46 GB free", "Offline data here: 5.0 GB", and "Phone storage · 13 GB free".
- **Why so slow:** the count ran while the app's startup check of the 74 packs was also reading the card. The app's worker threads were waiting on I/O (`D` state in `top`).

No data was at risk. The library opened from the card the whole time.

## The change

`StorageSection` lists the locations first and shows them at once. The library's size follows.
- **While counting:** the chosen location shows "Offline data here: counting…".
- **Before the listing finishes:** the screen shows "Checking storage…". "No memory card is available" appears only once the locations are known and none is removable.
- **Test hook:** the section takes a `measure` parameter, defaulting to `LibraryLocation.treeBytes`, so a test can hold the count open.

## Test

`StorageSectionUiTest.locationsAreListedWhileTheLibrarySizeIsStillBeingCounted` blocks the size count. While it is blocked, the test requires "Phone storage" and "Offline data here: counting…" to be shown. Once the count is released, it requires the counted size.

**Results on a local API 35 emulator:**
- **Against the old screen** (only the `measure` hook added): it failed, timing out after 15 s waiting for "Phone storage".
- **With the change:** it passed. The full instrumented suite passed on a fresh install with `OK (80 tests)`, and the bridge workflow now expects `OK (80 tests)`.
- **A discarded first draft:** it also asserted that "No memory card is available" is not shown at first. That cannot be checked on an emulator with no card, where the message is correct a moment later, so it was dropped.

## CI on `6cacacbc` (exact head)

All four workflows passed:
- [Android FFI bridge 47997030119](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47997030119): `OK (80 tests)`, including `StorageSectionUiTest.locationsAreListedWhileTheLibrarySizeIsStillBeingCounted`;
- [Rust workspace 47997030135](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47997030135);
- [Android install smoke 47997030163](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47997030163);
- [Platform shells 47997030081](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47997030081).

The signed release build of `6cacacbc` (certificate SHA-256 `4b4687ed…ec8889`, arm64 only) was installed on the A54 as an update at 22:02. All 74 packs remained on the card.
