# PACK-005: reduced images for the maths and science series (2026-12-05)

This is step 4 of the owner's complete maths and science series. The owner chose **reduced images** for it (2026-12-05).

## What packs did

PACK-003 packs every image an article shows:
- **A raster no wider than 1280 px** (`OFFLINE_IMAGE_WIDTH`) is downloaded as the original and checked against Wikimedia's size and SHA-1.
- **A wider raster, TIFF, PDF or video still** is downloaded as Wikimedia's own rendering at 1280 px, with WebP preferred.
- **An SVG** is kept as a sanitised vector, and is not affected by width.

So images were already bounded, but at 1280 px. For hundreds of thousands of articles on a phone's microSD, that is more than a reader needs.

## The change

**A definition may now ask for a smaller rendering width:**
- `image_width` is one of **330, 500, 960 or 1280**. These are Wikimedia's standard thumbnail steps, which its media servers keep and serve without throttling. Any other width is refused.
- A raster wider than `image_width` is packed as Wikimedia's rendering at that width.
- A raster at most that wide stays the verified original.
- SVGs are unchanged.

**Compatibility:** the field is absent from older definitions and means 1280 there. Their canonical form and hash are unchanged.

**The code:**
- `wiki-source`:
  - `OFFLINE_IMAGE_WIDTHS`;
  - `WikipediaRequests::image_metadata_at(files, width)` (`iiurlwidth`);
  - `parse_image_downloads_at(body, files, width)`.
  - The existing `image_metadata` and `parse_image_downloads` keep 1280.
- `wiki-pack-builder`:
  - `DumpMediaStore::set_image_width`, which refuses other widths;
  - `PackDefinition.image_width`, which is validated, and which `build_pack` applies to the build's media store.
- **The image cache:** it is keyed by download URL. A rendering's URL names its width, so packs of different widths never share a wrong-sized image.
- **`wiki-pack split-series --image-width <330|500|960|1280>`** writes the width into every definition of a series, and into `series.json`.

## Tests

- **`wiki-source`:**
  - a 1000 px PNG is the verified original at 1280 but the 960 px rendering at 960;
  - a 960 px PNG stays the original at 960;
  - image metadata asks `iiurlwidth=960`, and widths 0, 640 and 1920 are refused.
- **`wiki-pack-builder`:**
  - a definition without the field serialises without it;
  - 960 is accepted and survives a round trip;
  - 0, 640 and 2000 are refused;
  - the media store starts at 1280, takes 500 and refuses 640.
- **CLI:** `split-series --image-width 960` puts 960 in the definitions and in `series.json`.

## The owner's width

On 2026-12-05 the owner chose **500 px** for the maths series. That is about a seventh of 1280 px's pixels. Diagrams drawn as SVG stay vectors.

## Not yet

- **Trial build:** one maths pack, to measure the time per pack and the size with reduced images, before building the series.

## CI

**`850fdcea`** (exact head), all three workflows passed:
- [Rust workspace 47534898097](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898097), which ran `a_reduced_width_packs_a_wider_raster_as_its_rendering` and `a_definition_may_ask_for_reduced_images_at_a_standard_width`;
- [Platform shells 47534898155](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898155);
- [Android FFI bridge 47534898183](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898183), `OK (72 tests)`.
