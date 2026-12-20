# REM-014.3 science and maths visuals: evidence so far (2026-12-20)

REM-014.3 asks for representative science and maths visuals to be checked through build, conversion, export, save and migration. That covers SVG, formulas and resources, diagram zoom and labels, captions and references, and source, creator, licence and derivation credits.

This doc collects what is tested, where it passed exact-head CI, and what is still missing. The starting point was `REM_014_3_VISUALS_COVERAGE_SURVEY_2026-12-18.md`.

**Status: not ready to tick.** The gaps listed at the end are still open.

## Covered, with exact-head CI

| Stage | What is checked | Test | CI |
| --- | --- | --- | --- |
| Build | SVG, WebP, drawn maps, credits for 5 objects; GIF first-frame still credited with the "animation is online only" note | `public_dump_pack::tests::the_exported_sample_credits_every_embedded_media_object`, `a_large_animation_is_packed_as_a_credited_still_through_export` | `edeffaaf`, 7/7 |
| Export | Stored article equals the built one (`export_sample`) | as above | `edeffaaf` |
| Conversion to v2 | The exported sample (3 diagrams, 2 drawn maps) converts and installs with an identical article; every image resolves to the builder's bytes | `converting_the_exported_sample_keeps_every_credit_and_visual` | `edeffaaf` |
| Save | Real *Hypotenuse*: every `<math>` and `<figcaption>` kept, identical footnote targets, reference list kept, every image credited with creator, licence and `https` source | `saved_offline::tests::a_saved_article_keeps_its_formulas_captions_references_and_image_credits` | `edeffaaf` |
| Migration | An old-layout save moves into the library with the article, reader HTML, credits and image bytes identical | `migrating_an_old_save_keeps_the_article_and_its_credits_identical` | `edeffaaf` |
| Labels | Three real Commons diagrams keep every text label's wording, position and style through SVG cleanup | `pack_svg::tests::real_diagrams_keep_every_label_its_place_and_its_style` | `965ecbdd`, 6/6 |
| Zoom, Android | A tapped figure opens full screen, survives rotation and closes | `PackImagesUiTest.aTappedFigureOpensFullScreenSurvivesRotationAndCloses` | CI emulator (API 35) |
| Zoom, desktop | Viewer logic, message checks, frame script, accessibility wiring | `desktop/scripts/imageZoom.test.mjs` | `edeffaaf` |

**Desktop zoom seen running (2026-12-20).** In the app on a hidden display:
- clicking a figure opened the viewer with its caption;
- "+" zoomed to 195%;
- Esc closed it back to the article.

One finding: a small raster opened smaller than the article drew it. It is fixed in `d00c1629` (see `REM_014_A54_SCREENS_AND_LATE_VOLUMES_2026-12-20.md`), and CI was still running on it when this was written.

## Still missing

- **Formula fonts and styling:** no stage checks that formulas render with the intended math fonts or CSS. Tests only check that the `<math>` markup survives.
- **Drawn maps through save and migration:** saves come from online renderings, where maps are not drawn by the builder. Whether a pack article's drawn map should survive a save needs a decision before a test can be written.
- **The PNG inside an SVG beyond build:** credited at build time only. Not followed through conversion, save or migration.
- **Real fixtures:** *Hypotenuse* is the only real article with image files. There is no real photo, GIF, map or reference-heavy maths article with its images in the fixtures.
- **Android zoom on the A54:** it can't run there now. Since the phone's Android 17 update, Espresso's input injection fails (`NoSuchMethodException: InputManager.getInstance`). It runs on CI's API 35 emulator.
