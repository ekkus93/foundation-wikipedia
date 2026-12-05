# PACK-005: the first maths pack, a trial build at 500 px images (2026-12-05)

This is step 4 of the owner's complete maths and science series. It is the first pack of the [maths series](PACK_005_SERIES_SPLIT_2026-12-05.md), built with [reduced images](PACK_005_REDUCED_IMAGES_2026-12-05.md) as a durable `wiki-pack job` on the build card.

## Result

`enwiki-maths-01` ("Mathematics 1 of 69", *\*-algebra* to *Bayesian network*). Its definition SHA-256 is `cb0eaf44…55cb`.

| | |
|---|---|
| Articles | 500 |
| Images shown / distinct images packed | 1,952 / 1,718 |
| Pack file | 141.3 MB (installed 141.0 MB) |
| Articles / images / indexes | 10.6 MB / 130.0 MB / 0.4 MB |
| Saved by sharing images between articles | 14.5 MB |
| Downloaded from Wikimedia | 205.5 MB |
| Dump member read | 2,692.4 MB |

The written pack verified as an installer checks it. Images are **92%** of the pack even at 500 px.

**SVGs:** 14 were kept as their 500 px rendering rather than as vectors. The sanitiser refused them for embedded raster images, fonts, unsafe CSS, a DOCTYPE, size, or not being SVG. The report used to say "1280 px" for these whatever the width; it now names the pack's width (`an_svg_fallback_notice_names_the_width_packed`).

## How it went

Eight attempts in all. Seven stopped on rare cases, each fixed with a regression test before resuming ([gaps 1–7](PACK_005_REDUCED_IMAGES_2026-12-05.md)):
1. 500 px metadata URLs;
2. a 9 MB GIF original;
3. curl's own reply ceiling;
4. `%2A` in a file name;
5. a dropped connection;
6. a PDF;
7. a 10 MB GIF rendering.

The job kept its verified images throughout, and from attempt 8 it also kept its selection and finished articles ([resumable builds](PACK_005_RESUMABLE_BUILDS_2026-12-05.md)).

**The last attempt took 29 minutes:**
- about 13 minutes decoding the member, the last full decode for this job;
- about 16 minutes rendering all 500 articles and writing the pack. 184 of them already had their images.

## Projection for the maths series

| | |
|---|---|
| Size | 0.28 MB an article × 29,363 articles ≈ **8.3 GB** for 69 packs |
| Build time | about 40 minutes for a fresh pack (13-minute decode, then 2–3 s an article) ≈ **45 hours** for 69 packs |
| Build card | 45.2 GB free after this pack |

These are estimates from one pack. Image use varies by subject, and an article on geometry has more figures than one on logic.

About 15 of those hours are decoding: each of the 19 members is decoded once for each of its packs, about 3.6 times. Decoding a member once for all its packs would save most of that.

## Not yet

- **The A54's card:** its free space has not been measured yet. The phone was not connected.
- **The other 68 packs:** not built yet.
- **Apps:** cross-pack search and bulk import on Android.
- **Owner review:** checking named-after articles such as *Abel (crater)*, which the share rule admitted, in the built packs.

## CI

**`73ee36c9`** (exact head), all three workflows passed:
- [Rust workspace 47556890813](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47556890813), which ran `an_svg_fallback_notice_names_the_width_packed`;
- [Platform shells 47556890830](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47556890830);
- [Android FFI bridge 47556890767](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47556890767), all 72 instrumented tests.
