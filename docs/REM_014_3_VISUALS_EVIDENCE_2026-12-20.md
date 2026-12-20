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

## Update (2026-12-20): layout MathML fix

`f3571ace` (CI on that head: Rust workspace, Android FFI bridge, Platform shells, 3/3 passed):

- Both the pack and online reader cleanups dropped standard layout MathML: `width`, `height`, `depth`, `voffset`, `columnspan` and `rowspan`, plus the `mprescripts` and `none` elements. *Hypotenuse* lost a 2em `mspace` gap, and an isotope written with prescripts (¹⁴₆C) collapsed into the wrong scripts. These are now allowed. None of them can carry a URL or script.
- The pack build wrote a self-closed math element (`<none/>`) without closing it, so it could take in the siblings after it. It is now closed.
- Tests: `reader_document::tests::layout_mathml_survives_both_reader_cleanups` and `rendered_article::tests::layout_mathml_and_empty_elements_survive_the_pack_build`. Both failed before the fix.

Math fonts are still not checked: formulas render with the platform's MathML support and system math fonts.

## Update (2026-12-20): formulas looked at on the A54

**Setup.** Galaxy A54 (R5CW31AX4FL), side-by-side `.remtest` debug build of `041ad82f` or later. Article "Quadratic formula", revision 1387897432, opened live from Wikipedia in the app's reader. The online view uses the same sanitiser path for MathML and the same reader stylesheet as pack articles. No pack article was used, so this is a styling observation, not offline evidence.

**What renders well:**
- The aligned derivation (`mtable`) keeps its two columns, with the equals signs lined up.
- Fractions draw with a bar.
- The square root draws its radical with an overline across the radicand.
- Plus-minus, minus and italic variables are all present.
- Inline formulas in running text (`y = ax² + bx + c`) sit on the text line.

**Weaknesses seen:**
- **Mixed fonts:** variables are italic serif, but digits and operators fall back to the sans interface font, for example "4ac", "= 0" and "2a".
- **Superscripts:** exponents sit high and slightly detached ("4a²x²"). The radical sign is small next to its radicand.

All of this is legible and correct, but not typeset like Wikipedia's own math rendering. The app ships no math font, so Android's WebView falls back to system fonts.

**Status.** This records what the formulas look like; it does not close the gap. Whether to bundle an open math font (for example STIX Two Math or Latin Modern Math, both under the SIL Open Font License) is an owner decision. Until then, REM-014.3 stays open on formula fonts and on drawn maps in saved copies.
