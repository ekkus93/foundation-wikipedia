# REM-014.2 — Accepted image-omission categories: proposal for the owner (2026-12-18)

Status: **proposal, nothing implemented.** It answers REM-014.2 ("record accepted image-omission categories/reasons and reconcile literal PACK-003/spec wording without silently broadening exceptions to any missing asset") and R-014 ([spec](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-014)). Owner decision 2 ([decisions](OWNER_DECISIONS_2026-12-18.md)) reserved `Omitted` with no categories until this item names them. Every claim cites `file:line` in the working tree on 2026-12-18; items I could not confirm are marked **unverified**.

## 1. What the pipeline leaves out today

Four image cases are deliberately left out of an article, each by an owner decision. All use one mechanism. The builder removes the image from the article's media list (`crates/wiki-source/src/rendered_article.rs:100-125`, `leave_out_image`). It strips the `<img>` source in the stored HTML and puts a note `<span class="foundation-image-note">` after it (`crates/wiki-source/src/reader_document.rs:262-299`, called from `crates/wiki-pack-builder/src/public_dump_pack.rs:946-977`). It also appends a free-text line to `BuildReport.notices` (`crates/wiki-pack-builder/src/pack_build.rs:1078-1100`).

| # | Trigger in code | Reader's note (const) | Builder bookkeeping | Owner decision (doc) |
|---|---|---|---|---|
| A | The Action API file metadata has no `LicenseShortName`: `MediaMetadataError::MissingLicense` (`crates/wiki-source/src/rendered_media.rs:203-204`), caught at `public_dump_pack.rs:848-852`. The file is never downloaded. | "Image not included: no licence stated." (`reader_document.rs:250`) | `DumpMediaStore.left_out` (`public_dump_pack.rs:336`) | 2026-12-05, `PACK_005_REDUCED_IMAGES_2026-12-05.md:179` |
| B | The downloaded original does not match the SHA-1 or size the wiki states: `DigestMismatch` (`public_dump_pack.rs:896-909`, `hash_mismatched` at `:340`). An SVG with a mismatched original but a usable rendering is packed as its rendering instead (`:630-640`). | "Image not included: its file could not be verified." (`reader_document.rs:253`) | `unverified` (`:339`) | 2026-12-06, `PACK_005_REDUCED_IMAGES_2026-12-05.md:388` |
| C | Too large to pack even as a rendering. Caught at metadata time (`ImageDownloadError::TooLarge`, `public_dump_pack.rs:860-885`) or at download time (`oversized`, `:536-538`, `:612-616`, left out at `:912-918`). The caps are `MAX_IMAGE_BYTES` 8 MiB (`crates/wiki-source/src/media_download.rs:34`), `MAX_GIF_SOURCE_BYTES` 32 MiB (`:39`), `MAX_GIF_RENDERING_BYTES` 128 MiB (`:45`) and `MAX_SVG_SOURCE_BYTES` 4 MiB (`:47`). The pack's own limit is `MAX_PACK_IMAGE_BYTES` 8 MiB (`crates/wiki-store/src/pack_media.rs:43`). A packed result above that fails the build instead (`public_dump_pack.rs:584-589`). | "Image not included: its file is too large." (`reader_document.rs:256`) | `too_large` (`:344`) | 2026-12-08, `PACK_005_PHYSICS_SELECTION_2026-12-08.md:89` |
| D | Wikimedia cannot render the file and no original can be packed. `T::is_refused` (a 4xx other than 408/429, or a failing image: `crates/wiki-source/src/online_curl.rs:141-145`) sets `unpackable` (`public_dump_pack.rs:560-568`). An SVG whose sanitised form and rendering both fail does the same (`:660-680`). Left out at `:921-927`. | "Image not included: it could not be converted for offline reading." (`reader_document.rs:260-261`) | `unrendered` (`:350`) | 2026-12-12, cited in code comment `public_dump_pack.rs:563` (owner-decision doc not located; **unverified**) |

**Not omissions: a local stand-in is kept and recorded per image today.**

