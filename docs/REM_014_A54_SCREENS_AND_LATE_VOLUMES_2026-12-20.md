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

## The same defect on desktop, and its fix

Checked on 2026-12-20 in the desktop app, run on a hidden display with scratch data folders (the real app folder was not touched), Work offline on, using the same demo packs.

- **Before the fix:** "Right triangle" was opened with its volume missing, and the volume was imported from the banner. Back in the article (Settings › Return to article), it still showed the notes and the banner. The reader stays mounted while Settings is shown, and nothing told it the library had changed.
- **Fix:**
  - `desktop/src/libraryChanges.ts` holds one app-wide change count.
  - `invokeChanging` runs each library-changing command and then bumps the count, even when the command fails. Those commands are pack installs, official downloads, pack and legacy removals, and saved-article saves and removals.
  - Each reader tab reopens its current *pack* article in place when the count changes (`refreshCurrentReaderArticle`): history is kept, and a page opened in the meantime is never overwritten. Online pages are not refetched.
- **After the fix**, with the same steps: back in the article, both figures were drawn and the banner was gone, with no reopening.
- **Regression tests:** `desktop/scripts/libraryChanges.test.mjs` checks that:
  - a failed call still signals a change;
  - every library-changing command goes through `invokeChanging`, never plain `invoke`;
  - the reader reopens its shown pack article;
  - a refresh replaces only the article still shown.
- The privacy audit test now counts `invokeChanging` calls as well, so routing commands through it cannot hide a network call from the audit.

## Desktop image zoom seen working

In the same run, clicking a figure opened the viewer with its caption. "+" zoomed to 195% and enabled Fit, and Esc closed it back to the article. One finding: a small image opens at 100% of its natural size, which is smaller than it appears in the article (a 64-pixel test image shown at 220 pixels). - **Fixed (2026-12-20):** the article frame now also reports the size it draws the image at, and the viewer never opens a raster smaller than that (it is still capped by the window). The 2× limit on enlarging small rasters still applies when the article drew them smaller. The frame script's pinned CSP hash is updated in `readerLayout.ts` and `tauri.conf.json`. Tests: `the viewer never opens a raster smaller than the article drew it`, plus the message and frame-script checks in `desktop/scripts/imageZoom.test.mjs`. I have not seen it in the running app; the tests check the size calculation and the message.

## Other findings

- **The install review says "No images."** for an article pack whose figures are in a separate image volume ("Article text: CC BY-SA 4.0. No images."), on both the A54 and desktop. That is true of the file but misleading.
  - **Fixed (2026-12-20):** the review now names the volume, carried from the manifest's list of image volumes: "Its images are in image volume enwiki/images/…, installed separately." With two or three volumes it lists them all; with more it names the first three and adds "and N more". A pack that has images of its own credits those first and says "Its other images are in…". Packs with no volumes still say "No images."
  - Tests: `an_article_pack_names_the_image_volumes_its_figures_need` (`wiki-source`) and `the_install_review_names_the_image_volume_an_article_pack_needs` (`wiki-ffi`, the review the apps receive).
- **The phone's Android update broke on-device instrumented runs** (see above). The full suite passed there on 2026-11-26 under Android 16.
  - **Fixed (2026-12-20):** the Android test libraries were upgraded: Espresso 3.5 → 3.7.0, runner 1.6.2 → 1.7.0, AndroidX Test core 1.7.0, test extensions 1.2.1 → 1.3.0.
  - In the side-by-side `.remtest` build, the **full instrumented suite passed on the A54 under Android 17: `OK (85 tests)`** in 210 s. That includes `VolumeArrivesLaterUiTest`, which now runs on the phone for the first time.
  - One earlier single run of `PackImagesUiTest.aTappedFigureOpensFullScreenSurvivesRotationAndCloses` failed (the first run after install; its cause was not captured). It passed in the two runs after that and in the full suite. Watch it for flakiness.
