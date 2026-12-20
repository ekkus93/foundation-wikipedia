# REM-014 on the A54: availability screens and volumes that arrive later (2026-12-20)

**Phone:** the owner's Samsung Galaxy A54 (`R5CW31AX4FL`), now on Android 17 (API 37).
- The release APK was built from `965ecbdd`, and its signing certificate SHA-256 is `4b4687ed…8889`. It was installed over the existing app with `install -r`, so data was kept (first install 2026-12-04, updated 2026-12-20 01:11).
- Destructive steps ran in the side-by-side `.remtest` debug build, which has its own library; the real library was not changed.
- **Demo packs:** three small custom packs written by the shared test helpers (`crates/wiki-ffi/tests/support`), copied to `Download/rem014-demo/`:
  - an article pack whose two figures are in an image volume;
  - that image volume;
  - an article with two recorded omissions.

## REM-014.1 screens seen on the phone

| Screen | What the A54 showed |
| --- | --- |
| Real library, Settings › Wikipedia & Offline Data | Every installed pack (biology 01–14, chemistry 01–07, earthspace 01–04, cs 01–02) reads "Text and images installed." |
| Pack installed without its volume | "Text installed. Images incomplete." Then "Image volume enwiki/images/missing-volume is not installed." and an "Import enwiki/images/missing-volume from a file" button. |
| Its article | Each figure is replaced by "Image not installed: it is in image volume enwiki/images/missing-volume." with its caption kept. The banner reads "2 images in this article are not available offline." with a "Manage image volumes" button that opens the pack settings. |
| Volume imported from that button | The pack reads "Text and images installed.", and the article draws both figures. |
| Article with recorded omissions | The bottom line reads "Left out of this pack: too large to pack (1), map not drawn (1).", with no repair button. The pack reads "Text and images installed." |

With the desktop check of 2026-12-18 (`REM_014_1_AVAILABILITY_STATES_2026-12-18.md`), both apps' screens have now been seen.

## Defect found: an open article stayed stale when its volume arrived (REM-014.4)

- **Before the fix**, on the release build: after the volume was imported, the article that was already open kept its "Image not installed" notes and banner. Opening it again from search changed nothing. Only an app restart showed the figures.
- **Cause:** the reader reloads a page only when the library object, the page, the theme or a citation highlight changes. Installing a pack or volume changes none of these.
- **Fix:**
  - `RustOfflineLibrary.contentChanges` counts every call that can change what articles show: pack and volume installs (stream, file and official download), pack and legacy removals, and saved-article saves and removals.
  - `ArticleReader` reloads the open offline page when that count changes. Online pages are not refetched for it.
- **After the fix**, in the `.remtest` build with the same steps: once the volume was imported and the reader reopened from Settings, the open article drew both figures and dropped the banner, with no reopening or restart.
- **Regression test:** `VolumeArrivesLaterUiTest.anOpenArticleShowsItsFiguresOnceTheirVolumeIsInstalled`. CI's instrumented count rises from 84 to 85.
  - It could not run on the A54: on Android 17, Espresso's input injection fails before any step (`NoSuchMethodException: InputManager.getInstance`). The existing `PackImagesUiTest` fails the same way there.
  - CI's API 35 emulator runs it.
  - Updating Espresso for Android 17 is a follow-up and needs a dependency download.

## Other findings

- **The install review says "No images."** for an article pack whose figures are in a separate image volume ("Article text: CC BY-SA 4.0. No images."). That is true of the file but misleading. It should say which image volume the figures need. Not fixed yet.
- **The phone's Android update broke on-device instrumented runs** (see above). The full suite passed there on 2026-11-26 under Android 16.
