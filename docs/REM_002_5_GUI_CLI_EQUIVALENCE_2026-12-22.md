# REM-002.5: GUI-service and CLI sets install and read in both apps (2026-12-22)

Follows `REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md` and `REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21.md`. Host evidence only. No box is ticked here.

Commits: tests `fd1f9ae4`, fix `5a3922e2`.

## Defect found and fixed

On the desktop, a set with a damaged image volume installed **nothing**. The review reads headers only, volumes install first, and `install_offline_packs` stopped at the first pack that failed, so the intact article packs were never tried. Android's folder import carries on past a failed file.

The regression (`a_set_with_a_damaged_volume_installs_its_articles_and_refuses_the_volume`) listed 0 packs instead of 3 before the fix. Now a refused pack does not stop the others, the error names it and counts what was installed, and Settings refreshes its pack list after a failed install too.

## Case map

Desktop journey tests are in `desktop/src-tauri/src/pack_set_journey_tests.rs`. They invoke the Tauri commands by name over IPC with the UI's arguments, on Tauri's mock runtime, with a temporary app data directory: `builder_job_packs`, `review_offline_packs`, `install_offline_packs`, `list_offline_packs`, `search_offline_packs`, `open_offline_page`. To allow this, those commands (and the helpers they call) became generic over the Tauri runtime.

`ffi` is `crates/wiki-ffi/tests/build_output_install.rs`.

| Case | Test | Commit |
| --- | --- | --- |
| GUI job and CLI sets are byte-identical with the same report | builder `the_cli_and_the_app_build_the_same_verified_pack`; ffi `the_build_job_and_the_cli_build_byte_identical_sets_that_install_the_same` | earlier (`325513b0` and after) |
| The same with several article packs, including the scratch-install `installed_bytes` | ffi `several_article_packs_are_byte_identical_from_the_job_and_cli_paths` | `fd1f9ae4` |
| Desktop: a finished job's set, from Pack Builder and from an export; restart; search and read | desktop `a_finished_jobs_set_installs_from_the_builder_and_from_an_export` | `fd1f9ae4` |
| Desktop: several article packs and a volume, as a folder; restart; custom trust, volume present | desktop `a_folder_of_several_article_packs_installs_restarts_and_reads` | `fd1f9ae4` |
| Desktop: volume missing | desktop `a_set_missing_its_volume_installs_its_articles_and_says_so` | `fd1f9ae4` |
| Desktop: volume damaged | desktop `a_set_with_a_damaged_volume_installs_its_articles_and_refuses_the_volume` | `fd1f9ae4`, fixed by `5a3922e2` |
| Desktop: unfinished or failed job offers nothing | desktop `a_job_that_did_not_finish_offers_nothing_to_install` | `fd1f9ae4` |
| Android's exported calls (`pack_is_installed`, `install_pack_file`): whole set, re-import, restart, damaged volume, repair | ffi `androids_folder_import_calls_install_a_multi_pack_set_and_refuse_a_damaged_volume` | `fd1f9ae4` |
| Android device: folder import of a single-article-pack build set | A54, `REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21.md` | |

## Limits of this evidence

- A build job holds at most 500 articles and finishes at 5,000 to a pack, so its own set has one article pack. The several-pack sets here are a real job's kept (series-input) pack finished with `complete_with` at two articles to a pack.
- The "CLI" side of the equivalence tests runs the library calls `wiki-pack build` makes, not the binary, which fetches over the network.
- The native folder and file dialogs are not driven: the tests call the folder listing the picker returns and the workspace export the Export command makes. The webview UI is not exercised.
- Kotlin's folder import is represented by the exported calls it makes, not run on a host.

## Checks

Linux. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` (1840 passed) passed. Desktop: `npm run lint`, `npm run build` (254 Node tests) and `cargo +1.90.0 test --locked` (88 passed). Fixture provenance verified. Python tests: 686 run, with the known local failures (3) and errors (26, `jsonschema` not installed). CI had not run when this was written; the mock-runtime tests have not run on Windows or macOS before.

## A54: a multi-pack set (2026-12-22)

Test app `.remtest` (debug build of `2a503810`) on the owner's SM-A546E, Android 17, with Work offline on. The real app was not touched.

- **Set:** a real kept build pack from the build card (`enwiki-chemistry-71`, 18.2 MB) converted with `wiki-pack convert-v2 --per-pack 20` (the route a several-pack set takes, see Limits) into 22 article packs (8 to 25 articles each) and one image volume of 11.8 MB, plus `registry.json`: 24 files, 17 MB. Not signed.
- **Import:** copied to `Download/foundation-import-rem0025`; Settings › Wikipedia & Offline Data › Import a folder of packs, the system picker's "Use this folder" and "Allow", then "Install 23 packs?" › Install. Result: "Installed 23 packs. Their articles are now in offline search."
- **After a force-stop and restart:** the pack list shows `enwiki-chemistry-01` to `-22` and `enwiki-images-chemistry-01`, each Custom with integrity verified; `-01` (14 articles) and `-22` (21 articles) both say "Text and images installed."
- **Search and read:** a Packs search for "reaction" found articles from `enwiki-chemistry-05`, `-07`, `-11`, `-13`, `-16` and `-18`. *Potassium hexachloroosmate* (from `-05`) opened as "Revision 1380057466 · offline copy" with its infobox photo shown from the image volume.

## Still open

- Nothing for REM-002.5. The webview UI and native dialogs are driven only on the phone, not in tests (see Limits).

## CI and two Windows fixes

- Exact head `134c77c6`: Rust workspace, Android FFI bridge, Android Rust ABI, Platform shells, Pack inputs on Windows and macOS and Desktop launch smoke passed. **Desktop Windows and macOS failed on Windows** (51069740331): the desktop test binary would not start (`STATUS_ENTRYPOINT_NOT_FOUND`). The Common Controls v6 manifest that Tauri needs was embedded only in the app binary, and the mock-runtime tests are the first to need it in a test binary.
- `b46449ef` embeds that manifest (tauri-build's own, now `desktop/src-tauri/windows-app-manifest.xml`) through the linker into every Windows binary. On Windows the tests then started: 86 of 87 passed (51075275207). The failure was `a_finished_jobs_set_installs_from_the_builder_and_from_an_export`: `Workspace::export_job` synced the finished folder with `File::open(folder)`, which Windows always refuses ("Access is denied"). **Exporting a build to a folder had never worked on Windows.**
- `55d4dcf8` makes export use the builder's existing `sync_dir`, which skips the folder sync on Windows. Exact head `55d4dcf8`: Rust workspace 51079430099, Android FFI bridge 51079430401, Platform shells 51079430024, Pack inputs on Windows and macOS 51079430057 passed; Desktop Windows and macOS was started by hand on the same head because its path filter does not include `crates/` (51084471952): Windows 87 passed, macOS 88 passed, both packages built.
