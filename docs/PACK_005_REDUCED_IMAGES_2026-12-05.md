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

## A gap the first trial build found

The first trial build of `enwiki-maths-01` at 500 px stopped at its third article, *0*, with `request failed: InvalidRequest`. The first two articles have no images.

**The cause:** the network transport only lets through Action API URLs it can rebuild exactly from the request builder. For image metadata, it rebuilt them at the fixed 1280 px width. So a 500 px request did not match and was refused before it left the machine. The fail-closed check worked as designed, but the earlier tests never sent a reduced-width request through it.

**The fix:** the transport now rebuilds an image-metadata URL at the width the URL names, with `image_metadata_at`. Only the four standard widths rebuild, so any other width, or a URL without one, is still refused.

**Regression tests:**
- `the_transport_accepts_image_metadata_at_each_standard_width_only` (`wiki-source`): each standard width is accepted; 640, 1920, 0, `abc` and a missing width are refused.
- `a_reduced_image_definition_builds_through_the_canonical_url_check` (`wiki-pack-builder`): a whole `build_pack` at 500 px runs through the replay transport, which refuses non-canonical URLs as the real one does. Every image-metadata request asks `iiurlwidth=500`. Without the fix, this test fails with the same refusal as the real build.

## A second gap: an animated GIF narrower than any rendering

The resumed trial built articles 3–12 and stopped at *120-cell* with `image download rejected: TooLarge`.

**The image:** `File:120-cell.gif` is an animation 254 px wide and 9,099,792 bytes, above the 8 MiB download cap.
- Being narrower than 500 px, it is downloaded as the original.
- Wikimedia's next smaller standard rendering (250 px) is still an animated GIF of 8,968,523 bytes, so it is no way round the cap.
- The gap predates reduced images: the image is narrower than 1280 px too.

**The fix:**
- **A higher download cap for GIF originals only:** `MAX_GIF_SOURCE_BYTES`, 32 MiB, through `ImageDownload::max_bytes`. Such a GIF is still checked against Wikimedia's size and SHA-1.
- **It is packed as a still:** the owner's rule of 2026-11-17 packs an animated GIF over 2 MiB as its first frame, in lossless WebP.
- **Other images keep the 8 MiB cap:** other originals, renderings and SVGs.
- **A new build check:** a packed image above the pack image limit (`MAX_PACK_IMAGE_BYTES`, 8 MiB, which installs enforce) now stops the build with a clear message. Before, the build would have written a pack the phone would refuse.

**Regression test:** `a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not`:
- the 120-cell GIF's exact size passes and verifies;
- one byte over 32 MiB is refused;
- a PNG of the same size is refused;
- a GIF rendering keeps the 8 MiB cap.

## A third gap: the curl transport's own ceiling

With the higher GIF cap, the next run stopped at the same image with `download failed: InvalidLimit`.

**The cause:** the curl transport refuses any request whose limit is above its own 8 MiB ceiling, and it used one ceiling for API replies and image downloads alike. The build's replay test transport has no such ceiling, so the GIF fix's tests passed while the real transport refused the download.

**The fix:**
- **Image downloads** (`get_media`) are allowed up to `MAX_GIF_SOURCE_BYTES`.
- **API replies** keep 8 MiB.
- **Curl's own cap:** curl's `--max-filesize` and the read cap still use each call's own limit, so only a GIF original is ever allowed more than 8 MiB.
- **The app's HTTPS transport** has no fixed ceiling, so it needed no change.

**Regression test:** `an_image_may_be_as_large_as_a_gif_original_but_an_api_reply_may_not`, using the fake-curl harness:
- an image request at the GIF cap is accepted;
- one byte more is refused;
- an API request above 8 MiB is refused.

Without the fix, this test fails with the same `InvalidLimit` as the real build.

## A fourth gap: a file name Wikimedia percent-encodes

The next run built articles up to 87 (about 4 s an article once the member was checked). It then stopped at *A\* search algorithm* with `MediaNotForFile(5)`.

**The cause:** the article shows `File:A* Search Example on North American Freight Train Network.gif`, whose URL Wikimedia writes as `A%2A_Search_Example_….gif`. `assemble_article` checks that each image record is for the file the article names, by comparing the URL's last segment with a few spellings of the name (raw, form-encoded, and form-encoded with `,`). Form encoding leaves `*` as it is, so no spelling matched.

