# REM-021.4: showing the library upgrade

The schema 8 upgrade ([design](REM_021_4_SCHEMA_COMPACTION_2026-12-24.md)) took 10.2 minutes on the owner's A54, and the app showed the reader's online home and a pack manager with no packs and no progress ([REM-021.6, E1](REM_021_6_A54_INSTALL_TIMING_2026-12-24.md#e1-upgrading-the-49-pack-library-to-schema-8)). This records the change that shows it. **Nothing here has been run on a phone or emulator**, and no checklist box is ticked. The schema, the migration's file handling and search are unchanged.

## Interface

- `OfflineLibrary.new_reporting_upgrade(data_dir, observer)` is `new` with a `LibraryUpgradeObserver { progress(done, total) }`, called only when there is something to upgrade: `(0, 0)` while the work is uncounted, then rows copied and rows in all. A callback, as for search rebuild and merge; `new` is unchanged.
- `LibraryError::NoRoomToUpgrade { needed_bytes, free_bytes }` replaces the generic storage error.
- `wiki-store` now also reports `(0, 0)`, once the free-space check has passed. Without it nothing would say an upgrade is running while the old log is folded in and the rows are counted.

## Android

- The reader and the pack manager show "Upgrading your library… Your packs are safe. Keep the app open.", a bar, a percentage ("Preparing…" until counted) and "This can take ten minutes or more, and the bar can stop for a while." The screen is kept on while this card is shown.
- The reader no longer chooses the Wikipedia source merely because the library has not opened yet: it does so only once the library is known to hold no pack, or failed to open for another reason. A source the user chose is kept, and online search and reading stay available.
- Without room: how much is needed and free, that the packs are untouched, and **Try again**. Reopening the app also tries again.
- **The opening belongs to the process** (`SharedOpening`). Before, it ran in the caller's coroutine inside `withContext`: recreating the activity during a long open would have thrown the opened library away and let the next caller open a second one while the first still held the exclusive database lock. Now every caller waits for one opening, which a caller giving up does not stop, and a recreated screen shows its progress again.
- When it finishes the waiting screens get the library and list the packs; no restart.
- Accessibility: the message is a polite live region with a heading; the bar is named "Library upgrade progress" and carries its value. Steps are not announced one by one.

## Desktop

A banner above every screen with the same message and bar, or the no-space sentence. The window asks `offline_library_upgrade` once a second until the library is open; the command never opens or waits for the library. There is no retry button: any later action that needs the library tries again.

## Tests

| What | Where |
|---|---|
| `(0, 0)` first, then the counted total; nothing on a later open | `wiki-store` `library/tests/schema.rs` |
| A version 6 library opened through the exported constructor reports its upgrade and lists its pack; the second open reports nothing | `wiki-ffi` `upgrade_tests` |
| The store's no-space error reaches the apps with both sizes | `wiki-ffi` `upgrade_tests` |
| One opening for concurrent and cancelled callers; progress shown and cleared; no room kept and retried; another failure shows no upgrade; closing waits for it; percentage; choice of source; message | `LibraryUpgradeTest` (JVM) |
| The card's words, bar name and value, indeterminate state, retry button | `a11y/LibraryUpgradeCardTest` (Robolectric) |
| Status across progress, refusal and success | `desktop/src-tauri` `upgrade_tests` |
| What the banner shows, and that it and the command are wired in | `desktop/scripts/libraryUpgrade.test.mjs` |

A process ended during the migration is covered by the existing `a_migration_killed_anywhere_finishes_at_a_later_open`, unchanged.

## Not tested, and limits

- No device or emulator run: the timing of the bar, the card in the real reader and pack manager (their wiring needs the native library, so no JVM test composes them), TalkBack, rotation and backgrounding during a real upgrade.
- **The bar is uneven.** It counts rows: each of the article and title copies is one statement, so it can stand still for minutes, and at 100% the new database is still being flushed.
- **Backgrounded**, the upgrade continues while Android keeps the process. Android may freeze or kill it; there is no foreground service. A killed upgrade starts again from the beginning at the next open.
- Other places that wait for the library (Settings › Storage's move, the offline sheet, a folder import's worker) wait through the upgrade without their own progress.
