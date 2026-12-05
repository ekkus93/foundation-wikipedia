# PACK-005: resumed builds skip the member decode and finished articles (2026-12-05)

The maths trial build (`enwiki-maths-01`) stopped six times on rare cases in its first 135 articles ([reduced images](PACK_005_REDUCED_IMAGES_2026-12-05.md)). Each fix was followed by a resume, and each resume cost:
- **about 13 minutes** decoding the 2.7 GB dump member again, to find the 500 articles' revisions and check the member's SHA-256;
- **re-rendering** every article already done (about 4 s each). Only their images were reused, from the job's image cache.

Over 69 maths packs, and about 1,500 for all of science, that waste matters. The owner agreed to fix it (2026-12-05).

## What a job now keeps

`BuildControl::resume` names a directory. `wiki-pack job` uses `<job>/resume` next to its image cache, and it applies only together with an image cache.

**`selection.json`:**
- **What it holds:** what decoding the member found, meaning each article's page ID, title, namespace, revision, timestamp, redirect target and aliases.
- **How it is keyed:** by the project, member name, the member's pinned SHA-256 and a SHA-256 of the requested titles.
- **On resume:** the member file is **hashed again**, which takes about a minute for 2.7 GB on the build card, against 13 minutes to decode it. The saved selection is used only if every key and the fresh hash match. Otherwise the member is decoded as before, and a changed member is refused by that decode's checksum, exactly as without resume.

**`articles/<page_id>-<revision_id>.json`:**
- **What it holds:** each finished article, written atomically as soon as it is rendered.
- **On resume, it is reused only if all of these hold:**
  - it is for the same page and revision;
  - it still validates;
  - every image it names is in the image cache with exactly that SHA-256.
- **Otherwise** the article is rendered again.
- **With maps:** articles are not reused when interactive maps are drawn, because map planning needs every article's render. The series is built without maps.

A job that succeeds removes `resume`, as it removes its work directory: the pack is verified and published, and nothing is left to resume.

**Limit:** the build report's notices (SVG fallbacks, map notes) cover only the articles rendered in the final attempt.

## Tests

`a_resumed_build_reuses_its_checked_selection_and_finished_articles` (`public_dump_pack`):
- a first build keeps the selection and the article;
- a second build succeeds with a transport that refuses every request, and still has 1 article and 3 images;
- with the saved articles removed, a doctored saved selection (aliases emptied) shows in the article rendered from it, so the saved selection is what a resume uses;
- a saved article whose image was changed in the cache is not reused: offline that build fails, and online it succeeds;
- a member with one bit changed is decoded again and refused.

`an_interrupted_build_job_resumes_and_never_offers_a_partial_pack` now also checks two things:
- a crash mid-download leaves `resume/selection.json`;
- the successful run removes `resume`.

## CI

**`96d0cb60`** (exact head), all three workflows passed:
- [Rust workspace 47552730254](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47552730254), which ran `a_resumed_build_reuses_its_checked_selection_and_finished_articles` and `an_interrupted_build_job_resumes_and_never_offers_a_partial_pack`;
- [Platform shells 47552730367](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47552730367);
- [Android FFI bridge 47552730268](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47552730268), all 72 instrumented tests.
