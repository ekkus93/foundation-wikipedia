# MOBPACK-002 — images shared between packs, removed safely (2026-11-28)

Code: `a3fb8e8f`. Covers "Deduplicate with existing pack and remove safely" and "shared media remains after another pack removed".

## Design

- **One copy per image.** Installed image bytes live once, named by SHA-256, in the library's `media/` directory (`wiki_store::shared_media`). Each snapshot keeps only its verified `media/index.json`. An installing pack whose image is already there, with the same verified bytes, drops its staged copy; a damaged shared copy is replaced by the verified one.
- **Who uses an image is read, not counted.** Removal collects only images that no remaining snapshot's media index lists. No separate reference count exists, so no crash can leave one wrong. The worst a crash can leave is an image no pack lists. That costs only space, and the next collection (at removal or at startup in `reclaim_abandoned_staging`) deletes it.
- **Fail closed.** If any installed snapshot's media index cannot be read or parsed, nothing is collected.
- **Locking.** Moving images in, and collecting, both hold the library's exclusive media lease (the existing STORE-002 `MediaLeaseCoordinator`: an SQLite lock in `.media-lease.sqlite`, released by the OS if the process dies). The installer holds it from the first move until the snapshot listing those images is published, so a collection never deletes an image an install is about to publish. Readers take no lease: an image a published snapshot lists is never collected, and every read rehashes the bytes.
- **Order on install:** verify everything → user confirms → take the lease → move images into `media/` and sync → publish the snapshot (rename) and sync → release. A failure before publishing rolls the staged tree back; images already moved are then unlisted and collected later.
- **Order on removal:** unchanged crash-safe rename into staging, sync, delete; then collect.
- **Older installs.** Packs installed before this change keep their own `media/` copies, and reads look there first. They are not migrated, so they do not share with later packs.
- **Not hard links.** These were tried first, but Android refuses `link()` in app storage (`ln: … Permission denied` on the A54).

## Tests

- `identical_images_are_stored_once_and_survive_removing_another_pack` (FFI): two packs share a PNG and each has its own SVG.
  - The shared directory holds three images, and the second install reports the PNG's bytes as not stored again.
  - No snapshot keeps its own copy.
  - Removing the first pack leaves the PNG and the second pack's SVG, and both read back verified.
  - Reinstalling the first pack and removing the second leaves exactly the first pack's two images.
- `shared_images_are_repaired_collected_and_never_collected_on_a_guess` (FFI):
  - A damaged shared PNG fails to read until the next pack carrying it repairs it.
  - Startup collection deletes an unlisted digest-named file and keeps a file that is not named by a digest.
  - With one pack's index unreadable, removing another pack succeeds but deletes nothing.
- `a_pack_image_installs_activates_and_reads_back_verified` now tampers with the shared copy, which must be refused.
- `RustOfflineLibraryTest.packImagesLiveInOneSharedDirectoryAndGoWithTheirLastPack` (instrumented), run in a scratch library in app storage:
  - The image fixture's two images land in the shared directory, and the snapshot keeps only `index.json`.
  - Both images read back.
  - Removing the pack, with the text pack active, empties the shared directory.
  - Passed on the Samsung Galaxy A54 (`OK (6 tests)` for the class). The lease and the moves therefore work in Android app storage.
- The existing hostile-pack suite and all workspace tests pass (1,454).

## Not covered

- Migrating packs installed before this change into the shared directory.
- Showing how much an install shares in the review dialog. `InstalledPack.shared_media_bytes` reports it after installing, but no UI uses it yet.
- Power loss during a move. The ordering argument is above, but no process-kill test was run for this path.

## CI

On `a3fb8e8f` all six workflows passed: [Rust workspace 46161741682](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741682), [Android FFI bridge 46161741685](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741685), [Android install smoke 46161741689](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741689), [Android Rust ABI qualification 46161741673](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741673), [Android record codec probe 46161741703](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741703), [Platform shells 46161741666](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46161741666). The Android FFI bridge ran `OK (49 tests)`, including the new instrumented test.
