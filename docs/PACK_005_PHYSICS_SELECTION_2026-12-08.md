# PACK-005: the physics selection and series (2026-12-08)

Physics is the second subject of the owner's complete maths and science series, after maths (`PACK_005_MATHS_SELECTION_2026-12-05.md`). It uses the same method and tools, on the same enwiki 20261101 tables. The owner started it on 2026-12-08.

## The steps

1. **Tags:** `wiki-pack resolve-project-tags … physics` gives 24,517 articles, of these classes:

   | Class | Articles |
   |---|---|
   | FA | 62 |
   | FL | 10 |
   | A | 8 |
   | GA | 208 |
   | B | 1,404 |
   | C | 4,927 |
   | Start | 11,539 |
   | Stub | 6,063 |
   | List | 333 |

   This took 13 min on the microSD card.
2. **Tree:** `resolve-dump-topic --depth 5 --limit 200000 … Category:Physics` reached 8,641 categories and 166,757 articles in 31 min. Its 8,625 non-hidden categories, chosen the same way as for maths, went to the next step.
3. **Mostly-tagged rule:** `add-mostly-tagged` uses the defaults: at least 50% of a category's articles tagged, and at least 3 tagged.
   - 1,244 categories qualify. They add 10,470 untagged articles, for 34,987 in all.
   - 131,314 untagged articles are left out.
   - This took 8 min.
4. **No biographies:** articles tagged by WikiProject Biography are removed, as for maths (owner, 2026-12-05). That leaves 20,702.
5. **No maths overlap:** articles already in the maths selection (`maths-d5-no-bio.pages.tsv`) are removed. The owner decided this on 2026-12-08, since search covers every installed pack. That leaves **18,351 articles**:
   - 13,852 tagged;
   - 4,499 added by the rule.

The manifest `measure/physics/physics-d5-no-bio-no-maths.pages.tsv` has SHA-256 `c5556b89953d38f605a774f7c5a4c1333ec5a27af53e167da4b72e492865b6b2`. It is on the build card, not in git, together with every step's output and `measure.sh`, which ran steps 1–3.

## Review

**Added by the rule:** the largest groups (after steps 4–5) are:

| Category | Articles |
|---|---|
| Acoustics | 100 |
| Spectroscopy | 94 |
| Fluid dynamics | 92 |
| Optics stubs | 64 |
| Physics journals | 59 |
| Crystallography | 59 |
| Astrophysics | 56 |
| Thermodynamics | 53 |

- **On-topic samples:** *Van der Waals force*, *Porosity*, *Standing wave ratio*, *Outgassing*, *Mass photometry*, *X-ray fluorescence holography*.
- **Oddities seen:** *Radial tire* (Friction), *Spray foam* (Heat transfer), *LIGO (film)* and *Orbison illusion*.
- **Astronomy:** some astronomy comes in too, such as *Galaxy* and *Variable star*. By the overlap rule it stays in physics and is not repeated in earth and space.

**Left out:** 118,672 non-biography articles.
- 38,589 of them are tagged by another core project (for example *Butanol*, *Slab pull* and *160 Una*), so later subjects take them.
- Almost all of the other 80,083 are off topic: missiles, satellites, places, medicine, Atomic Energy Acts.
- A few physics-related articles are among them, such as *International Atomic Time*, *Time smearing*, spectrometer articles and *Atomic layer etching*. The plan's third signal (articles linked by many in-scope articles, listed for review) is meant to find these. It has not been run for maths either, and is left for later, across all subjects.

The review lists are in the git-ignored `tmp/physics-review/`:
- `added-by-category.md`;
- `left-out-untagged-by-any-core-project.txt`.

The owner approved the selection and the build on 2026-12-08.

## The series

`wiki-pack split-series --image-width 500 … enwiki en 2026-11-01 enwiki-physics Physics` wrote `series-physics-500/` on the card:
- **46 packs** of at most 500 articles, from all 19 dump members;
- no article is outside every member.

The detached driver `enwiki-20261101/build-physics.sh` is the maths driver with its series, log (`build-physics.log`), stop file (`build-physics.stop`) and prepare-output names changed. It started at 2026-12-08 08:35. As with maths, it:
- downloads and verifies one member at a time;
- builds its packs as resumable `wiki-pack job` runs;
- deletes the member once all of that member's packs are built and verified.

## A gap found in the build: an image too large to download

**What happened:**
- `enwiki-physics-01` and `-02` were built: 494 articles each, about 195 MB.
- `enwiki-physics-03` failed twice, and the driver stopped at 09:47:
  > could not build "Fluorescence": File:Fluorescent Coral Movie.gif: download failed: ResponseTooLarge
- The file is a 600 px, 65,204,502-byte animated GIF.
- Wikimedia's 500 px rendering of it is itself an animation of 44,636,174 bytes (`Content-Length` of a single HEAD request). That is above the 32 MiB cap GIFs were downloaded with.
- A failed download of any image stopped its article, and so the pack.

