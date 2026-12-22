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

## Update (2026-12-20): bundled math font

The owner chose to bundle STIX Two Math (2026-12-20). Commit `7e22db9d`, exact-head CI 6/6:
- Rust workspace
- Platform shells
- Android FFI bridge
- Android install smoke
- Desktop launch smoke
- Desktop Windows and macOS

**Font.** STIX Two Math 2.13 b171, `fonts/static_otf/STIXTwoMath-Regular.otf` at stipub/stixfonts tag `v2.13b171` (commit `744a22a4`). The download's git blob hash `29aa3b94…` matches the tagged tree; SHA-256 `3a5f3f26f40d5698b3c62dd085d48d6663696a3f80825aab8b553d5097518e8c`, 838,652 bytes. Licence: SIL Open Font License 1.1, with reserved font name "TM Math". It is shipped unmodified.

**Android:**
- `res/font/stix_two_math.otf` is served at `https://foundation.invalid/fonts/stix_two_math.otf`, one of the exact bundled names `ReaderLinks.fontName` accepts (now seven).
- The reader stylesheet (`wiki-source` `STYLE`) declares it and uses it only for `math{font-family:"STIX Two Math",math}`.
- The licence text ships as `res/raw/ofl_stix_two.txt`, and About credits it.
- Tests: `fonts_come_only_from_the_bundled_files_at_the_reader_origin` (seven files, plus the math rule) and `ReaderLinksTest.onlyTheBundledFontsAreServedAtTheReaderOrigin` (seven).

**Desktop:**
- The app binary carries the same file (`include_bytes!`) and serves it at `/fonts/stix_two_math.otf` on its own `packimage` scheme, with `Access-Control-Allow-Origin: *`, because the sandboxed article frame is an opaque origin.
- The frame's CSP changed from `font-src 'none'` to the `packimage` sources only, and the window CSP gained a matching `font-src`.
- The stylesheet names only the current platform's scheme address, so it never tries the other one.
- The installer ships the licence as `licenses/OFL-STIX-Two-Math.txt`, and About credits the font.
- Tests in `privacyClaims.test.mjs`: frames load fonts only from the app scheme, never from the network, and the window CSP is pinned; a new test pins the per-platform font address.

**Seen on devices** ("Quadratic formula", revision 1387897432, opened live):
- **A54 (`.remtest` build):** the derivation now uses one math typeface. Brackets stretch around fractions, root signs are full size and digits match the letters. This replaces the mixed serif and sans rendering recorded above.
- **Desktop (Linux, WebKitGTK, throwaway data folders):** the same article renders in STIX. The only other math font installed, DejaVu Math TeX Gyre, has visibly different letterforms.

**Status.** The formula-font gap is closed. REM-014.3 stays open only for the owner's decision on drawn maps in saved copies.

## Owner decision (2026-12-22): drawn maps in saved copies

Saving an article whose pack version has a map drawn offline by the builder keeps that drawn map in the saved copy, so it still shows offline after the pack is removed (owner, 2026-12-22, choosing it over showing the map as online-only like the online rendering). Implementation and test to follow under REM-014.3.

## Drawn maps in saved copies (2026-12-22)

**Gap.** A save always renders the article from Wikipedia, where each interactive map is only a "Map (online only)" note. So a saved copy of a pack article lost the pack's drawn map once the pack was removed.

**Design** (`keep_drawn_maps` in `crates/wiki-ffi/src/saved_offline.rs`):
- The save keeps the current online revision, as before. Before it is stored, each map note is given a drawn map already on the device: from the installed pack's copy of the page, or else from the saved copy being replaced. So a later update, after the pack is gone, does not drop the map.
- The map is copied into the save, so the saved store owns it like any saved image: stored once per content, kept when the pack goes, freed with the last save that lists it.
- Maps are matched by the stored note, which states the centre and zoom. A newer revision than the pack's keeps the map where the note is unchanged. A moved map stays online only. A note without a centre is matched only when the revision and all the notes are the same.
- Readers pair the n-th drawn map with the n-th note, so matching stops at the first note with no map.
- A map whose image volume is missing, or a copy that cannot be read, does not fail the save; that note stays.

**Why not save the pack's article instead.** Saving means "keep the current revision", and packs are usually older. Copying only the maps keeps one save path, and works for the same and for a newer revision.

**Limit of the match.** On a newer revision, a map with the same centre and zoom may have different shapes or markers than when the pack was built. The pack's drawing is still the one shown, with its credits.

**Tests** (`crates/wiki-ffi/src/saved_offline.rs`; replayed Wikipedia replies with one map added to *Hypotenuse*, a synthetic SVG standing in for the builder's drawing, no network):

| Test | What it checks |
| --- | --- |
| `a_saved_pack_article_keeps_its_drawn_map_after_the_pack_is_removed` | After the pack and its volume are removed, the saved page shows the stored map, byte for byte, with the OpenStreetMap contributors / ODbL credit. An update keeps it. Removing the save frees it. |
| `updating_an_older_save_takes_the_installed_packs_drawn_map` | A save made without the map gains it when updated with the pack installed. |
| `a_newer_revision_keeps_the_drawn_map_only_for_the_same_map` | A pack of another revision gives the map for the same place, and not for a moved one. |

The existing saved-store tests, including old saves without maps and their migration, pass unchanged.

**Commits:** `test(rem-014): a saved pack article keeps its drawn map after the pack is removed`, then `fix(rem-014): keep a pack's drawn maps in the saved copy`.

**Remains:**
- **Neither app offers Save for a page that only a pack holds.** The button appears for such a page only when a saved copy already exists ("Update saved copy"). So the map is kept through an update, not by saving a pack page for the first time. Offering Save there is a UI change.
- Saving still needs a connection, even when a pack holds the page.
- Not yet run in either app on a device with a real pack map.
- Exact-head CI on `ffa8a478f` (contains the drawn-map test and fix): all five workflows triggered passed (51046491816, 51046491879, 51046491970, 51046491999, 51046492095).

## Saving from installed packs (2026-12-22)

Owner decision 18b closes the first two gaps listed above: both apps now offer Save on an article read from an installed pack, and it needs no connection. Design, tests and what remains: [REM_014_SAVE_FROM_PACKS_2026-12-22.md](REM_014_SAVE_FROM_PACKS_2026-12-22.md).

## Status (2026-12-22)

REM-014.3 stays open. Closed since the list under "Still missing": formula fonts (bundled math font) and drawn maps through save (owner decisions 18a–18c, with exact-head CI). Still open:
- **The PNG inside an SVG** is credited at build time only, not followed through conversion, save or migration.
- **Real fixtures:** no real photo, GIF, map or reference-heavy maths article with its images in the fixtures; *Hypotenuse* is the only one.
- **Android image zoom** is tested only on CI's emulator; it can't run on the A54 since its Android 17 update.
