# REM-014.3 visuals coverage survey (2026-12-18)

Read-only survey (grep/read only; nothing built or run). Every "test proves" claim below comes from test names and a skim of their bodies, not from running them. Items marked **(unverified)** were not read closely.

## Representative real fixtures

| Fixture | Content | Used by |
|---|---|---|
| `fixtures/wikimedia/enwiki/hypotenuse-1383416967.{parse,images}.json` + `commonswiki/{Hypotenuse,Pythagorean,Trigono_sine_en2}.svg` | enwiki *Hypotenuse*: 3 real SVG diagrams and math, with image metadata (creator/licence) | `public_dump_pack.rs` (`replay()` :1408, `dump()` :1631, `export_sample` :4593), `saved_offline.rs` (:430), `wiki-ffi/tests/offline_matrix.rs` (:66-83), `rendered_article.rs` (`HYPOTENUSE`) |
| `enwiki/rag003/*.parse.json.zst` (euler-s-identity, pythagorean-theorem, fourier-transform, matrix, derivative, pi, black-hole and more) | Real science/math articles with MathML, with no image bytes or metadata | `offline_matrix.rs` (Euler's identity, `<math` check :402-412), RAG tests |
| `enwiki/qa003/mercury-…`, `jawiki/qa003/潮汐-…`, `ruwiki/qa003/гипотенуза-…` | Non-English science/math parse JSON | QA tests. Not used for visuals **(unverified)**. |

- No real fixture covers a raster PNG/JPEG/WebP photo, an animated GIF, or a Kartographer map.
- Those are synthetic or inline in tests: `image_reencode.rs` `png()`/`gif_with()`, `public_dump_pack.rs` `sample_maps` :4520, and `reader_document.rs` `TOKYO_MAP`.
- There is no fixture for a real `<figcaption>` plus a reference list (`mw-references`, `cite_note`) beyond the Hypotenuse caption.

## Matrix (test name — file)

Legend: "none" = no test found. Credit = creator, licence, source URL and derivation note.

| Visual kind | Build | v2 conversion | Export | Save | Migration | Reader zoom/labels |
|---|---|---|---|---|---|---|
| **SVG (sanitized vector)** | `diagrams_are_packed_as_lossless_webp_and_say_so`, `an_svg_the_sanitiser_refuses_is_packed_as_its_rendering`, `an_svg_that_only_wraps_a_png_is_packed_as_that_png`, `an_svg_with_neither_a_vector_nor_a_rendering_is_left_out`, `an_svg_that_does_not_match_its_stated_hash…` (all `public_dump_pack.rs`); `pack_svg.rs` sanitiser tests (`a_drawing_keeps_everything_drawn…`, `scripts_handlers_and_foreign_content_are_refused`, …). All use the Hypotenuse fixture or inline hostile SVG. | `converted_packs_install_and_read_back_with_each_image_shipped_once` (`convert_v2/tests.rs`). The images are probably synthetic, so SVG is **unverified**. | `the_exported_sample_credits_every_embedded_media_object` (`public_dump_pack.rs:4644`) covers the `SanitizedSvg` derivation and per-asset audit with negative strips. `a_build_started_from_the_workspace_is_followed_and_its_pack_kept` (:4819) covers `export_job`; whether it checks SVG credits is **unverified**. | `a_saved_article_opens_offline_with_its_images_until_it_is_removed` (`saved_offline.rs:520`, Hypotenuse SVGs) | `an_old_layout_save_moves_into_the_librarys_indexed_store` (:657) uses PNG-like synthetic images. Not SVG-specific. | none for SVG at 100%, nor for zoom at 3–4x |
| **MathML formula** | `pack_articles_keep_mathml_formulas` (`reader_document.rs:1848`, sanitizer only); `a_real_revision_reads_as_sections_with_math_and_required_images`, `infoboxes_tables_display_math_and_galleries_become_blocks` (`rendered_article.rs`) | none | none | `real_articles_of_every_kind_read_offline…` (`offline_matrix.rs:372`) asserts `<math` survives pack→library→read. No save test checks math. | none | none |
| **Math CSS/fonts** | `fonts_come_only_from_the_bundled_files_at_the_reader_origin` (`reader_document.rs:1574`, text fonts, not math fonts) | none | none | none | none | none. The `math` tag and attribute allow-lists are `reader_document.rs:463-497`, with no rendering test. |
| **Raster PNG/JPEG/WebP derivations** | `image_reencode.rs`: `a_photo_png_becomes_jpeg_and_a_diagram_or_transparent_one_stays_lossless`, `a_png_becomes_smaller_lossless_webp_with_identical_pixels`, `a_photo_webp_becomes_jpeg…`, `jpeg_and_webp_are_kept_as_they_are`. These are synthetic bytes. `pack_media.rs`: `raster_bytes_must_be_the_declared_format…`, `jpeg_and_webp_dimensions_are_read_and_capped` | same as SVG row (`…each_image_shipped_once`) | the sample export covers LosslessWebp (`webp` branch :4648) | `saved_articles.rs`: `a_saved_article_reopens_offline_with_its_images`; `library/tests.rs`: `saves_share_bytes_and_the_last_owner_reclaims_them` (synthetic `png()` :224) | `old_saves_move_in_by_rename_keeping_every_detail_and_survive_a_move` (`library/tests.rs:2685`, synthetic) | none |
| **Animated GIF → still** | `a_still_gif_becomes_lossless_webp`, `png_colour_management_and_animation_are_never_re_encoded` (`image_reencode.rs`); the `huge_gif` case at `public_dump_pack.rs:3438` (large GIF packed as a still) | none | none. The sample export has no GIF. | none | none | `an_animation_packed_as_a_still_is_labelled_where_it_is_shown` (`reader_document.rs:1178`, label only) |
| **Embedded PNG from SVG** | `an_svg_that_only_wraps_a_png_is_packed_as_that_png` (`public_dump_pack.rs:4014`, real Rapastinel shape); `pack_svg.rs`: `an_svg_that_only_wraps_one_png_gives_that_png`, `anything_more_than_one_wrapped_png_is_not_unwrapped` | none | none | none | none | none |
| **Drawn maps (RenderedMap)** | `interactive_maps_are_drawn_from_the_base_map_and_the_articles_data`, `maps_take_street_detail_from_an_extract_covering_them_and_credit_it`, `undrawn_maps_are_recorded_as_omitted_once` | none (maps in a v2 pack are **unverified**) | the sample export includes 2 maps with `RenderedMap` derivations and credits (:4644) | none | none | `a_pack_shows_its_drawn_maps_in_place_of_the_stored_notes`, `interactive_maps_become_a_labelled_note_and_nothing_is_loaded` (`reader_document.rs`); the labels are text only. Zoom: none. |
| **Captions** | `rendered_article.rs` `emit_media(caption)` :376 and the `<figcaption>` fixtures at :1245 and :1282, covered by `a_real_revision_reads_as_sections…` | none | none | none | none | the CSS sets `figcaption` to 0.85em (`reader_document.rs:742`); no legibility test |
| **References/footnotes** | none specific. The `a_cited_paragraph_is_highlighted_in_place` family concerns AI citations, not article references. | none | none | none | none | none |
| **Per-media credits** | `the_exported_sample_credits_every_embedded_media_object` (:4644); `corrupt_or_unattributed_objects_fail_closed` (`media_completeness.rs:48`); `every_image_is_credited_with_its_file_page_and_derivation`, `drawn_maps_are_credited_with_their_own_creator_and_licence`, `untrusted_metadata_is_escaped…` (`attribution.rs`) | `reused_image_dependency_stays_resolvable_and_credits_survive` (`convert_v2/tests.rs:863`, synthetic creators) | same as build (audit_article); `export_job` re-verifies the exported packs (`workspace.rs:1017`) but I did not see it assert credit equality **(unverified)** | `saved_offline.rs`: `removing_old_packs_keeps_images_several_saved_articles_share` (:775) compares `attribution_html` after removal (:883). `saved_articles.rs` fixtures use `creator: "Synthetic"`. | `old_saves_move_in_by_rename_keeping_every_detail…`; whether it compares credits is **unverified** | none |
| **Omissions** | `public_dump_pack` omission tests (REM-014.2) | none | none | `a_saved_article_keeps_its_recorded_omissions` (`library/tests.rs:2506`) | the same detail test, **unverified** | n/a |

## Diagram zoom and labels

- **Android**: `ImageViewer.kt` is a second WebView with `setSupportZoom(true)`, `builtInZoomControls`, and a `paneTitle` of "Image, full screen. Pinch to zoom." (lines 51-61). `ArticleReader.kt` opens it via `tappedImage()` (:142, :738, :831, :927). Under `android/app/src/test` and `androidTest`, no file mentions zoom or ImageViewer. `ArticleReaderUiTest.kt` has no image or zoom case.
- **Desktop**: grep finds no zoom, lightbox, enlarge or magnify code in `desktop/src` (`OnlineReader.tsx`, `OfflineArticlePanel.tsx`), and no desktop test file for it. Desktop images are `img{max-width:100%;height:auto}` (`reader_document.rs:747`). A desktop reader cannot zoom a diagram, so small SVG labels may be illegible **(unverified at runtime)**.
- No test anywhere measures label legibility. Sanitised SVGs keep `<text>` (the `pack_svg` tests keep "everything drawn"), but nothing renders or checks it.

## Cells with no test (priority-relevant)

- Math formulas through save and migration.
- Math fonts and CSS at every stage.
- References/footnotes at every stage.
- Captions through conversion, export, save and migration.
- SVG through v2 conversion and migration.
- GIF still through conversion, export, save and migration.
- Embedded PNG from SVG beyond build.
- Maps through conversion, save and migration.
- Credits through migration, and credits through `export_job` equality.
- Zoom, desktop and Android, entirely.

## Top 5 gap tests (smallest first, with reuse)

1. **Credits and visuals survive save → migration (Hypotenuse).** Extend `an_old_layout_save_moves_into_the_librarys_indexed_store` (`saved_offline.rs:657`) or add a sibling. Build the old-layout save from the Hypotenuse fixture using `old_layout_save` (:616) and the fixture constants (:430-482). After migration, assert that `attribution_html` contains each SVG's creator, licence, file page and "SanitizedSvg"-style derivation note, and that `<math` and the `<figcaption>` text are present in the document. Reuses the `a_saved_article_opens_offline_with_its_images…` setup (:520).
2. **Credit equality through `export_job` and v2 conversion with real credits.** After the `export_sample` export (`public_dump_pack.rs:4593`), run `convert_v2` on that pack (helpers in `convert_v2/tests.rs`) and assert that `audit_article`/credit fields (creator, licence, source URL, derivation) for all 5 objects, including the 2 `RenderedMap`s, are equal before and after. This reuses `the_exported_sample_credits_every_embedded_media_object` (:4644) and `reused_image_dependency_stays_resolvable_and_credits_survive` (`convert_v2/tests.rs:863`).
3. **A math and references article survives save.** Use `rag003/euler-s-identity-1388094100.parse.json.zst` or `pythagorean-theorem-…`, loaded as in `offline_matrix.rs:55-66`, through the save path (`saved_offline.rs` helpers, `a_saved_article_opens_offline…` pattern). Assert that `<math`, an `mw-references`/`cite_note` marker and an in-article citation anchor survive. This closes math × save and references × save in a single test, because no references test exists today.
4. **GIF still plus embedded-PNG-from-SVG credit chain.** Add a build test: a Replay transport with a small animated GIF (`gif_with`, `image_reencode.rs:368`) and a PNG-wrapping SVG (`svg_download`, `public_dump_pack.rs:3986`). Assert that the exported asset has a `FirstFrameStill`/`LosslessWebp` derivation, creator/licence preserved, and that the reader labels the still (`reader_document.rs:1178`). Then save it and compare `attribution_html`.
5. **Zoom/label smoke tests.**
   - Android: an `androidTest` in `ArticleReaderUiTest.kt` that opens an SVG, taps it via `tappedImage`, asserts the `ImageViewer` pane title "Image, full screen. Pinch to zoom.", and asserts `settings.supportZoom`. A JVM-only test of the `ImageViewer` HTML wrapper is cheaper **(unverified: whether it is separable)**.
   - Desktop: there is no code to test, so first record the gap in the TODO. Sanitised-SVG label legibility can be checked cheaply as a Rust test that every `<text>` in `Trigono_sine_en2.svg` survives `pack_svg` sanitising (reuse `a_drawing_keeps_everything_drawn…`, `pack_svg.rs:752`).

## Desktop image zoom (added 2026-12-18)

**Not yet seen running in the app.** Only node tests and `tsc` have run; no Tauri build, no click-through, no check against a real science or maths diagram.

What was added (all under `desktop/`):

- `src/imageZoom.ts`: pure logic. Zoom clamp (1x to 8x), step, wheel zoom, double-click toggle, pan bounds, zoom-at-pointer, fit size, key mapping (`+ - 0`, arrows, Escape), and validation of the clicked-image message. Only pack (`packimage:`) and Wikimedia image URLs are accepted.
- `src/ImageViewer.tsx`: the modal viewer. It has `role="dialog"`, `aria-modal`, an `aria-label` from the caption or alt text, and named buttons (Zoom out, Zoom in, Reset zoom to fit, Close image viewer). Focus moves into the dialog, Tab is trapped, and focus returns to the article frame on close. It supports wheel zoom, drag to pan, and double-click. Zoom resizes the `<img>`, not a bitmap, so SVG stays sharp. It shows the figure caption and alt text only when the article has them; it adds no credit text of its own.
- `src/readerLayout.ts`: the article frame script (`LINK_SCRIPT`) now reports an image click (src, alt, figcaption text, natural size) and calls `preventDefault()`, so a wrapping `<a>` (for example a Commons file page) is not followed. The frame is sandboxed, so the viewer lives in the parent window. The script hash changed, so `LINK_SCRIPT_HASH` and the matching hash in `src-tauri/tauri.conf.json` CSP were updated together (`readerLayout.test.mjs` keeps them in sync). Images also get `cursor: zoom-in`.
- `src/OnlineReader.tsx`, `src/styles.css`: wiring and styling.
- The viewer reuses the image's own `src` and calls no `invoke`, so no network command and no change to Work offline.

Tests: `desktop/scripts/imageZoom.test.mjs`, in the `npm test` script (15 tests): zoom clamp; zoom steps; wheel zoom; double-click toggle; pan bounds; anchored zoom; fit size; key mapping; allowed image URLs; clicked-image message parsing; dialog label; frame script sends the image click and never follows the link; OnlineReader wiring; dialog accessibility and wiring; no network path.

Not covered: Android is unchanged. Keyboard-only access to an image that is not inside a link is not provided, because images in the frame are not focusable. Touch pinch is not implemented.

## Gap tests added (2026-12-18)

All four pass on the current code; none found a defect.
1. **Save** — `saved_offline::tests::a_saved_article_keeps_its_formulas_captions_references_and_image_credits` (`crates/wiki-ffi/src/saved_offline.rs`). Uses the real *Hypotenuse* save. Every `<math>` and `<figcaption>` of the recorded rendering is in the saved reader page, the set of footnote targets is identical, the reference list is kept, and every image has a creator, licence and `https` source, with its licence shown in the credits.
2. **Migration** — `saved_offline::tests::migrating_an_old_save_keeps_the_article_and_its_credits_identical`. After an old-layout save moves into the library, the article is identical (media credits, references, rendered HTML), and so are the reader page's HTML, its credits and the image bytes.
3. **Export and conversion** — the export step was already covered: `export_sample` asserts that the stored article equals the built one. New: `public_dump_pack::tests::converting_the_exported_sample_keeps_every_credit_and_visual`. The exported sample (3 diagrams and 2 drawn maps, as SVG and as WebP) is converted to pack format v2 and installed. The article is identical, and every image, maps included, resolves to the builder's bytes.
4. **GIF still** — `public_dump_pack::tests::a_large_animation_is_packed_as_a_credited_still_through_export`. A 24-frame animated GIF original (more than 2 MiB, with a matching SHA-1) replaces one diagram in a build. It is packed as a 480×270 WebP first frame with `FirstFrameStill`, and keeps its creator, licence and attribution. The article audit is clean, the credits carry the "animation is online only" note, and the export stores it unchanged.

5. **Diagram labels** (added 2026-12-20): `pack_svg::tests::real_diagrams_keep_every_label_its_place_and_its_style` (`crates/wiki-store/src/pack_svg.rs`). The three real Commons diagrams (`Hypotenuse.svg`, `Pythagorean.svg`, `Trigono_sine_en2.svg`) keep every text label's wording and every standard SVG attribute that places or styles it (`x`, `y`, `transform`, `style` with font size) on it and its enclosing text elements. Only Inkscape and Sodipodi editor attributes, which are never drawn, are dropped.

**Correction to the survey:** Android zoom *is* tested. `PackImagesUiTest.aTappedFigureOpensFullScreenSurvivesRotationAndCloses` (`android/app/src/androidTest/.../PackImagesUiTest.kt:176`) taps an article figure, checks the full-screen viewer (`IMAGE_VIEWER_TAG`) opens, survives rotation and closes. No new Android test was needed.

Desktop zoom (below) has not been seen running in the app.