**The owner's choice (2026-12-08): a still frame, or else leave it out.**
- **GIF renderings get a cap of their own:** `MAX_GIF_RENDERING_BYTES`, 128 MiB. A large GIF rendering is packed as its first frame, like a large GIF original.
  - GIF originals keep the 32 MiB cap (`MAX_GIF_SOURCE_BYTES`).
  - An original above that still prefers a narrower rendering. The test `an_original_too_large_to_pack_uses_a_narrower_standard_rendering` caught a first version that raised the single cap: *Mandelbrot set*'s 80.7 MB original would have been downloaded instead of its 33 KB rendering.
- **An image still too large is left out of its article with a note**, as images without a stated licence are. The note reads: "Image not included: its file is too large." The pack report lists it as `<article>: <file> left out: too large to download`. This covers two cases:
  - **A download larger than its cap.** `MediaFileTransport` has a new `is_too_large(error)`, which is true for the curl transport's `ResponseTooLarge` and false by default. A rendering that has a small original to fall back on still tries that original first.
  - **An image the metadata already shows is too large to pack, with no narrower standard rendering.** It is not downloaded at all. The rest of the article's images are asked for again without it.
- **Any other download failure still stops the article.**

**Tests:**
- `a_gif_rendering_may_be_larger_than_a_gif_original` (`wiki-source`): the *Fluorescence* file's metadata gives a rendering whose cap is above 44.6 MB, while a PNG rendering keeps 8 MiB.
- `a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not`: updated for the rendering cap.
- `an_image_too_large_to_download_is_left_out_with_a_note` (`wiki-pack-builder`): one rendering of *Hypotenuse* over its cap is left out:
  - the other two images are packed;
  - the page shows the note once and loads no image for it;
  - a 404 still stops the article.
- `an_image_too_large_to_pack_with_no_smaller_rendering_is_left_out_with_a_note`: a 200 MB, 200 px GIF is never downloaded; the other images are asked for again and packed; the page shows the note.

**Local checks:**
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `python3 scripts/verify_fixture_provenance.py`: pass.
- `cargo test --workspace --locked`: 1,656 passed.
- `python3 -m unittest discover -s scripts`: only the known 3 failures and 26 errors from the missing `jsonschema`.
- The Kotlin bindings are unchanged.

**A second gap, found at the restart.** The first restart (12:17, with `9943c936`) failed on the same file with `InvalidLimit`:
- The curl transport refuses any limit above its own media maximum, which was tied to `MAX_GIF_SOURCE_BYTES` (32 MiB).
- The unit tests' replay transport ignores the limit, so they did not catch this.
- The maximum now follows `MAX_GIF_RENDERING_BYTES`, the largest image cap. The curl test (now `an_image_may_be_as_large_as_a_gif_rendering_but_an_api_reply_may_not`) checks that this limit is accepted and one byte more is refused.
- The driver was stopped by its PIDs before its second try, which would have run the old binary. It was restarted with the fixed build.
- The Android app's media transport (UX-004 saves) has no limit of its own and takes the caller's, so it already allowed the new cap.
- Local checks after the fix: `cargo fmt --check`, `cargo clippy -D warnings` and fixture provenance pass, `cargo test --workspace` has 1,656 passed, and Python is the known `jsonschema` baseline.

## A third gap: a rendering Wikimedia could not make, with a 2.6 MB GIF original

**What happened:**
- `enwiki-physics-36` stopped on 2026-12-08 at 23:22 after two tries:
  > could not build "Mechanical–electrical analogies": File:Spintronics oscillator.gif: download failed: HttpStatus(500)
- The file is a 680 px, 35-frame animated GIF of 2,594,928 bytes. Wikimedia's thumbnailer failed to render it at 500 px.
- When a rendering fails, the builder already packs a small original instead. That was capped at 2 MiB (`MAX_ORIGINAL_FALLBACK_BYTES`) for every format, so this file had no fallback.

**The fix:** a GIF original may be the fallback up to the GIF original cap (`MAX_GIF_SOURCE_BYTES`, 32 MiB). An animation above 2 MiB is packed as a still of its first frame anyway (owner decision 2026-11-17), so a larger GIF original costs about as much as a small one. Here the still is a 73 KB lossless WebP at 680 px. Other formats keep the 2 MiB cap.

**Test:** `a_rendering_of_a_small_raster_keeps_its_original_to_fall_back_on` now includes this file's size (a fallback capped at 32 MiB) and a GIF one byte over the cap (no fallback).

**Lossy alternative, measured on this file's first frame (owner's question):**

| Encoding | Bytes |
|---|---|
| Lossless WebP, 680 px | 72,892 |
| JPEG, 680 px, ffmpeg `-q:v` 2 / 5 / 8 | 106,421 / 46,024 / 30,025 |
| JPEG, 500 px, ffmpeg `-q:v` 2 / 5 / 8 | 48,951 / 25,049 / 17,976 |

