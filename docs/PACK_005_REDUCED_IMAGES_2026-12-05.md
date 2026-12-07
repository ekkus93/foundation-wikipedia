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

## A ninth gap: an image with no stated licence

The series build stopped in pack 3 (`enwiki-maths-03`) at *Crafoord Prize*, with `image metadata rejected: MissingLicense("File:EdwardLorenz.jpg")`. The Commons file states no licence in its metadata: there is no `LicenseShortName`, only an "Attribution only license" category and a credit to AGU / AIP Emilio Segrè Visual Archives. Refusing to pack it is right. Stopping a 500-article pack for it is not.

**The owner's decision (2026-12-05):** leave the figure out, keep the article, show a short note in its place, and list every image left out in the build report.

**What the build now does:**
- **In `render_dump_article`:** when a metadata reply says a file has no licence, that file leaves the request and the metadata for the rest is asked for again. The file is never downloaded.
- **`ExtractedArticle::leave_out_image`** removes the file from the article's images and drops its media blocks. Later images move up one place, and other blocks keep their ordinals, so their citation IDs do not change.
- **`reader_document::leave_out_image_html`** takes the source off that file's `<img>` in the stored (sanitized) HTML and puts "Image not included: no licence stated." after it. Readers load nothing for an image with no source, so the note stands in its place. No reader change is needed, and other unpacked images such as sister-project logos are untouched.
- **The build report** lists each one as `<article>: <file> left out: no licence stated`.

Any other metadata problem still stops the build.

**What was tried first and dropped:** first I made readers note every pack image with no source. On the Hypotenuse fixture that noted four images: the left-out one, plus sister-project logos and an icon that packs never held. So the note is put only on the file that was left out.

**Regression tests:**
- `an_image_left_out_takes_its_blocks_and_later_images_move_up` (`rendered_article`).
- `an_image_left_out_of_a_pack_is_noted_where_it_was` (`reader_document`): one note, at that image only; the other image still loads in a pack; an unknown name changes nothing.
- `an_image_with_no_stated_licence_is_left_out_with_a_note` (`public_dump_pack`). The test transport serves `File:Pythagorean.svg` with no licence:
  - the article keeps its other 2 images;
  - the metadata is asked for again without the file, and the file is never downloaded;
  - the article validates;
  - the page shows the note once and loads the 2 packed images;
  - a download failure still stops the build.

## A tenth gap: a rendering Wikimedia cannot serve

The series build stopped in pack 6 (`enwiki-maths-06`) at *KSEG (software)*. The first attempt failed with `File:Kseg-en.png: download failed: HttpStatus(500)`, and the retry with `HttpStatus(429)`.

**The cause:** the file is a 724 px, 28 KB PNG, wider than 500 px, so the build asks for its 500 px rendering. Wikimedia's thumbnailer failed on it (500), then throttled further attempts (429) at every width: 330, 500 and 960 px. A control thumbnail on the same host loaded at the same time, and the original downloads normally.