**The fix:** compare the URL's file name, **percent-decoded**, with the name (`media_download::media_file_name`, which also requires a Wikimedia media host and hash directories). So any encoding Wikimedia uses matches, and a different name still does not.

**Regression test:** in `a_real_revision_reads_as_sections_with_math_and_required_images`, `File:A* Search Example (1,2).gif`:
- matches as `A%2A_Search_Example_%281%2C2%29.gif`, as the raw name, and in a mixed spelling;
- does not match as `A%2A_Other.gif`.

The existing swapped-image check still refuses. Without the fix, the first spelling fails.

## A fifth gap: a dropped connection stopped the build

The next run built up to article 95. It then stopped at *Abel (crater)* with `File:Abel crater AS15-M-2507.jpg: download failed: ProcessFailed`.

**The cause:** the same 500 px rendering downloaded at once by hand (HTTP 200, 29,175 bytes), so this was a passing network fault. The curl transport retried only Wikimedia's "slow down" replies (HTTP 429 and 503). A connection refused, reset or timed out made curl exit with an error and status `000`. That counted as `ProcessFailed` and ended the build. Weeks of building cannot stop at every network hiccup.

**The fix:**
- A failed curl exit with **no HTTP reply** (status `000`) is now `CurlTransportError::Unreachable`.
- `Unreachable` is retried with the same backoff as a busy reply: 5, 15, 45 and 120 s, all GET requests.
- A failed exit after a real reply, or malformed or ambiguous status markers, are still `ProcessFailed` and are never retried.

**Regression test:** `a_dropped_connection_is_retried_but_a_malformed_reply_is_not`:
- two drops (exit 56, status 000) and then an answer succeed, after three attempts;
- a connection that never succeeds ends as `Unreachable`;
- exit 23 after a 200 marker stays `ProcessFailed`.

## A sixth gap: a PDF an article shows

The next run built up to article 134. It then stopped at *Actuarial science* with `image metadata rejected: InvalidResponse`.

**The cause:** the article shows `File:Excerpt from CDC 2003 Table 1.pdf` (`application/pdf`). Wikipedia displays it as a rendering of its first page. The download side already handles that: a PDF is packed as Wikimedia's rendering (here `page1-500px-….pdf.jpg`). But the image-metadata parser accepted only `image/*`, `video/*` and `application/ogg`, so it refused the whole reply first.

**The fix:** the parser also accepts `application/pdf`. Other document and executable types are still refused. In a pack, the stored image's type is that of the rendering, as for TIFF and video stills.

**Regression test:** in `missing_files_licences_and_foreign_urls_fail_closed`:
- a reply naming `application/pdf` parses;
- `application/zip`, `application/x-msdownload` and `text/html` are refused.

Without the fix, the PDF case fails with `InvalidResponse`.

## A seventh gap: a GIF's rendering can be large too

The next run built up to article 184. It then stopped at *Alexander horned sphere* with `File:Construcción de esfera de Alexander con cuernos.gif: download failed: ProcessFailed`.

**The cause:** the file is a 600 px animated GIF of 14.3 MB, so at 500 px the build asks for Wikimedia's rendering. That rendering is still an animation, of **10.3 MB**. The 32 MiB GIF allowance applied only to GIF *originals*, so the rendering got the usual 8 MiB limit. curl stopped at that limit with exit 63 (`--max-filesize`), which the transport reported only as `ProcessFailed`.

**The fix:**
- A GIF rendering gets the same 32 MiB download allowance as a GIF original. It is packed as a first-frame still under the owner's rule for animations over 2 MiB, and the pack-side 8 MiB limit still applies to what is packed. Other renderings keep 8 MiB.
- curl's exit 63 is now reported as `ResponseTooLarge`, so a reply over a limit names itself. It is not retried.

**Regression tests:**
- `a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not`: a 500 px rendering of a 600 px, 14 MB GIF may be 32 MiB, and a 10.3 MB GIF body verifies; a JPEG rendering keeps 8 MiB.
- `a_dropped_connection_is_retried_but_a_malformed_reply_is_not`: curl's exit 63 is `ResponseTooLarge`.

Without the fix, they fail with an 8 MiB limit and `ProcessFailed`.

## An eighth gap: an STL 3D model an article shows