**Local checks:**
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`: pass.
- `cargo test` for `wiki-source`, `wiki-pack-builder` and `wiki-pack`: pass.
- The full workspace run is left to CI, to save local disk space.

## Photos as JPEG (owner decision 2026-12-09)

**The comparison:**
- The owner compared `enwiki-physics-01`'s images re-encoded with Pillow at JPEG quality 75, both ways, on side-by-side samples:
  - **everything as JPEG:** images 181.8 → 119.8 MB;
  - **photos only:** images 181.8 → 135.2 MB.
- The owner chose **photos only as JPEG**.

**The rule** (`image_reencode`, new derivation `MediaDerivation::LossyJpeg`):
- **PNG and WebP stills:** a photo-like one (fully opaque, more than 8,000 distinct colours) becomes JPEG at quality 75 when that is smaller.
  - A PNG's colour profile is carried into the JPEG.
  - Diagrams, images with transparency, and PNGs with a non-sRGB gamma and no profile stay as before.
- **Wikimedia JPEGs:** re-compressed at quality 75 when that saves at least a tenth, keeping their colour profile. Three kinds are kept as they are:
  - a JPEG whose orientation tag asks for a rotation;
  - one whose profile is for another colour model (CMYK);
  - one that does not end with the JPEG end marker (a cut-off file would decode with grey filled in).
- **GIFs, animations and SVGs:** unchanged.
- **Licence notes:** each such image says "Photo re-compressed as JPEG to save space; slightly lower quality than the original."

**Measured with the builder's own encoder on `enwiki-physics-01`'s 2,596 images:** 181,844,915 → 151,939,762 bytes (−16%), so the pack goes from 195 MB to about 165 MB.

| Images | Count | Before | After |
|---|---|---|---|
| Wikimedia JPEGs re-compressed | 960 | 60.5 MB | 48.8 MB |
| Wikimedia JPEGs kept (would save under a tenth) | 412 | 15.0 MB | 15.0 MB |
| Photo PNGs → JPEG | 39 | 10.5 MB | 1.5 MB |
| Photo WebPs → JPEG | 61 | 11.7 MB | 2.6 MB |

**Encoder:**
- The `image` crate's encoder has no optimised Huffman tables, so it saves less than Pillow did.
- The pure-Rust `jpeg-encoder` crate measured 75.5 → 58.7 MB on the same JPEGs, against 63.8 MB with the built-in encoder.
- `jpeg-encoder` was not used: its licence includes IJG, which is not on the approved list.
- The new JPEG decoder `zune-jpeg` ("MIT OR Apache-2.0 OR Zlib", a choice including MIT) is added to the licence allowlist.

**Compatibility:** apps built before this change do not know `lossy_jpeg` and would refuse a pack that uses it, so update the app before installing such packs.

**Tests:**
- `a_photo_png_becomes_jpeg_and_a_diagram_or_transparent_one_stays_lossless`
- `a_photo_png_with_a_colour_profile_becomes_jpeg_with_that_profile`
- `a_photo_webp_becomes_jpeg_and_a_diagram_webp_is_kept`
- `a_jpeg_is_recompressed_with_its_colour_profile_when_that_saves_a_tenth`
- `a_jpeg_tagged_to_be_rotated_is_kept`

**Local checks:**
- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, fixture provenance and the licence check: pass.
- `cargo test` for `wiki-model`, `wiki-source`, `wiki-store`, `wiki-pack-builder`, `wiki-pack` and `wiki-ffi`: 1,346 passed.
- Python: the known 3 failures and 26 errors from the missing `jsonschema`.

Packs `enwiki-physics-37` onward are built this way. The 69 maths packs and physics 1–36 were built before the change.

## CI

- **`ac07631f`** (GIF original fallback):
  - [Rust workspace 48343525145](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48343525145) and [Platform shells 48343525110](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48343525110) passed.
  - [Android FFI bridge 48343525421](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48343525421) **failed** one of 81 UI tests, `ReaderRestoreUiTest.recreationReturnsToTheSameArticleAtTheSameScrollPosition`, which the change does not touch. It passed on the next run.
- **`b069e119`** (photos as JPEG):
  - five passed, including [Rust workspace 48350533096](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48350533096), [Android FFI bridge 48350532866](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48350532866) and [Pack inputs on Windows and macOS 48350533161](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48350533161).
  - [Platform shells 48350533125](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48350533125) **failed**: the desktop app's own `Cargo.lock` lacked the new JPEG decoder (`zune-jpeg`, `zune-core`), and the desktop check runs with `--locked`. It failed the same way on `1ba93497`.
  - Fixed in `048b7281`, which adds only those two entries to `desktop/src-tauri/Cargo.lock`.
