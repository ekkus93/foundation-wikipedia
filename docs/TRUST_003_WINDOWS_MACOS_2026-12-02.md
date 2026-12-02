# TRUST-003 — pack inputs on Windows and macOS (2026-12-02)

The hostile-pack suite and the pack format and store tests had only ever run on Linux. A new workflow, `.github/workflows/pack-inputs-windows-macos.yml`, runs them on `windows-2022` (NTFS) and `macos-15` (APFS, case-insensitive). It runs:

- the `wiki-pack-format` and `wiki-store` library tests;
- the store's install, catalog and search integration tests;
- the 50 hostile-pack tests and the pack-image tests through the shared library.

It runs on changes to those crates, `Cargo.lock` or the workflow, with `--no-fail-fast`.

## What it found and what changed

**Real problems in the product:**

- **macOS: symlinked system folders refused.** Every pack, staging and library path check refused any symlink among a path's parent folders. On macOS `/tmp` and `/var` are root-owned symlinks to `/private/...`, so exports, staging and installs under them failed (`InvalidTree`, `UnsafePath`, 17 tests).
  - `wiki_pack_format::filesystem::untrusted_symlink` and `safe_ancestor_dir` now allow only a symlink owned by root that resolves to a directory; another user or a pack cannot create one. On Windows every symlink, junctions included, is still refused.
  - The ten ancestor checks in `wiki-pack-format` and `wiki-store` use these helpers (`a8ba9e05`).
- **Windows: directory flushes refused.** Flushing a directory to make renames durable opened it as a file, which Windows refuses ("Access is denied"). Staging and activation therefore failed on Windows.
- **Windows: file flushes refused.** Flushing a file through a read-only handle is also refused there.
  - `filesystem::sync_path` now skips directories on Windows (NTFS journals directory entries itself). It flushes files through a writable handle that never truncates, and skips a file Windows marks read-only, which was flushed when written.
  - The 18 directory and file flush call sites use it (`66b6957c`, `ac06e80f`, `d769bb5a`).
- **Windows: test vectors changed on checkout.** Git converted committed test vectors to CRLF, so the signature vectors no longer matched byte for byte. `.gitattributes` keeps `fixtures/**` exact (`66b6957c`).

**Test-only problems:**

- **Case-insensitive test setup:** one shard-alias test assumed a case-sensitive filesystem. On a case-insensitive one it now checks that a shard listed under two spellings is refused.
- **Cleanup while files are open:** eleven tests deleted their folder while still holding a database open, which Windows forbids. That cleanup is now best-effort (`b0d82d5c`, `26fb1ca0`).
- **Symlink planting:** two tests that plant symlinks run only on Unix; creating symlinks on Windows needs extra privileges (`eb0ab88f`).

Linux behaviour is unchanged: a symlink a user creates above a pack or library path is still refused, and every Linux test passes (1,570 workspace tests).

## CI

The final run is on `eb0ab88f`:

- [Pack inputs on Windows and macOS 46928699675](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928699675) passed on both systems.
- [Rust workspace 46928699685](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928699685), [Platform shells 46928700275](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928700275) and [Android Rust ABI 46928700002](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928700002) passed.
- [Android FFI bridge 46928700381](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928700381) passed with `OK (64 tests)`.

Earlier runs, `dc5b3979` through `26fb1ca0`, each failed on Windows or macOS and led to one of the fixes above. Two other failures in that series were CI noise:

- The Android FFI bridge flaked twice on `PackImagesUiTest`, the known CI-only black screen, and passed on rerun.
- The Android codec probe hit an emulator image download error once.

## Not yet

- **Concurrent writers:** a hostile process changing files while an install runs remains out of scope, as earlier qualifications state. The checks detect same-size and same-byte replacement but cannot defeat arbitrary swaps.
- **Desktop app on Windows and macOS:** these are library tests on the runners. Installing a pack in the desktop app on Windows and macOS was not done by hand.