The series build stopped in pack 2 (`enwiki-maths-02`) at *Boy's surface*, with `image metadata rejected: InvalidResponse`. This was its first run after `job prepare`. It went straight to articles, with no member decode.

**The cause:** the article shows `File:Surface de Boy.stl`, an STL 3D model (`application/sla`). Wikipedia displays it as a still rendering (`500px-Surface_de_Boy.stl.png`). The download side packs any non-raster file as Wikimedia's rendering, but the metadata parser refused the type, as it had refused PDFs (the sixth gap).

**The fix:** the parser also accepts `application/sla`. Zip, executable and HTML types are still refused.

**Regression test:** `missing_files_licences_and_foreign_urls_fail_closed` now has an `application/sla` reply. Without the fix, it fails with `InvalidResponse`.

## Not yet

- **Trial build:** one maths pack, to measure the time per pack and the size with reduced images, before building the series.

## CI

**`850fdcea`** (exact head), all three workflows passed:
- [Rust workspace 47534898097](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898097), which ran `a_reduced_width_packs_a_wider_raster_as_its_rendering` and `a_definition_may_ask_for_reduced_images_at_a_standard_width`;
- [Platform shells 47534898155](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898155);
- [Android FFI bridge 47534898183](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47534898183), `OK (72 tests)`.

**`56849380`** (exact head, the transport fix), all three workflows passed:
- [Rust workspace 47541007420](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47541007420), which ran `the_transport_accepts_image_metadata_at_each_standard_width_only` and `a_reduced_image_definition_builds_through_the_canonical_url_check`;
- [Platform shells 47541007371](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47541007371);
- [Android FFI bridge 47541007640](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47541007640), `OK (72 tests)`.

**`4338fb8d`** (exact head, the GIF fix), all three workflows passed:
- [Rust workspace 47542952336](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47542952336), which ran `a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not`;
- [Platform shells 47542952266](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47542952266);
- [Android FFI bridge 47542952267](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47542952267), `OK (72 tests)`.

**`ac0c69a8`** (exact head, the curl ceiling fix):
- [Rust workspace 47544636830](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47544636830) passed, including `an_image_may_be_as_large_as_a_gif_original_but_an_api_reply_may_not`.
- [Platform shells 47544636794](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47544636794) passed.
- [Android FFI bridge 47544636748](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47544636748) failed on its first attempt: 2 of 72 instrumented tests could not resolve `api.anthropic.com` from the CI emulator (`UnknownHostException`). The change touches only the desktop curl transport, which Android does not use. Re-running the failed job on the same commit passed all 72.

**`510e652f`** (exact head, the file-name fix), all three workflows passed:
- [Rust workspace 47546887806](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47546887806), which ran `a_real_revision_reads_as_sections_with_math_and_required_images` with the encoded-name cases;
- [Platform shells 47546887811](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47546887811);
- [Android FFI bridge 47546887878](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47546887878), all 72 instrumented tests.

**`5c1f6526`** (exact head, the retry fix), all three workflows passed:
- [Rust workspace 47548842327](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47548842327), which ran `a_dropped_connection_is_retried_but_a_malformed_reply_is_not`;
- [Platform shells 47548842460](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47548842460);
- [Android FFI bridge 47548842464](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47548842464), all 72 instrumented tests.

**`aceefd7c`** (exact head, the PDF fix), all three workflows passed:
- [Rust workspace 47551103086](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47551103086), which ran `missing_files_licences_and_foreign_urls_fail_closed` with the PDF cases;
- [Platform shells 47551103210](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47551103210);
- [Android FFI bridge 47551103216](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47551103216), all 72 instrumented tests.

**`05de3cae`** (exact head, the GIF rendering fix), all three workflows passed:
- [Rust workspace 47553557013](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47553557013), which ran `a_large_gif_original_downloads_with_a_higher_cap_and_other_large_originals_do_not` and `a_dropped_connection_is_retried_but_a_malformed_reply_is_not`;
- [Platform shells 47553557022](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47553557022);
- [Android FFI bridge 47553557089](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47553557089), all 72 instrumented tests.

**`e33eea4e`** (exact head, the STL fix), all three workflows passed:
- [Rust workspace 47560391932](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47560391932), which ran `missing_files_licences_and_foreign_urls_fail_closed` with the STL case;
- [Platform shells 47560391715](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47560391715);
- [Android FFI bridge 47560391905](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47560391905), all 72 instrumented tests.
