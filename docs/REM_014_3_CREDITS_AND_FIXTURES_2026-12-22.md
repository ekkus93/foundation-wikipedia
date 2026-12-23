# REM-014.3: PNG-in-SVG credit and real-content fixtures (2026-12-22)

No TODO box is ticked by this document.

## Done

**PNG inside an SVG.** Followed past the build. No place was found that loses the credit: creator, licence, source and the "taken unchanged from the vector file" note survive conversion to pack format v2, install, the pack's credits list, a save from the pack, the move of an old-layout save, and a save from Wikipedia. No product fix was needed; tests now cover it.

**Real fixtures** (`fixtures/wikimedia/enwiki/rem014/`, `fixtures/wikimedia/commonswiki/rem014/`), each with a provenance sidecar, renderings at 330 px:

| Article | Page ID | Revision | Covers | Images and licences |
| --- | --- | --- | --- | --- |
| Desert rose (crystal) | 747152 | 1379256100 | photos | 3 photos: CC BY-SA 4.0, 3.0, 3.0 |
| Pin-pallet escapement | 1770454 | 1377489714 | 2.4 MB animated GIF, packed as a still | GIF CC BY-SA 4.0; photo CC BY 2.5 |
| Château d'Anjony | 16289551 | 1368694498 | interactive map drawn by the builder | photo CC BY-SA 2.5; map from Natural Earth and article data |
| Kepler triangle | 13938136 | 1381517266 | 27 formulas, many footnotes | 3 SVG (public domain, public domain, CC0); PNG CC BY-SA 3.0 |

The map is drawn over a small synthetic base map: the Natural Earth data is too large to commit. `NaturalEarth::from_unpinned_layers` was added for this; a pack build still uses `load`, which checks the pins.

## Tests

| Where | What it checks |
| --- | --- |
| `crates/wiki-ffi/tests/real_visuals.rs` | Each article: build, finish (v2 conversion), install, read, pack credits list, save from the pack, remove the packs, move an old-layout save. Article HTML, formulas, captions, footnotes, images byte for byte and every credit are unchanged. A fifth test swaps one Kepler diagram for a synthetic PNG-wrapping SVG. |
| `crates/wiki-ffi/src/saved_offline.rs` `a_save_from_wikipedia_credits_a_png_taken_out_of_an_svg` | The same credit on a save from Wikipedia. |

No defect was found on the real content.

## Commits and state

Test commit `d9366dfa002c6cca08576ac8f4d31b475b9b42b1` (`test(rem-014)`), pushed to `master` with this document. Before the push, on the rebased code (only docs landed on `master` after it): fmt, clippy, workspace tests, script tests (in a venv with their requirements) and fixture provenance passed locally. Nothing is committed but unpushed.

## Remaining

- Exact-head CI for these commits.
- Record the CI result here and update the status section of `REM_014_3_VISUALS_EVIDENCE_2026-12-20.md`.
- Android image zoom is still tested only on CI's emulator.
- Not looked at by eye in either app.
- Fixture fetching is finished; no download is in progress.

## CI (2026-12-23)

Exact head `ab892df9f54ee2807630a7a762e4de7e8235cabb` (test `d9366dfa`, this doc). These passed on the first attempt:
- Rust workspace 51204682033;
- Pack inputs on Windows and macOS 51204682007;
- Platform shells 51204682091;
- Android Rust ABI qualification 51204682222;
- Android record codec probe 51204682253.

Android FFI bridge 51204682113 failed its first attempt on 2 of 94 emulator tests, neither touched by these commits, which change only Rust tests and fixtures:
- `PackSaveUiTest.aPackArticleIsSavedWithWorkOfflineOn`;
- `ReaderRestoreUiTest.recreationKeepsTheOpenChatAndItsQuestion`, which also failed once on `97d3c6de`.

A rerun of the failed job passed. Both tests now describe the screen when they time out (`57d045a5`, CI 4/4), so their next failure shows its cause.
