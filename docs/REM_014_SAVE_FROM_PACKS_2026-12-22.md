# REM-014.3 — Saving from installed packs (2026-12-22)

**Decision.** Owner decision 18b ([record](OWNER_DECISIONS_2026-12-18.md)): both apps offer Save on every article read from an installed pack and save it with no connection: the pack's own revision, with its images and drawn maps. Online saving stays for articles read online.

No TODO box is ticked by this document.

## What a save from a pack keeps

- The installed article as the pack holds it: its revision, reader HTML, references, image credits and drawn maps.
- The pack's text licence. A custom or older pack is not relabelled with Wikipedia's current licence.
- Every image the article uses that is on the device.
- No network request is made. The FFI call takes no transport, so it cannot make one.

`OfflineLibrary::save_pack_article_offline` (`crates/wiki-ffi/src/saved_offline.rs`) calls `Library::save_pack_article` (`crates/wiki-store/src/library/saved.rs`). It returns nothing if no installed pack holds the page.

## Images: copied at save time

Owner decision 18c ([record](OWNER_DECISIONS_2026-12-18.md)): a saved article owns its bytes and stands on its own whatever happens to the pack, as ADR 0012 §4 and the [saved-store design](REM_008_SAVED_STORE_DESIGN_2026-12-18.md) say for every save. Images are stored twice while the pack is installed. This replaces the first design (`ea301203`), which copied them only before their volume was removed or replaced, and so lost them if the volume file was deleted or damaged outside the app.

- The save copies every image that is on the device into `saved-objects/`, one file per distinct content, shared with other saves and freed with the last one.
- A save that fails (a full disk, say) lists nothing and leaves no file. An earlier save of the page stays.
- Removing or replacing a pack or volume does nothing to saves.
- If a volume file is deleted or damaged, an image a save owns is read from the save's copy.

**Images missing at save time** are counted, noted with "Image not installed", and listed in `saved_images` with no object. If their volume is installed later, the saved copy shows them from the volume. They become the save's own only when the article is saved again: while a pack holds the page and such images are installed, the button reads "Update saved copy" and says why. Nothing is copied in the background. With no pack holding the page, the apps offer no save from a pack, and those images last as long as their volume (or until the article is saved from Wikipedia).

**Schema.** The library stays at version 6 and gains the column `saved.text_license`, added at open if absent. An older app names its columns when it writes, so it can open and write such a library; what it writes has no licence, which is right for Wikipedia saves. The one limit: an older app shows a pack save's licence as Wikipedia's current one, not the pack's. The first design used version 7 so that older apps, which would have removed a volume without copying, refused the library; that reason is gone. Builds of 2026-12-22 that wrote version 7 have the same tables, so version 7 is opened and set back to 6; the next schema version must be 8. Images such a build listed without copying are treated as missing at save time.

## Update rules

- The newest save replaces the saved copy, whatever its revision. The apps say which revision was saved, and which one it replaced if different.
- When the saved revision equals the pack's, the button reads "Saved" and is disabled, unless images the saved copy lacks are now installed (`pack_adds_images` in the article's offline status).
- When it differs, the button reads "Update saved copy", and the panel names the pack's revision (which may be the older one).

## Apps

- **Android** (`OfflineArticleSheet.kt`): a page read from a pack saves from the pack, also with Work offline on. A page read online saves from Wikipedia, also when a pack holds it.
- **Desktop** (`OfflineArticlePanel.tsx`, command `save_pack_offline_article`): the same. The command is not held behind the network gate.

## Tests

| Where | What it checks |
| --- | --- |
| `crates/wiki-ffi/src/saved_offline.rs` | A pack save makes no request and copies every image. After the pack and volume are removed, the reader document, page, credits, licence, image bytes and drawn map are identical. Removing the save frees its files. Missing volume: the save succeeds, counts and notes the missing images, and saving again keeps them. Replacing a saved copy of another revision. |
| `crates/wiki-store/src/library/tests/pack_saves.rs` | Images copied while installed. Volume file deleted or damaged outside the app, with and without a reopen. Injected write, sync, rename, directory-sync and commit failures during the save. Two saves sharing images. Images missing then installed. A newer volume without the saved image. A library without the licence column, and one at version 7. |
| `desktop/scripts/offlineArticle.test.mjs`, `desktop/src-tauri/src/saved_offline.rs` | The button for a pack article, its states, and that it calls the offline command. |
| `android/.../OfflineArticleTextTest.kt`, `a11y/PackSaveButtonTest.kt` | The same on Android, including with Work offline on. |
| `android/app/src/androidTest/.../PackSaveUiTest.kt` | On an emulator: save from the sheet with Work offline on. Compiled locally; CI runs it (the expected count is now 92). |

Commits: `test(rem-014)` then `fix(rem-014)` for each of the library, desktop and Android. Decision 18c: `test(rem-014)` `e368b1a7`, then `fix(rem-014)` `ac5fbfda`.

## Remaining

- Not run by hand in either app, or on a phone with a real pack.

## CI

- First design (copy at removal), exact head `9d177d52261aae029f34b935ffa4bed0f2500491`: eight workflows passed on the first attempt (Rust workspace 51056299822, Android Rust ABI 51056299801, Platform shells 51056299844, Pack inputs on Windows and macOS 51056299686, Desktop launch smoke 51056299723, Desktop Windows and macOS 51056299574, Android install smoke 51056299759, Android record codec probe 51056299721). Android FFI bridge (51056299720) failed one of 92 instrumented tests on its first attempt, `SavedContentUiTest.bookmarkingAndOpeningHistoryReturnToTheReader` (timed out waiting for the bookmark message; it does not touch saving), and passed on re-run (`OK (92 tests)`, including `PackSaveUiTest`). That flake is tracked separately (`8c185069` makes the test report what was on screen).
- Copy at save time (decision 18c), exact head `c3eb9c5bd86e271483b7a2d4bb40f64d94effe2a`: all nine workflows passed on the first attempt: Rust workspace 51063900351, Android FFI bridge 51063900329 (92 tests), Android Rust ABI 51063900282, Platform shells 51063900256, Pack inputs on Windows and macOS 51063900264, Desktop launch smoke 51063900162, Desktop Windows and macOS 51063900070, Android install smoke 51063900092, Android record codec probe 51063900081.

## A54 check and the navigation-bar fix (2026-12-22)

- Release of `532552cb` (signed with the release key, installed over the real app with its data kept): with Work offline on, Save on *Hypotenuse* from its installed pack gave "Saved offline: 27 KB with 3 images · revision 1375841497" and the button became "Saved". The test save was then removed, and Work offline and the search source were restored.
- Found on the A54 (three-button navigation): the Offline sheet opened half expanded, so after a save its lower controls lay under the navigation buttons, and a tap on "Remove saved copy" pressed Home. `10a97fe8` adds `PackSaveUiTest.afterASaveEveryControlIsAboveTheNavigationBar` (failed on the local API 36 emulator set to three-button navigation: "Manage packs" ended at 2299, the bar starts at 2214); `16018f7d` opens the sheet fully. Exact head `16018f7d`: Rust workspace 51072076253, Android FFI bridge 51072076375 (`OK (93 tests)`), Android install smoke 51072076415, Platform shells 51072076258 passed. The fix is not yet on the A54.