| Case | Where | What stays offline |
|---|---|---|
| Animated GIF over `ANIMATION_STILL_BYTES` packed as its first frame | `crates/wiki-pack-builder/src/image_reencode.rs:309-317`; `MediaDerivation::FirstFrameStill` (`crates/wiki-model`, enum at the `MediaDerivation` definition, `FirstFrameStill` arm); label `STILL_IMAGE_NOTE` (`reader_document.rs:110`); `ArticlePage.still_images` (`crates/wiki-ffi/src/android.rs:~640`) | A still image. Recorded per image in `Article.media`. |
| Video and audio | The video's still is packed with `av_preview` (`crates/wiki-source/src/rendered_article.rs:80-82`, `:409-427`, `:848-850`). The note is "Video/Audio · length · online only" or "Play online" (`crates/wiki-source/src/av_preview.rs:95-121`). The owner chose online-only playback on 2026-11-26 (`WIKIPEDIA_AI_READER_TODO.md:879`). | The preview still, or just the note for audio. |
| SVG replaced by Wikimedia's rendering, or an embedded PNG | `svg_fallbacks` (`public_dump_pack.rs:333`, `:633`, `:669`); build notice `pack_build.rs:1106-1108` | A raster of the same figure. |
| Interactive (Kartographer) map not drawn | `MAP_NOTE` "Map (online only)" (`reader_document.rs:489`); `map_notices` (`public_dump_pack.rs:1094`; see also `:1050`) | A note with centre and link. This is the one genuine visual gap, see category O5 below. |
| Image type the pack cannot store | `pack_mime` allows only SVG, PNG, JPEG, GIF and WebP (`public_dump_pack.rs:373-385`). In the download cache an unknown mime is skipped and re-fetched (`:466-468`). Metadata with an unlisted mime is rejected as `InvalidResponse` (`rendered_media.rs:196-200`), which **fails the build** (`:855`, `return Err`). I did not read the `mime()` predicate, so which types it rejects is **unverified**. | Nothing: an unsupported format is not currently an omission, it is a build failure. |

**Where an omission is recorded today.** It is recorded in two places only, and neither is structured per image.
1. The note text inside the stored article HTML (class `foundation-image-note`, no category attribute). The note survives conversion and save only because it is part of the HTML.
2. A free-text line in `BuildReport.notices` (`pack_build.rs:1078-1100`, printed by `tools/wiki-pack/src/build_dump_pack.rs:163,514`). Whether the report is written into the pack or beside it is **unverified**.

Nothing is recorded in `Article`, the media index or the manifest, and the image's `Article.media` entry is removed. The REM-014.1 survey said the same: "No model, store or build record for omitted images" (`REM_014_1_AVAILABILITY_STATES_SURVEY_2026-12-18.md:17`). `ArticlePage.omitted_images: Vec<String>` is always empty (`crates/wiki-ffi/src/android.rs:651`, `:1063`; asserted at `crates/wiki-ffi/tests/pack_images.rs:481`).

**Rendering is already distinct from a missing volume.** An unavailable (volume) image gets `foundation-image-note foundation-image-unavailable` from `mark_unavailable_images` (`reader_document.rs:309-349`, notes built at `android.rs:366-381`). A left-out image has no `src`, no digest and no volume, so `mark_unavailable_images` cannot match it. The two cannot be confused today. Both use the base class `foundation-image-note`, so a reader (or a test) cannot tell them apart without the `-unavailable` class. The apps' reader CSS for the two classes was not inspected (**unverified**).

## 2. The literal wording to reconcile

- Spec, `WIKIPEDIA_AI_READER_SPEC.md:183`: "**Offline-ready means article text + every essential visual reference is local** … All required HTML/CSS/font/math resources must also resolve without an Internet connection. … Missing required visual objects fail the pack's offline completeness test."
- TODO, `WIKIPEDIA_AI_READER_TODO.md:338-343`, PACK-003 (ticked `[x]`):
  - "Discover every article-rendered image, map, diagram, plot, caption, equation/MathML/SVG, required CSS/font."
  - "Reject incomplete mandatory media rather than labeling the pack offline-ready."
  - "**Accept:** representative mathematics/physics articles render *every required visual* in airplane mode."
- TODO `WIKIPEDIA_AI_READER_TODO.md:881` (MOBPACK-003 ticked): "No missing images, diagrams, math, tables or reference data and no hidden network requests."
- R-014: "Preserve accepted omission categories with per-article/file reason and build/install/read notices. Reconcile those exceptions explicitly with PACK-003 … do not silently redefine every missing asset as optional. Unexpected mandatory-media failure remains an error."
- **No literal "visual exception" wording exists in the spec or TODO.** `grep -n "visual exception"` finds none. The exceptions exist only as owner decisions in `PACK_005_*` evidence docs (table above) and in code comments. The PACK-003 and MOBPACK-003 ticks (`:338`, `:881`) were made with those exceptions in force and never mention them. That is the gap to reconcile.
- Missing licence also bears on SEC-002 ("Attribution and license correctness", `WIKIPEDIA_AI_READER_TODO.md:952`): an image with no stated licence cannot be credited.

## 3. Proposed closed list of accepted omission categories

