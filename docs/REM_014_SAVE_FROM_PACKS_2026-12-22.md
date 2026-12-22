# REM-014.3 — Saving from installed packs (2026-12-22)

**Decision.** Owner decision 18b ([record](OWNER_DECISIONS_2026-12-18.md)): both apps offer Save on every article read from an installed pack and save it with no connection: the pack's own revision, with its images and drawn maps. Online saving stays for articles read online.

No TODO box is ticked by this document.

## What a save from a pack keeps

- The installed article as the pack holds it: its revision, reader HTML, references, image credits and drawn maps.
- The pack's text licence. A custom or older pack is not relabelled with Wikipedia's current licence.
- Every image the article uses that is on the device.
- No network request is made. The FFI call takes no transport, so it cannot make one.

`OfflineLibrary::save_pack_article_offline` (`crates/wiki-ffi/src/saved_offline.rs`) calls `Library::save_pack_article` (`crates/wiki-store/src/library/saved.rs`). It returns nothing if no installed pack holds the page.

## Images: listed while the volume is installed, copied before it goes

This changes the ownership rule of the [saved-store design](REM_008_SAVED_STORE_DESIGN_2026-12-18.md) and ADR 0012 §4 ("saves always own their bytes"), **for saves made from a pack only**. The task for decision 18b asked for no duplicated bytes while the pack is installed and for the images to be kept when it is removed. An image volume is one file, so the two can only both hold by copying at removal time (R-008 allows this: "materializing a protected saved copy first if needed").

- At save time the save lists its images and copies none that a ready volume holds. Only the article record is written.
- Before a volume is removed or replaced, every image a save lists, and no other ready volume holds, is copied into `saved-objects/`.
- If the copy fails (a full disk, say), the volume stays. A removal by the user reports the failure. A volume a newer version replaces is left installed and retired at a later open.
- An image the volume can no longer give (its file gone or damaged) is skipped. Removal is not blocked.
- A listed image that was not on the device has a `saved_images` row and no object. It is shown with the reader's "Image not installed" note. If its volume is installed later, the saved copy shows it, and keeps it when that volume is removed.

**What this does not protect against.** A volume file that is deleted or damaged outside the app (not removed through it) loses the images of saves made from it that were not yet copied. The text stays, and the images show as unavailable. Saves made from Wikipedia still copy their images at once.

**Schema.** Library version 7 adds `saved.text_license`. An older app refuses a version 7 library, which matters: it would remove a volume without copying listed images.

## Update rules

- The newest save replaces the saved copy, whatever its revision. The apps say which revision was saved, and which one it replaced if different.
- When the saved revision equals the pack's, the button reads "Saved" and is disabled.
- When it differs, the button reads "Update saved copy", and the panel names the pack's revision (which may be the older one).

## Apps

- **Android** (`OfflineArticleSheet.kt`): a page read from a pack saves from the pack, also with Work offline on. A page read online saves from Wikipedia, also when a pack holds it.
- **Desktop** (`OfflineArticlePanel.tsx`, command `save_pack_offline_article`): the same. The command is not held behind the network gate.

## Tests

| Where | What it checks |
| --- | --- |
| `crates/wiki-ffi/src/saved_offline.rs` | A pack save makes no request and writes only the record while the pack is installed. After the pack and volume are removed, the reader document, page, credits, licence, image bytes and drawn map are identical. Removing the save frees its files. Missing volume: the save succeeds, counts and notes the missing images, and keeps them once the volume has come and gone. Replacing a saved copy of another revision. |
| `crates/wiki-store/src/library/tests/pack_saves.rs` | Injected write, sync, rename, directory-sync and commit failures while copying at volume removal. Damaged and vanished volume files. A newer volume without the saved image. Upgrade of a version 6 library. |
| `desktop/scripts/offlineArticle.test.mjs`, `desktop/src-tauri/src/saved_offline.rs` | The button for a pack article, its states, and that it calls the offline command. |
| `android/.../OfflineArticleTextTest.kt`, `a11y/PackSaveButtonTest.kt` | The same on Android, including with Work offline on. |
| `android/app/src/androidTest/.../PackSaveUiTest.kt` | On an emulator: save from the sheet with Work offline on. Compiled locally; CI runs it (the expected count is now 92). |

Commits: `test(rem-014)` then `fix(rem-014)` for each of the library, desktop and Android.

## Remaining

- Exact-head CI is not recorded here.
- Not run by hand in either app, or on a phone with a real pack.
- The owner has not been asked to accept the change to "saves always own their bytes" described above. The alternative is to copy the images at save time, which stores them twice while the pack is installed.