**The fix:**
- A rendering of a web-raster original (PNG, JPEG, GIF or WebP) of at most 2 MiB (`MAX_ORIGINAL_FALLBACK_BYTES`) now carries that original's URL, format, size and SHA-1 (`ImageDownload::original`).
- If the rendering cannot be fetched (after the transport's own retries), the media store downloads the original instead. It checks the original against Wikimedia's SHA-1 like any other original, and packs it as usual (a PNG losslessly as WebP).
- The result is also kept under the rendering's URL, so it is not asked for again.
- The build report says `<file>: kept as its original; Wikimedia could not serve its rendering (<error>)`.
- Large originals, TIFFs, PDFs and other non-web formats have no fallback, and their failure stands. An original that fails its SHA-1 check is refused, and the error names both failures.

**Regression tests:**
- `a_rendering_of_a_small_raster_keeps_its_original_to_fall_back_on` (`media_download`): a 724 px, 28 KB PNG at 500 px keeps its original; a PNG over 2 MiB, a TIFF and a PDF do not.
- `a_small_original_is_packed_when_its_rendering_cannot_be_fetched` (`public_dump_pack`), with a transport that refuses every rendering with 429:
  - the original is fetched, verified and packed, and the fallback is reported;
  - a second fetch asks for nothing;
  - an original with the wrong SHA-1 is refused;
  - without an original to fall back on, the failure stands.

## An eleventh gap: an original too large to pack, narrower than the pack width

The series build stopped in pack 7 (`enwiki-maths-07`) at *Mandelbrot set*, with `image download rejected: TooLarge`.

**The cause:** `File:Mandelbrot gradient iterations.gif` is 480 px wide, narrower than the pack's 500 px, so the build asks for the original. The original is **80.7 MB**, far above even the 32 MiB GIF allowance. Wikimedia's 330 px rendering of it is a single-frame still of 33 KB.

**The fix:** when a web-raster original is narrow enough to pack as it is but too large, the build asks for its rendering at the largest standard width below its own (330 px here; a 1000 px original in a 1280 px pack renders at 960). The rendering's URL is built on Wikimedia's thumbnail path and passes the canonical media URL check. An original narrower than every standard width is still refused as too large.

**Regression test:** `an_original_too_large_to_pack_uses_a_narrower_standard_rendering`:
- the 480 px, 80.7 MB GIF at 500 px becomes the 330 px rendering;
- a 1000 px original at 1280 px renders at 960;
- a small 480 px original is still packed as the original;
- a 300 px, 80.7 MB original is still `TooLarge`.

## A twelfth gap: a project page's title stopped a whole dump member

Dump member 1 finished (all 12 packs built and verified, then deleted). Member 2 (`enwiki-2026-11-01-p1108872p3856167.xml.bz2`, 2,807,168,214 bytes) downloaded and matched its SHA-256, but reading it stopped with `dump member rejected: OutputFailure` before any of its 9 packs could start.

**The cause:** a throwaway diagnostic (in `./tmp`, not committed) fed the decoded member through the same page reader and reported the page. It is page 3112900, a 2005 deletion discussion in the project namespace (ns 4). Its title is `Wikipedia:Articles for deletion/DÅ itashimashite` with an invisible C1 control, U+008D, after the `Å`: an old encoding error that is still in the dump. The page reader rejects control characters in every title, and a rejected title fails the whole member. That is right for articles but stops a 2.8 GB member over a page no pack uses. The real error was hidden because the reader's failure surfaced only as `OutputFailure`.

**The fix:** a reader that only uses articles (`decode_bzip2_xml_article_metadata_for_project`, used by the pack builder's member index) now passes over a **non-article** page whose title or redirect target fails the label checks. The page is counted as skipped, not reported. What still holds:
- an article (ns 0) with such a title or redirect still stops the read;
- empty or oversized labels are never tolerated;
- every structural, size, identity and checksum check still applies;
- all other dump readers (census, ingest) keep the strict behaviour, unchanged.

**Regression tests:**
- `a_reader_of_articles_passes_over_non_articles_with_unusable_labels` (`wiki-source`): the ns 4 title and a ns 4 redirect with a bidi control are skipped and the next page is read; ns 0 pages with the same faults fail; empty and oversized titles fail; the strict reader still rejects the project page.
- `a_non_article_page_with_an_unusable_title_does_not_stop_the_member` (`wiki-pack-builder`): a member holding those project pages indexes and selects its articles, and one where an article has the fault is refused.

## An article the dump does not hold

After the twelfth fix, member 2 read to the end, but the build stopped with `not articles in this dump: Financial econometrics` (pack `enwiki-maths-15`).

**The cause:** the 2026-11-01 `page` table lists page 1626747, *Financial econometrics*, as an ordinary article (ns 0, not a redirect, latest revision 1325750522). The content dump member that covers its page range has neither its title nor its page ID. The page is missing from Wikimedia's dump; the builder's refusal was correct.

**What was done (data, no code change):** all 1,627,305 titles in member 2 were compared with the 4,025 titles its 9 packs ask for. *Financial econometrics* is the only one missing. It was added to the existing `exclude` list of `enwiki-maths-15.json`. The series index (`series.json`) was updated: definition SHA-256 `d8e652c9…`, 446 articles (series total 29,362). The originals are kept beside them as `.orig`. Job 15 was still queued with no work done, so it was removed and recreated from the new definition. The build report lists the article as left out because the dump lacks it. Missing titles still stop the build, so each one is seen and decided on.

## A thirteenth gap: an article renamed after the dump

Packs 13–16 built from member 2. Pack 17 (`enwiki-maths-17`) then stopped twice at *List of fractals by Hausdorff dimension* with `rendered revision rejected: RevisionMismatch`.

**The cause:** the dump names page 2506864, revision 1380400268 (2026-10-15), under that title. Asked to render that revision on 2026-12-06, the Action API returns the same page ID and revision, but the page has since been renamed *List of fractals*. The reply check compared the title as well as the IDs, so a rename after the dump looked like a mismatch. Page and revision IDs never change: the revision's text is the same.

**The fix:** the dump renderer uses a dump variant of the check, `parse_dump_rendered_revision_with_source`. It accepts a reply under a newer title only when:
- the page ID, revision ID and namespace all match the dump;
- the new title is itself valid (no controls, bidi marks or noncharacters).

The pack keeps the dump's title, which matches the series definitions and redirects, and the build report says `<dump title>: renamed since the dump to "<title now>"; packed under its dump title`. The online reader's check is unchanged and still refuses any title change.

**Regression tests:**
- `a_dump_revision_may_be_rendered_under_a_newer_title_and_nothing_else` (`wiki-source`): the online check still refuses the rename; the dump check accepts it, keeps the pinned title and returns the new one. A different revision or page, a non-zero namespace, and an empty, bidi-marked or missing title are all still refused.
- `a_page_renamed_after_the_dump_is_packed_under_its_dump_title` (`wiki-pack-builder`): a renamed page is packed under its dump title and reported; an unrenamed one reports nothing; a different revision is still refused.

## A fourteenth gap: an SVG nobody can render

Member 2's last packs (18–21) were built, verified and the member deleted. Member 3 built packs 22–25. Pack 26 (`enwiki-maths-26`) then stopped twice at *Scale space implementation*: `File:Smoothing Filter Pole Zero Plot.svg: download failed`, HTTP 500, then 400.

**The cause:** the file is a 2,927-byte CorelDRAW X6 SVG that uses Inkscape's `sodipodi:` attributes without declaring the `sodipodi` namespace. It is not well-formed namespaced XML, so:
- the pack's SVG sanitiser refused it (`Malformed("an unknown namespace prefix 'sodipodi'")`) and the build asked for Wikimedia's rendering instead;
- Wikimedia's renderer fails on it too: the thumbnail answers `Too many thumbnail requests for failing image`.

With both paths closed, the article could not be built.

**The fix:** when the parser reports an undeclared prefix that is one of the two well-known editor prefixes (`sodipodi`, `inkscape`), the sanitiser declares it on the root `svg` start tag and parses again. Each prefix is added at most once, so the repair always ends. The allowlist then drops those attributes like any other editor metadata, so nothing of them reaches the pack. What is unchanged:
- any other undeclared prefix is still `Malformed`;
- a root that is not `svg` is never repaired;
- the DOCTYPE, node, depth, element, attribute and CSS checks are unchanged.

The real file now sanitises to a 2,552-byte vector.

**Regression test:** `undeclared_editor_prefixes_are_declared_and_dropped_but_no_others` (`wiki-store`), on a reduced copy of the file:
- the drawing is kept and no `sodipodi`/`inkscape` is left;
- an `evil:` prefix is still refused;
- a non-`svg` root is still refused.

### A second article the dump does not hold

Member 4 then stopped the same way at `not articles in this dump: Singapore math` (pack `enwiki-maths-32`). The 2026-11-01 `page` table lists page 9237855 as an ordinary article (ns 0, not a redirect, latest revision 1384146019), but member 4 does not hold it. All 3,117,474 titles in member 4 were compared with the 2,014 its 5 packs ask for; *Singapore math* is the only one missing. It was handled as *Financial econometrics* was:
- added to the `exclude` list of `enwiki-maths-32.json`;
- the series index updated: definition SHA-256 `bb28ef02…`, 401 articles, series total 29,361;
- the originals kept as `enwiki-maths-32.json.orig` and `series.json.before-32`;
- the still-queued job recreated.

## A fifteenth gap: a redirect kept with a zero-width character

Member 3's last packs (26, 27) were built, verified and the member deleted. Member 4 (`enwiki-2026-11-01-p7952928p13004134.xml.bz2`) downloaded and matched its SHA-256, but reading it stopped with `dump member rejected: OutputFailure`.

**The cause:** the diagnostic, now run in the build's own lenient mode, found page 10616330 in the article namespace: `Q<U+FEFF>: Are We Not Men? A: We Are Devo!`, a **redirect** to *Q. Are We Not Men? A: We Are Devo!*. Its title holds U+FEFF, an invisible zero-width character that the label checks refuse. It is there on purpose: its last edit closed a redirects-for-discussion on zero-width characters as keep. The twelfth fix only passed over pages outside ns 0, so this ns 0 redirect still failed the member.

**The fix:** a redirect is never packed as an article, only used as an alias of its target. The lenient reader now also passes over a **redirect** whose title or target fails the label checks, in any namespace. Its target is unaffected; only that unusable alias is dropped. An article (ns 0, not a redirect) with an unusable title still stops the read, and all other checks are unchanged.

**Regression tests (extended):**
- `a_reader_of_articles_passes_over_non_articles_with_unusable_labels` (`wiki-source`): ns 0 redirects with a U+FEFF title or a zero-width target are skipped; an ns 0 article with a C1 control still fails.
- `a_non_article_page_with_an_unusable_title_does_not_stop_the_member` (`wiki-pack-builder`): a member holding such redirects indexes; the target is selected without the unusable alias; an article with such a title is still refused.

## Articles deleted after the dump

Packs 28–31 were built and verified from member 4. Pack 32 then stopped at its 87th article, `could not build "Society for Quantitative Analysis of Behavior": rendered revision rejected: ApiError`, on both tries. The dump holds page 12846728 at revision 1371091066, but the Action API now answers `nosuchrevid` for that revision and `missing` for the page. The deletion log shows it was deleted on 2026-11-28 after a deletion discussion, 27 days after the dump. A deleted article cannot be rendered, and Wikipedia has removed it, so it is not packed.

So that this does not stop the build pack by pack, every title still to be built (packs 32–69) was checked against the live wiki by title in batches of 50. Seven are now missing, and the deletion log shows each was deleted after 2026-11-01:

| Pack | Article | Deleted |
|---|---|---|
| 32 | Society for Quantitative Analysis of Behavior | 2026-11-28 |
| 69 | Continuous binomial distribution | 2026-11-24 |
| 69 | Snapology | 2026-11-25 |
| 69 | Agentive logic | 2026-11-26 |
| 69 | Viterbi semiring | 2026-11-26 |
| 69 | Prevalence threshold | 2026-12-02 |
| 69 | Quantum geometry (condensed matter) | 2026-12-06 |

They were handled as the articles the dump does not hold:
- added to the `exclude` lists of `enwiki-maths-32.json` (400 articles, SHA-256 `187c2150…`) and `enwiki-maths-69.json` (480 articles, SHA-256 `989a8045…`);
- the series index updated. The series total is now 29,354, and the index's top-level total, which the two earlier exclusions had left at 29,363, now matches the sum of its packs;
- the earlier files kept as `enwiki-maths-32.json.before-deleted`, `enwiki-maths-69.json.orig` and `series.json.before-deleted`;
- job 32 set aside (`jobs-set-aside/`) and recreated, with its 297 verified image downloads moved into the new job. Job 69 had not been created yet.

A page deleted between this check and its pack's build will still stop the build in the same way.

## A sixteenth gap: a wiki's stated hash names another upload

Pack 32 was then built (400 articles) and member 4 deleted. Member 5 (`enwiki-2026-11-01-p13004135p18449442.xml.bz2`) downloaded and verified, and pack 33 was built. Pack 34 stopped on both tries at `could not build "Freshman's dream": File:Freshman's Dream.svg: image refused: DigestMismatch`.

**The cause:** the file is on Commons, uploaded twice on 2012-05-02, 4 seconds apart (18:02:06, 7,396 bytes, SHA-1 `913ffade…`; 18:02:10, 7,813 bytes, SHA-1 `9515fee5…`). Commons' own `imageinfo` lists the 18:02:06 upload as current, and the media host serves its bytes (7,396 bytes, `913ffade…`). enwiki's `imageinfo` for the same shared file lists the 18:02:10 upload as current. The builder checks the original against enwiki's stated size and SHA-1, so it refused bytes that Commons itself says are current. Wikimedia's two records disagree; neither set of bytes was tampered with.

**The fix:** when an SVG original does not match the stated size and SHA-1, its bytes are still never packed in any form. Instead, Wikimedia's rendering of the file is packed, as for an SVG the sanitiser refuses. The rendering is downloaded separately and checked as every rendering is: no hash, but TLS to the fixed media hosts, the size cap and the file signature. The build report says so: `File:…: kept as its 500 px rendering, not as a vector (its original did not match the size and SHA-1 the wiki states)`. An SVG with no rendering URL is still refused, and so is any raster original that does not match its hash.

**Regression test:** `an_svg_that_does_not_match_its_stated_hash_is_packed_only_as_its_rendering` (`wiki-pack-builder`). An SVG that does not match its stated hash is packed as its rendering, with the notice. No stored object contains the unmatched bytes, and without a rendering the SVG is refused with `DigestMismatch`.

## Unavailable articles left out automatically

Two articles missing from the dump and seven deleted since it each stopped the build until they were excluded by hand. Each cost about 25 minutes: a full read of the member to find the title, then a check of every title. On 2026-12-06 the owner chose to have such articles left out automatically and listed in the build report.

**The change:** a build **job** (`wiki-pack job prepare` and `job run`, which the series driver uses) now leaves out two kinds of requested article that cannot be packed:
- **not in the dump:** a title the member does not hold as an article. The job selects the rest and keeps the missing titles with its saved selection (`not_in_dump` in `resume/selection.json`), so a resumed run lists them again;
- **deleted since the dump:** an article whose pinned revision the Action API answers with `nosuchrevid`. Only that exact error code counts. Any other error reply, a transport failure or an oversized reply still stops the build as before.

The report lists each one:
- `<title>: article left out: not in the dump`
- `<title>: article left out: deleted from the wiki since the dump`

The driver now copies these lines into `build-maths.log`.

**Limits:**
- At most 10 articles (`MAX_LEFT_OUT_ARTICLES`) may be left out of one pack. More than that points to something other than a few missing or deleted pages, and stops the build as before. So does a pack with nothing left to build.
- A one-shot build (`BuildControl::default()`, `preselect_member(…, false, …)`) is unchanged: either case still stops it, with `NotInDump` or the new `RevisionGone`.
- A selection kept by a job that left titles out is never reused by a build that may not.

The series index's article counts stay as the definitions give them; a pack's report gives the number actually packed. The nine titles already excluded by hand stay excluded.

**Regression tests:**
- `only_a_nosuchrevid_reply_says_a_pinned_revision_is_gone` (`wiki-source`): enwiki's real reply for revision 1371091066 counts. Other error codes, a code in the wrong place, a duplicated key, a non-error reply and an oversized reply do not.
- `a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since` (`wiki-pack-builder`):
  - a job packs the rest and lists both kinds, and lists them again when resumed from its kept selection;
  - `preselect_member` keeps the missing title;
  - outside a job, each case stops the build, and a job's selection is not reused there;
  - 11 missing titles, or nothing left to build, still stop a job.
  - Disabling the deleted-article handling makes this test fail.

## A seventeenth gap: a small original whose stated hash names another upload

Packs 41–46 were built from members 7 and 8; none of their titles was missing or deleted. Member 9 (`enwiki-2026-11-01-p33726593p38775512.xml.bz2`, packs 47–50) was prepared, and pack 47 stopped on both tries at `could not build "Constant-mean-curvature surface": File:Asymmetric trinoid.png: image refused: DigestMismatch`.

**The cause:** the sixteenth gap again, for a raster. The Commons file has two uploads, both stamped 2012-10-08T23:50:17Z. enwiki's `imageinfo` lists the 308 px, 11,428-byte upload (SHA-1 `f71b9378…`) as current. Commons lists the 359 px, 11,449-byte upload (`ad1e3894…`) as current, and the media host serves those bytes. A web raster no wider than the pack width is downloaded as its original and must match the wiki's stated hash. There is no separate rendering to fall back on: Wikimedia's thumbnail URL at that width is the original itself.

**The owner's choice (2026-12-06):** leave the image out, as for an image with no stated licence, and keep the rule that every original packed matches a stated hash. Two other options were declined: asking Commons for its own hash, which would add the Commons Action API to the URLs a build may fetch, and packing the bytes unverified.

**The fix:** when an original's bytes do not match the wiki's stated size and SHA-1, and no rendering can stand in, the image is left out of the article. This covers a raster original, an SVG with no rendering, and a rendering that failed whose original then fails its hash.
- The image's source is taken off in the stored HTML, and a new note, `Image not included: its file could not be verified.` (`IMAGE_UNVERIFIED_NOTE`), stands in its place.
- The build report says `<article>: <file> left out: its file did not match the size and SHA-1 the wiki states`.
- The unmatched bytes are never stored.
- Any other refusal (a failed download, a wrong format, a size above the limits) still stops the build.
- An SVG with a rendering is still packed as its rendering (the sixteenth gap).

**Regression tests:**
- `an_original_that_does_not_match_its_stated_hash_is_left_out_with_a_note` (`wiki-pack-builder`):
  - a PNG original served as other bytes than stated is left out;
  - the other two images are packed;
  - no stored object holds the served bytes;
  - the page shows the new note, not the licence note, and loads nothing for it;
  - a failed download still stops the article.
  - Disabling the leave-out makes it fail.
- `an_image_left_out_of_a_pack_is_noted_where_it_was` (`wiki-source`, extended): the new note takes the licence note's place, and a note's text is escaped.

## An eighteenth gap: an article whose dumped revision text was hidden

Packs 47–66 were built from members 9–17, with no stop. Member 18 (`enwiki-2026-11-01-p75691485p80168733.xml.bz2`, packs 67–68) was prepared, pack 67 was built (283 articles), and pack 68 stopped on both tries at `could not build "Lottery ticket hypothesis": rendered revision rejected: ApiError`.

**The cause:** the page (77166040) still exists, now at revision 1389913797 (2026-12-06). The dump pins revision 1383018192 (2026-10-31), and that revision's text has since been deleted on the wiki (revision deletion). The revision is still listed, but asking the Action API to render it gives `{"error":{"code":"permissiondenied","info":"You don't have permission to view deleted text or changes between deleted revisions."}}`. Only `nosuchrevid`, for a revision that no longer exists at all, was treated as "deleted since the dump".

**The fix:** this falls under the owner's choice of 2026-12-06 to leave out unavailable articles. A job now also leaves out an article whose pinned revision's text is hidden, within the same limit of 10 left-out articles per pack:
- `reply_says_revision_text_is_hidden` (`wiki-source`) accepts only a small, strictly parsed reply whose `error.code` is `permissiondenied`.
- The build report says `<title>: article left out: its text was hidden on the wiki since the dump`.
- Outside a job, it stops the build with `DumpPackError::RevisionHidden`.

**Regression tests:**
- `only_a_permissiondenied_reply_says_a_pinned_revision_text_is_hidden` (`wiki-source`): the reply enwiki gave is recognized. Other error codes, the code only in `info`, a duplicate `error` key, an oversized reply and non-JSON are not, and a hidden reply does not count as `nosuchrevid`.
- `a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since` (`wiki-pack-builder`, extended): a third title whose revision answers `permissiondenied` is left out and listed by a job, and stops a strict build with `RevisionHidden`.
  - Disabling the new check makes this test fail.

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

**`4405a1f9`** (exact head, images with no stated licence left out), all three workflows passed:
- [Rust workspace 47570210120](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47570210120), which ran `an_image_left_out_takes_its_blocks_and_later_images_move_up`, `an_image_left_out_of_a_pack_is_noted_where_it_was` and `an_image_with_no_stated_licence_is_left_out_with_a_note`;
- [Platform shells 47570210134](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47570210134);
- [Android FFI bridge 47570210136](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47570210136), all 72 instrumented tests.

**`65a8e589`** (exact head, the original fallback), all three workflows passed:
- [Rust workspace 47581275138](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47581275138), which ran `a_rendering_of_a_small_raster_keeps_its_original_to_fall_back_on` and `a_small_original_is_packed_when_its_rendering_cannot_be_fetched`;
- [Platform shells 47581275175](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47581275175);
- [Android FFI bridge 47581275164](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47581275164), all 72 instrumented tests.

**`c0d05dd8`** (exact head, the narrower rendering), all three workflows passed:
- [Rust workspace 47618385339](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47618385339), which ran `an_original_too_large_to_pack_uses_a_narrower_standard_rendering`;
- [Platform shells 47618385351](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47618385351);
- [Android FFI bridge 47618385324](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47618385324), all 72 instrumented tests.

**`63058212`** (exact head, non-article pages with unusable titles), all three workflows passed:
- [Rust workspace 47632839397](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47632839397), which ran `a_reader_of_articles_passes_over_non_articles_with_unusable_labels` and `a_non_article_page_with_an_unusable_title_does_not_stop_the_member`;
- [Platform shells 47632839333](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47632839333);
- [Android FFI bridge 47632839496](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47632839496).

With this fix the series build read member 2 to the end (13 minutes, 2026-12-06 01:24–01:38); the read now gets past page 3112900.

**`28aa47e5`** (exact head, an article renamed after the dump), all three workflows passed:
- [Rust workspace 47644901204](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47644901204), which ran `a_dump_revision_may_be_rendered_under_a_newer_title_and_nothing_else` and `a_page_renamed_after_the_dump_is_packed_under_its_dump_title`;
- [Platform shells 47644901224](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47644901224);
- [Android FFI bridge 47644901180](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47644901180).

**`1f3a139d`** (exact head, undeclared editor prefixes in an SVG), all six workflows passed. The `wiki-store` change also ran the path-filtered workflows:
- [Rust workspace 47660949713](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949713), which ran `undeclared_editor_prefixes_are_declared_and_dropped_but_no_others`;
- [Platform shells 47660949710](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949710);
- [Android FFI bridge 47660949657](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949657);
- [Android Rust ABI qualification 47660949684](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949684);
- [Android record codec probe 47660949646](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949646);
- [Pack inputs on Windows and macOS 47660949739](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47660949739).

**`a19ec578`** (exact head, redirects with unusable titles), all three workflows passed:
- [Rust workspace 47666657587](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47666657587), which ran the two extended regression tests;
- [Platform shells 47666657470](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47666657470);
- [Android FFI bridge 47666657495](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47666657495).

Before the restart, the diagnostic in the build's lenient mode read all of member 4 (12,254,897,813 decoded bytes) to its last page with no error.

**`3cd9180e`** (exact head, an SVG that does not match its stated hash), all three workflows passed:
- [Rust workspace 47684198412](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47684198412), which ran `an_svg_that_does_not_match_its_stated_hash_is_packed_only_as_its_rendering`;
- [Platform shells 47684198485](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47684198485);
- [Android FFI bridge 47684198395](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47684198395).

After the restart, pack 34 resumed and was built (420 articles, 587 images). Its build report says `File:Freshman's Dream.svg: kept as its 500 px rendering, not as a vector (its original did not match the size and SHA-1 the wiki states)`.

**`16c5529f`** (exact head, unavailable articles left out by jobs), all three workflows passed:
- [Rust workspace 47695510154](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47695510154), which ran `only_a_nosuchrevid_reply_says_a_pinned_revision_is_gone` and `a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since`;
- [Platform shells 47695510168](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47695510168);
- [Android FFI bridge 47695510111](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47695510111).

The release binary was rebuilt from `16c5529f` while the driver was downloading member 7, so member 7's packs (41–43) are the first prepared and built with it.

**`55a92f86`** (the image-hash leave-out):
- [Platform shells 47721328890](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47721328890) and [Android FFI bridge 47721328891](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47721328891) passed.
- [Rust workspace 47721328981](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47721328981) **failed on its first attempt**, in an unrelated, pre-existing test: `exact_tree_accepts_only_declared_verified_files` (`crates/wiki-source/tests/public_dump_strict.rs`) panicked with `File exists`. Its fixture named a temp directory only by process ID and clock reading, so two of that file's tests, running in parallel, could pick the same name. The same attempt ran `an_original_that_does_not_match_its_stated_hash_is_left_out_with_a_note` and `an_image_left_out_of_a_pack_is_noted_where_it_was`, and both passed.
- The failed job was rerun on the same commit and passed.

After the restart, pack 47 resumed and was built (376 articles). Its build report says `Constant-mean-curvature surface: File:Asymmetric trinoid.png left out: its file did not match the size and SHA-1 the wiki states`.

**`d060528a`** (exact head) fixes that flaky test: each fixture directory now also takes a number from a process-wide counter. All three workflows passed:
- [Rust workspace 47723293401](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47723293401), which ran all four `exact_tree_*` tests;
- [Platform shells 47723293407](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47723293407);
- [Android FFI bridge 47723293353](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47723293353).

**`10223d87`** (exact head, the hidden-revision leave-out):
- [Rust workspace 47771737491](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47771737491) passed. It ran `only_a_permissiondenied_reply_says_a_pinned_revision_text_is_hidden` and `a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since`.
- [Platform shells 47771737406](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47771737406) passed.
- [Android FFI bridge 47771737392](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47771737392) **failed on its first attempt**, then passed all 72 instrumented tests (`OK (72 tests)`) on a re-run of the same commit.
  - **The first attempt:** the same two figure tests in `PackImagesUiTest` failed, with the same signs of an emulator fault as recorded in `PACK_005_SHARED_MEMBER_READS_2026-12-05.md`. The emulator logged `Unable to connect to adb daemon on port: 5037` at start-up, and the screenshot showed the figure's red and blue dimmed (`#500000`, `#000050`, background `#606060`).
  - This commit changes no Android or FFI code.

The docs commits `4f806850` and `995f41a2` passed Rust workspace and Platform shells.

After the restart, pack 68 resumed and was built (281 articles, 447 images). Its build report says `Lottery ticket hypothesis: article left out: its text was hidden on the wiki since the dump`.

## The maths series is built

At 2026-12-07 00:03 the driver logged `DONE: all members built`. All 69 jobs (`enwiki-maths-01`…`69`) report `succeeded`. Each pack was verified before its dump member was deleted.
- **Articles:** 29,352 packed of the 29,354 selected.
- **Size:** 5,620,351,212 bytes in all, as 69 `pack.wpack` files on the microSD card.
- **Left out automatically:** two articles, both listed in their packs' reports:
  - `Lottery ticket hypothesis: article left out: its text was hidden on the wiki since the dump` (pack 68);
  - `Invariant imbedding: article left out: deleted from the wiki since the dump` (pack 69).

PACK-005 stays unchecked, as the owner holds it. Moving the packs to the A54 is next.