An omission is **accepted** only if all hold: (1) a build decision, not a runtime state; (2) one of the codes below; (3) recorded per image at build time with the category and the reader text; (4) the image is absent from `Article.media`, the media index and attribution; (5) the pack is never described as "all images offline" without naming the count and categories.

| Code | Category | Trigger (code) | Reader sees (existing const) | Recorded per image today? | Why it is not a missing volume |
|---|---|---|---|---|---|
| `no-licence` | The file states no licence, so it cannot be redistributed or credited | `public_dump_pack.rs:848-852` | `IMAGE_LEFT_OUT_NOTE` | HTML note and report line only; needs a record | Never downloaded, has no digest, belongs to no volume. |
| `unverifiable` | The file does not match the wiki's stated size and SHA-1, so it is not packed | `public_dump_pack.rs:896-909` | `IMAGE_UNVERIFIED_NOTE` | Same | Bytes were refused for integrity. The pack never holds them, in any volume. |
| `too-large` | Too large to pack even as Wikimedia's largest standard rendering | `public_dump_pack.rs:860-885`, `:912-918` | `IMAGE_TOO_LARGE_NOTE` | Same | A pack-time size limit, so no volume can hold it. |
| `not-convertible` | Wikimedia cannot render it and no original can be packed | `public_dump_pack.rs:560-568`, `:921-927` | `IMAGE_UNRENDERED_NOTE` | Same | Not packable in any format, so no volume holds it. |
| `map-not-drawn` (**decision needed**) | An interactive map the builder could not draw | `reader_document.rs:489` (`MAP_NOTE`), `public_dump_pack.rs:1050`, `:1094` | "Map (online only)" | Report line only | It is a visual replaced by a note, so it is arguably an omission. See decision D3. |

**Not accepted omissions (explicit):**
- Any image an article references that the pack's media index names but whose bytes are absent is **missing/unavailable, never "omitted"**. That includes an absent volume, a volume present but from another source, a damaged or failed-verification volume, a pack file missing from storage, or a tampered object. These keep the REM-014.1 states (`android.rs:366-381`) and an install or repair action.
- An image removed at install by `PackMediaError::MissingImage` / `IncompleteArticle` (`crates/wiki-store/src/pack_media.rs:59-65`) is an install failure, not an omission.
- Any failure outside categories A to D is a build failure, as today: `Err(why) => return Err(fail(why))` (`public_dump_pack.rs:929`), and the metadata and download rejections at `:855` and `:887`. In particular HTTP 5xx or timeouts (`is_refused` returns false for them, `media_download.rs:81`), an unsupported mime, and a sanitiser or decode failure with no usable fallback. Adding a category requires an owner decision and a code constant.
- Policy substitutes (still frame, SVG rendering, A/V preview with online-only playback) are **not omissions**. The visual is represented locally and the substitution is recorded as a derivation or `av_preview`. They need disclosure in credits and notes, not an `Omitted` state.
- A reader-side hide, a user setting such as reduced images (`image_width`, `public_dump_pack.rs:~419`; this lowers resolution and drops nothing), and image-volume deselection are not omissions.
- Raster images are never omitted for being "optional". There is no category such as "decorative" or "icon" and none is proposed. The 2026-12-05 attempt to note every pack image with no source was dropped (`PACK_005_REDUCED_IMAGES_2026-12-05.md:189`).

**Reconciling the wording (proposed text, not applied).** Add to spec `:183`, and to PACK-003's accept line as a qualifier note instead of changing the checked box: "A visual is *required* unless the pack records it as omitted under one of the closed categories (no stated licence, unverifiable file, too large to pack, not convertible, [undrawn map]). An omitted visual is named per article with its reason on build, install and read, is excluded from credits and the media index, and does not fail offline completeness. Any other missing visual fails." I have not edited the spec or TODO. They are the owner's canonical documents, and PACK-003 and MOBPACK-003 are already ticked.

## 4. What recording per image would need (file level, not implemented)

Data to record per omitted image: `file_title` (the only stable key, since there is no digest), `category` (closed enum), and optionally a detail string (for example the cap).

