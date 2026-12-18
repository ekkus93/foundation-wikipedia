# REM-014.2 — Accepted image omissions, recorded per image (2026-12-18)

**Requirement:** [R-014](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-014). REM-014.2 asks to record accepted image-omission categories and reasons, and to reconcile the literal PACK-003 and spec wording without silently treating any missing asset as optional.

**Decisions:** the owner accepted all eight recommendations of the [proposal](REM_014_2_OMISSION_CATEGORIES_PROPOSAL_2026-12-18.md) on 2026-12-18 ([decisions D1–D8](OWNER_DECISIONS_2026-12-18.md#image-omissions-rem-0142-2026-12-18)).

## Commits

| Commit | What |
| --- | --- |
| `d542b2c9` | The proposal |
| `d3736042` | Implementation: model, builder, FFI, both apps, tests |
| `c25fe03f`, `385a0738` | Decisions recorded; spec and PACK-003 wording reconciled |
| `d0327dba` | A missing figure shows its note alone (no empty frame, no dead link); found while checking the desktop screens |

## The closed list (D1, D3)

`wiki_model::OmissionCategory`:

| Code | Meaning | Reader's note |
| --- | --- | --- |
| `no-licence` | The file states no licence | "Image not included: no licence stated." |
| `unverifiable` | The file did not match the wiki's size and SHA-1 | "Image not included: its file could not be verified." |
| `too-large` | Too large to pack, even as a rendering | "Image not included: its file is too large." |
| `not-convertible` | Wikimedia cannot render it and no original can be packed | "Image not included: it could not be converted for offline reading." |
| `map-not-drawn` | An interactive map the builder did not draw | "Map (online only)" |

- **Closed list:** a record naming any other category fails to decode, and so fails install. Nothing else can be presented as an omission.
- **Not omissions (D4, D5):** GIF stills, SVG-to-raster fallbacks and audio/video previews keep a local stand-in, so they are not omissions. An unsupported format is still a build failure.

## Recording (D2, D7, D8)

- **Model:** `Article.omitted_media: Vec<MediaOmission { file, category }>`, written only when non-empty (`serde(default, skip_serializing_if)`).
  - A record with no omissions is the same bytes as before.
  - Older apps ignore the field, since MessagePack named fields are read by name.
  - Validation: `file` is a `File:` title for an image category, or `map:<n>` for `map-not-drawn` only. There are no duplicates, and at most 10,000 per article (`ModelError::InvalidOmission`).
  - The article's content digest covers the list.
- **Builder:**
  - `ExtractedArticle::leave_out_image(file, category)` records each image omission at the five places the builder leaves an image out, and `assemble_article` carries the list into the article.
  - `record_undrawn_maps` runs after map drawing for every article, whether or not maps were drawn. It records `map:<n>` for each stored map note without a drawn map, and recomputes the digest.
- **One table:** the builder's notes come from `reader_document::omission_note(category)`, with the wording unchanged. Each category's short summary label comes from `OmissionCategory::label()`.
- **Install, save, conversion:** the list travels inside the article record, so it survives install, a saved copy and v2 conversion with no further code.
- **Old packs (D8):** packs built before this keep their HTML notes, and their omission list is empty.

## Shown to the reader

- **FFI:** `ArticlePage.omitted_images` and `ReaderPage.omitted_images` are `Vec<OmittedImage { file, category, reason, label }>`. They are kept apart from `unavailable_images`, and offer no repair action.
- **Desktop:** the article shows "Left out of this pack: too large to pack (1), map not drawn (1)." under its title. The left-out notes keep their grey style, while missing images get the dashed "unavailable" style.
- **Android:** the reader shows the same line at the bottom. It is folded into the missing-images banner when there is one.

## Spec and PACK-003 (D6)

- **Spec:** the offline-ready paragraph of `WIKIPEDIA_AI_READER_SPEC.md` now reads "A visual is required unless the pack records it as omitted under one of the closed categories … Any other missing visual fails."
- **PACK-003:** has a dated note saying the same, and stays ticked.

## Tests

The new tests could not fail first: they use types this change introduces. Each test below checks the recorded category, not just the note text.

| Test | Proves |
| --- | --- |
| `wiki-model`: `omissions_take_only_accepted_categories_files_and_maps` | Valid files and maps; a map under an image category, a bare name, a bad map number and a duplicate are refused; codes are stable |
| `wiki-store`: `omissions_roundtrip_are_not_written_when_empty_and_an_unknown_category_fails` | No field written when empty; round trip; a `decorative` category and a mismatched map are refused at decode |
| `wiki-source`: `rendered_article` leave-out test | The category is recorded once |
| `wiki-pack-builder`: the four existing left-out tests | `unverifiable`, `too-large` (download and metadata), `no-licence` |
| `wiki-pack-builder`: `an_image_wikimedia_cannot_render_is_recorded_as_not_convertible` (new) | `not-convertible` end to end; there was no render-level test for it before |
| `wiki-pack-builder`: `undrawn_maps_are_recorded_as_omitted_once` | `map:0`, `map:1`; digest changes; idempotent; no maps leaves the article unchanged |
| `wiki-store`: `a_saved_article_keeps_its_recorded_omissions` | A saved copy keeps them |
| `wiki-ffi`: `an_accepted_omission_is_listed_with_its_reason_and_never_as_missing` | Exported API: both reading paths list category, reason and label; nothing is reported unavailable; no repair action |
| Android `ImageAvailabilityTextTest.omissionsAreSummarisedByCategoryLabelAndNothingIsNull` | The summary line |
| Desktop `packAvailability.test.mjs` (two cases) | Parsing, an unknown category refused, the summary line |

**Local checks** before `d3736042`:
- `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` pass (116 test binaries).
- Python is at the usual 3 failures and 26 errors from the missing `jsonschema`. Fixture provenance passes.
- Desktop: lint passes, 176 node tests and 68 Rust tests.
- Android: unit tests pass and the device tests compile.

## Desktop screens, seen running

- **Setup:** the debug desktop app ran on a hidden X display (Xvfb), in offline mode. All its folders (data, config, cache, home) pointed at a scratch directory; the real app folder does not exist and was not created. The scratch library held two packs: one installed without its image volume, and one whose article recorded a `too-large` image and an undrawn map.
- **Missing-volume article:** the banner reads "2 images in this article cannot be shown", names the volume, and offers Import. Each figure shows "Image not installed: it is in image volume …". This run found the empty-frame and dead-link look, fixed in `d0327dba`.
- **Omissions article:** shows "Left out of this pack: too large to pack (1), map not drawn (1).", with grey notes and no repair button.
- **Settings › Wikipedia & Offline Data:** the missing-volume pack reads "Text installed. Images incomplete: …", with the volume line and Import. The omissions pack reads "Text installed."

## Not covered

- Packs already built list no omissions until rebuilt (D8).
- A build resumed from article files saved before `d3736042` does not record those articles' image omissions: the resume files predate the field, and the note text does not name the file. Rebuild those jobs from scratch to record them.
- The Android screen has not been seen running.

## CI

`d3736042` (the implementation) was pushed together with `c25fe03f` (docs only), so its exact-head CI ran on `c25fe03f`, whose tree contains it.

| Head | Workflows |
| --- | --- |
| `c25fe03f` | 9 of 9 passed: Rust workspace `50383610896`, Pack inputs on Windows and macOS `50383610902`, Platform shells `50383611035`, Desktop Windows and macOS `50383610995`, Desktop launch smoke `50383611294`, Android install smoke `50383610935`, Android record codec probe `50383610964`, Android Rust ABI `50383610955`, Android FFI bridge `50383610913` |
| `d0327dba` (missing-figure fix) | 5 of 5 passed: Rust workspace `50385372065`, Pack inputs `50385372009`, Platform shells `50385372046`, Android Rust ABI `50385372212`, Android FFI bridge `50385372254` |
