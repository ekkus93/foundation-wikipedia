# REM-001 — Saved images survive old-pack cleanup (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-001 / F01 / UX-004, STORE-002, UPD-004, ARCH-001. Requirement [R-001](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-001).

**Exact tested code SHA:** `89981128ea2390825bf61a7a720646ba8cef4cae`. The fix landed in four commits: `b6fcf478` (the fix), `8c86dff7` (regenerated Kotlin bindings for the changed doc comments), `dc5c4167` (a running save's staging is never residue) and `89981128` (the emptied `snapshots/` folder is removed too). This document changes no code.

## Baseline failure and corrected behavior

`OfflineLibrary::remove_legacy_packs` deleted the whole `snapshots`, `staging`, `media`, `shared-images`, `current`, orphan, `verified` and `downloads` entries of the data directory. Saving an article one at a time (UX-004) uses `staging/`, creates an empty `snapshots/` and keeps its image bytes in `shared-images/` (or the legacy flat `media/`). So:

- `has_legacy_packs` reported a saved-only library as holding old packs (it looked for those names).
- Removing old packs deleted every saved article's images; the next read of a saved image failed with `VerificationFailed`.
- An unreadable saved image index did not stop the deletion.
- The desktop Storage page counted saved articles' images and working folders as "Packs in the old format".

Run against the baseline code, the new regressions failed as follows (`cargo test -p wiki-ffi --lib -- old_packs ownership`):

| Test | Baseline outcome |
| --- | --- |
| `removing_old_packs_keeps_a_saved_only_librarys_images` | panicked: `assertion failed: !library.has_legacy_packs()` |
| `removing_old_packs_frees_only_what_no_saved_article_uses` | panicked reading a saved image after cleanup: `Err(VerificationFailed)` |
| `unreadable_saved_ownership_stops_removal_until_it_is_readable` | panicked: `assertion failed: library.remove_legacy_packs().is_err()` (cleanup deleted everything) |

Corrected behavior, in the new shared module `wiki_store::legacy_store`, used by both apps through `OfflineLibrary`:

- **Detection** (`legacy_store_present`) looks only at what the old store alone wrote — `current`, the orphan pointers, `verified`, `downloads` — or a non-empty `snapshots/`, or an unfinished removal's mark. The empty folders saving creates are not old packs.
- **Removal** (`remove_legacy_store`) holds the library's exclusive media lease (the lock a save takes to share and publish images) for its whole run. It writes a removal mark in `staging/`, deletes the old-only entries and each snapshot, deletes old-installer staging residue (`install-*`, `remove-*`, `.wpack-spool-*`) but never an entry with a save prefix (`SAVE_STAGING_PREFIXES`: `install-saved-`, `install-download-`, `remove-saved-`, now shared constants used by the save code), then frees images through the existing ownership-checked collection. That collection keeps every image a saved article's `media/index.json` lists and fails, deleting no image, if any index cannot be read. Empty shared-image, legacy media and snapshots folders are removed; the mark is removed last.
- **Size** (`legacy_store_bytes`) counts only what removal frees: zero for a library with no old packs; shared images a saved article lists are not counted; if a saved index cannot be read, no shared image is counted.
- Desktop Storage uses `legacy_store_bytes`. Both apps' confirmation text now says saved articles and their images are kept.

## Tests and environment

New public-API tests in `crates/wiki-ffi/src/saved_offline.rs`, each through `OfflineLibrary` calls both apps use (`save_article_offline_with` against the local fake Wikipedia server, `has_legacy_packs`, `remove_legacy_packs`, `open_page`, `read_image`, reopen with `OfflineLibrary::new`):

| Test | What it shows |
| --- | --- |
| `removing_old_packs_keeps_a_saved_only_librarys_images` | REM-001.1: saved-only library not reported; zero old bytes; cleanup then reopen reads identical image bytes |
| `removing_old_packs_frees_only_what_no_saved_article_uses` | mixed library: an old snapshot lists one image the save shares and one of its own; the byte count is exactly the old index, old-only image and pointer; cleanup frees the old-only image and removes `snapshots/`, `current`, `verified`; the shared image and all saved bytes survive restart |
| `unreadable_saved_ownership_stops_removal_until_it_is_readable` | a corrupt saved index makes cleanup fail with every saved image still on disk and old packs still offered; once readable, the retry finishes |
| `a_removal_stopped_partway_is_offered_again_and_finishes` | the state a kill leaves after deleting the snapshots but before freeing images: reopened, it is still offered, and the retry frees the old image without touching saved bytes |
| `removing_old_packs_leaves_a_running_saves_staging_alone` | deterministic: a save's staged article, downloads and retired copy survive cleanup; old installer residue does not |
| `a_save_while_old_packs_are_removed_keeps_its_images` | a save on another thread while cleanup runs in a loop; the saved images read back identically after restart |

The concurrent-save test exposed a defect in the first fix (`b6fcf478`): its residue rule took the save flow's `install-download-*` folder for old residue and deleted it mid-save (`VerificationFailed` on the saving thread). `dc5c4167` fixed it with the shared prefixes and the deterministic test above; the concurrent test then passed in eight consecutive runs.

The Android instrumented test `LegacyPacksTest.oldFormatPacksAreListedAndRemovedOnRequest` (old snapshot, shared-images, pointer and a saved folder; install a current pack; remove old packs) failed on `8c86dff7` and `dc5c4167` because the emptied `snapshots/` remained; `89981128` removes it when empty.

Local checks at `89981128` (Debian 13, x86_64, `umask 022`, `CARGO_INCREMENTAL=0`): `cargo fmt --all -- --check` passed; `cargo clippy --workspace --all-targets --locked -- -D warnings` passed; `cargo test --workspace --locked` passed (no failing test result); `python3 -m unittest discover -s scripts` at the documented local baseline (3 failures, 26 errors, from the local environment, unchanged); `python3 scripts/verify_fixture_provenance.py` passed. At `dc5c4167`, desktop `cargo +1.90.0 test --locked` (68 passed), `npm run lint` and `npm test` (168 passed) also passed locally.

## Exact-head CI (`89981128ea2390825bf61a7a720646ba8cef4cae`)

All succeeded:

- [Rust workspace 49388158881](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388158881)
- [Platform shells 49388159052](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388159052)
- [Android FFI bridge 49388158813](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388158813) (includes `LegacyPacksTest` on the API 35 emulator)
- [Android Rust ABI qualification 49388158998](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388158998)
- [Android record codec probe 49388158915](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388158915)
- [Pack inputs on Windows and macOS 49388158704](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49388158704)

Earlier heads, for the record: at `8c86dff7` Rust workspace, Platform shells and Android install smoke succeeded and [Android FFI bridge 49382911651](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49382911651) failed (`LegacyPacksTest`: `AssertionError: snapshots`).

**Artifact/source/definition/model digests:** not applicable; synthetic local data and the in-test fake server only.

**Device / OS / storage:** host tests on Linux; Android instrumented test on CI's API 35 x86_64 emulator. Not run on the A54 (in use by another session).

## Follow-up: REM-001.3 and REM-001.4 (`5cd48f44aa73e131f468673c729efeee1afd9724`)

Test-only commit; the implementation bytes are those tested above. New and extended tests in `crates/wiki-ffi/src/saved_offline.rs`:

| Test | What it shows |
| --- | --- |
| `removing_old_packs_keeps_images_several_saved_articles_share` | two saved articles sharing every image, and an old pack sharing one: cleanup frees only the old pack's own image; removing one save afterwards keeps every image the other lists, read back identically after restart |
| `removing_a_saved_article_while_old_packs_are_removed_keeps_the_others` | a saved-article removal on another thread while cleanup runs in a loop: both succeed, the removed save is gone and the other's images read back identically after restart |
| `removing_old_packs_frees_only_what_no_saved_article_uses` (extended) | the saved article's attribution HTML is unchanged after cleanup and restart, it is still listed, and a bookmark and visit recorded through `ReaderState` in the same data directory survive |

Both concurrent tests passed in six consecutive repeated runs. Concurrency with legacy-media migration needs no product test: `migrate_legacy_media` has no caller in either app (only its own unit tests), and it takes the same exclusive media lease.

Exact-head CI at `5cd48f44aa73e131f468673c729efeee1afd9724`, all succeeded: [Rust workspace 49392725898](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49392725898), [Platform shells 49392725699](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49392725699), [Android FFI bridge 49392725669](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49392725669), [Android Rust ABI qualification 49392725844](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49392725844), [Pack inputs on Windows and macOS 49392725798](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49392725798). Local checks as above passed at this SHA.

## Limitations

- A real process kill during cleanup is represented by the on-disk state it leaves, not by killing a process (REM-009 owns process-death injection).
- Not run on the A54 (in use by another session); Android coverage is CI's API 35 emulator.
- This is the immediate protective fix; saved-article migration to the v2 store is REM-008.

**Canonical spec/TODO reconciliation:** none. UX-004, STORE-002, UPD-004 and ARCH-001 keep their states. REM-001.1–.4 are qualified; the REM-001 parent is left for the owner.