| Layer | Files | Change |
|---|---|---|
| Model | `crates/wiki-model` (where `Article` and `MediaDerivation` are defined; exact file **unverified**) | Add `Article.omitted_media: Vec<MediaOmission { file_title, category }>` with `#[serde(default, skip_serializing_if = "Vec::is_empty")]` (the survey proposed the same, `REM_014_1_AVAILABILITY_STATES_SURVEY_2026-12-18.md:128`). With the field skipped when empty, old articles hash as before. The content digest is recomputed at `public_dump_pack.rs:988` via `digest_article`, so a non-empty list changes the digest. That is a format bump only for articles that have omissions. |
| Builder | `crates/wiki-source/src/rendered_article.rs:100` (`leave_out_image` takes a category and records it); the five call sites `public_dump_pack.rs:850`, `:881`, `:904`, `:913`, `:922`; the note constants, folded into a category to text table in `reader_document.rs:250-261`; `leave_out_image_html_noting` gains a `data-omission="<code>"` attribute on the span | One source of truth for category, text and report line. `BuildReport` (`pack_build.rs:583`) gets structured counts per category beside the free-text `notices`. |
| Pack format | The article record codec (v1 and v2) and the v2 conversion (`crates/wiki-pack-builder/src/convert_v2.rs`) | A new optional field must round-trip through conversion. Codec files are **unverified**. Decision 3 (volume lineage per image) is separate, and omitted images have no volume. |
| Store and install | `crates/wiki-store/src/library.rs` (article read and install validation around `:1643`), `saved_articles.rs`, `pack_media.rs` | Install should accept an omission only with a known category, and reject an unknown one (survey `:191`). It should reject an article whose HTML still points at an omitted image. Saved-article save and migration must carry the field, so a saved copy keeps its omissions. Credits and `required_images` must skip omitted files. |
| Reader | `crates/wiki-source/src/reader_document.rs` | Keep the `foundation-image-note` span. Add `foundation-image-omitted` (distinct from `-unavailable`) and the category as `data-` attributes. Text is derived from the category, not stored free-form. |
| FFI | `crates/wiki-ffi/src/android.rs:651`, `:1063` | Change `omitted_images: Vec<String>` to a record `OmittedImage { file, category, reason }` (or keep strings). Regenerate the Kotlin bindings, since any export change needs it. Update the assertion at `crates/wiki-ffi/tests/pack_images.rs:481`. |
| Apps | `android/app/src/main/java/org/foundationlibrary/reader/ImageAvailabilityText.kt` and `OfficialPacksSection.kt` (the REM-014 availability text and official-volume download, committed in `e8d63365`), and the desktop pack details and article view (files **unverified**) | Show an "omitted" count with the reason on the pack and article details, with no install or repair action. |
| Tests | Survey names `an_accepted_omission_is_listed_and_an_unknown_category_fails_install` and `an_omitted_image_is_never_reported_as_a_missing_volume` (`:191`). | Plus a builder regression for each of A to D that asserts the recorded category. A conversion and save round-trip test is also needed. |

## 5. Decisions needed

| # | Question | Recommendation |
|---|---|---|
| D1 | Accept A to D (`no-licence`, `unverifiable`, `too-large`, `not-convertible`) as the closed list? | **Yes.** Each is an existing owner decision, and each makes bytes that cannot be packed or credited. Anything else stays a build failure or a missing and unavailable state. |
| D2 | Record per image in the article model (new optional `Article.omitted_media`), not only in HTML and the build report? | **Yes.** It is the only way `omitted_images` can be filled truthfully after conversion and save. It is backward compatible with `skip_serializing_if`. The "correct fix over hack" preference applies, and a rebuild is acceptable. |
| D3 | Is an undrawn interactive map (`MAP_NOTE`) an accepted omission (`map-not-drawn`)? | **Yes, as a fifth category.** It is a visual replaced by a note, and PACK-003 lists maps as required. Leaving it unnamed would silently broaden "online only". Alternative: treat it as an exception to PACK-003 only. |
| D4 | Do animated-GIF stills, SVG-to-raster fallbacks and A/V previews count as omissions? | **No.** They keep a local representation and are already recorded (`MediaDerivation`, `av_preview`). Disclose them in credits and notes only. |
| D5 | Should an unsupported image format (mime not in `pack_mime`) become a category or stay a build failure? | **Stay a failure** until a real case appears. No evidence of one was found, and the predicate is **unverified**. Add a category only when an owner decision names it. |
| D6 | How to word the reconciliation? | Add the "required unless recorded as omitted" sentence to spec `:183` and a dated note under PACK-003, **without unticking** it. Per CLAUDE.md, the TODO is edited only deliberately, so this is the owner's call. |
| D7 | Reader text: keep the four existing strings, or derive from the category with one table? | **One table** keyed by category, keeping today's wording so existing packs (HTML notes without a `data-omission` attribute) and the new record agree. |
| D8 | Existing packs built before the record: leave as they are, or rebuild? | **Leave the HTML notes working and show omissions only for rebuilt packs.** A rebuild is acceptable but not required, and the series is still being built. `omitted_images` stays empty for old packs, which is the same state as today. |
