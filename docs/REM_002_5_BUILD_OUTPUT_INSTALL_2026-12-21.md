# REM-002.5: build output sets install, restart and read (2026-12-21)

Closes the two host-side gaps in `REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md`.

## Multiple article packs from a real build job

A build job and `wiki-pack build` finish with `build_output::complete`, which uses the converter's default of 5,000 articles to a pack. One build selects at most `MAX_DUMP_PACK_ARTICLES` (500) articles, so a job's own set always has one article pack (asserted in `the_build_job_and_the_cli_build_byte_identical_sets_that_install_the_same`). No production configuration of a build job yields several.

The converter's pack size is a public setting (`ConvertOptions::articles_per_pack`, exposed as `wiki-pack convert-v2 --per-pack`), and a series-input job exists to hand its verified built pack to that conversion. The new test uses that route; no production code was changed for it.

`crates/wiki-ffi/tests/build_output_install.rs`:

| Test | What it shows |
| --- | --- |
| `a_build_jobs_pack_converted_into_several_article_packs_installs_and_reads_offline` | `BuildJob::run` (series-input job) over the parity dump; its kept pack converts at 2 articles to a pack with the build's own names into several article packs and an image volume; all install through `OfflineLibrary` (volume first); each of the 8 articles is found by title and by body word and opens; Hypotenuse shows its 3 images; after a restart (new `OfflineLibrary` on the same folder) the pack count and every page are unchanged. Runs in about 1.5 s |

## Desktop app level

The Tauri commands take a Wry `AppHandle`, which a test cannot build, so their bodies are now small functions over an `OfflineLibrary` that the commands call (`review_set`, `install_reviewed`, `search_installed`, `display_page` in `desktop/src-tauri/src/offline_packs.rs`). Behaviour is unchanged.

| Test | What it shows |
| --- | --- |
| `a_multi_pack_build_set_reviews_installs_restarts_and_reads` | a build's set (5 articles in 3 article packs, no images, as `complete_with` produces) given in reverse order is reviewed (nothing installed), installed in the reviewed order, searched by title and body and rendered; reviewing again reports every pack as already installed; after a restart the same packs and pages are read |
| `a_damaged_pack_in_the_set_stops_the_install_and_names_it` | a byte flipped after review: the install names the file and how many packs before it were installed, and the damaged pack is not offered; a non-pack file and a relative path are refused at review |

The tests keep their folders under `TMPDIR` and remove them.

## Android folder import of a build set (A54, 2026-12-21)

The cs-24 build set from REM-013.4 was used: `enwiki-cs-24-01.wpack` (1,830,609 bytes, SHA-256 `b77044b3…`) and `enwiki-cs-24-images-01.wpack` (5,719,554 bytes, `61213c7e…`). It was copied to `Download/fl-build-cs24` on the phone's SD card and imported into the `.remtest` debug app (built from `8df30645`) with Settings › Wikipedia & Offline Data › **Import a folder of packs**.

- **Picker:** on this phone the system folder picker lists nothing under internal storage (even its top level shows "No items"), so the set went on the SD card, as the earlier series imports did (MOBPACK-002).
- **Install:** after the picker's ALLOW, the app asked "Install 2 packs?" once and then reported "Installed 2 packs. Their articles are now in offline search."
- **After a restart** (`force-stop`, relaunch), with Work offline on:
  - search for "KeePassDX" listed it "In enwiki-cs-24-01";
  - the article opened at revision 1359376000 ("offline copy");
  - "AI data center" showed its "Private investment in generative AI" chart from the image volume.
- **Defect seen:** the infobox's "Edit this at Wikidata" link renders as a broken image on a white box. Editing links have no use offline; to be fixed separately.

## Still open

- A set with several article packs still cannot come from one build job; that waits on any future change to the 500-article build limit.
