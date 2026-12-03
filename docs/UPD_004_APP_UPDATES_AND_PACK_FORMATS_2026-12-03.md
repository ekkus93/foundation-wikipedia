# UPD-004 — app updates keep content; other pack formats are named (2026-12-03)

Code: `872c16bb`.

## How binary and content updates are separated

- **Where content lives:** packs live in the library folder, on internal storage or the chosen card (MOBPACK-004). User state lives in its own SQLite database (`no_backup/chat-history/chat-history.sqlite` on Android). An app update replaces only the app binary; neither is touched by it.
- **Opening after an update:** the new app opens what is there. The library reclaims only interrupted-install residue, every pack is fully verified again when opened, and user state migrates in place (`user_state` schema 5, with tests that migrate v1 forward without losing state and refuse a newer schema rather than downgrade it).
- **Derived data is rebuilt locally:** a search index the new app cannot use is rebuilt from the pack's own verified articles (STORE-004), with no network. An app update never downloads a pack again. Content changes only through a pack update (UPD-002) or a rebuild (UPD-003), each the user's choice.

## Packs of another format version (new)

Before this, a pack in a format this app does not read was refused as "This pack failed verification: it is damaged or was modified" — wrong, and alarming. Now each place that carries a format version tells the two apart:

- **Container** (`wiki_pack_format::container`):
  - A `FWPACKnn` framing other than `FWPACK01`, a transcript prefix `…/manifest-identity/v<N>` other than v2, or a version field other than 2 gives `ContainerError::UnsupportedFormat { newer }`.
  - A prefix that is not a version stays `InvalidTranscript`, and any other bad header stays `InvalidHeader`.
- **Installer** (`wiki_store::pack_install`):
  - An index (catalog or FTS5) of another schema gives `PackInstallError::UnsupportedFormat { newer }`.
  - `PackInstallError::format_mismatch()` also recognises article records of a newer codec version.
- **Installed snapshots:**
  - The installer record (`manifest.json`) names the format version and index schemas the pack was installed with. A snapshot recorded in a format this app does not read is listed with `format_mismatch`, and verified opening refuses it before reading anything.
  - Such a snapshot is never shown as damaged and can still be removed. This covers a pack installed by a later app after the app was rolled back, and a future app that drops an old format.
- **Apps:** `LibraryError::NeedsNewerApp` and `LibraryError::FormatNoLongerSupported`, and `InstalledSnapshot.format` (`Current`, `NeedsNewerApp`, `NoLongerSupported`). Android and the desktop say:
  - On import: "This pack was made for a newer version of Foundation Library. Update the app to use it. Nothing was changed." or "This pack uses an older format this version of Foundation Library no longer reads. Install a current copy of it. Nothing was changed."
  - In the installed list: "Made for a newer version of Foundation Library: update the app to read it, or remove it." with no Activate button; Remove stays.

## The owner's Galaxy A54: a real app update

- **Before:**
  - The installed app dated from 2026-12-03 03:02. Its library is on the card: five packs, the active one `simplewiki-sample-images`, 139 files.
  - The fingerprint (inode, size and time of every file under `snapshots`, `media` and `chat-models`) had MD5 `fb7cfae7…`.
  - User state: schema 5, one bookmark (enwiki page 2, revision 7002), two settings.
- **Update:** `adb install -r` of the APK built from this commit, with the dot-product native library rebuilt. That replaces the app and keeps its data, as an update from a store does.
- **After:**
  - The app started on the same active pack. The library fingerprint was **identical** (`fb7cfae7…`, 139 files): nothing was rewritten, moved or downloaded again.
  - A search for Moon listed Moon, Tide, Gravity, Water and Albert Einstein, as before. Moon opened as "Revision 10950172 · offline copy".
  - User state was unchanged: schema 5, the same bookmark, the same settings.
- **Another format on the device:**
  - The installer record of one test pack (`simplewiki-noble-gases`, imported for UPD-003) was set to format version 3, as a later app would write it.
  - Settings › Wikipedia & Offline Data then listed it with "Made for a newer version of Foundation Library: update the app to read it, or remove it.", with no Activate button and with Remove. The other packs were listed as before.
  - The record was then restored.

## Tests

- `an_app_update_keeps_packs_and_state_and_names_other_formats` (`wiki-ffi`, simulated update): one library instance and its user state are reopened by a fresh one, with the search index removed as if the update changed its format.
  - Kept: the active pack, search (index rebuilt locally), the verified official catalog and the bookmark.
  - A kept earlier pack marked as a later format is listed as `NeedsNewerApp`, not damaged. Activating it is refused with `NeedsNewerApp`, the working pack stays active, and it can be removed.
  - The active pack marked as an old format makes the next start report `FormatNoLongerSupported`.
- `other_format_versions_are_told_apart_from_damage` (`wiki-pack-format`): framing `FWPACK02`/`FWPACK00`, transcript prefixes v3 and v12 (a longer prefix), with and without a byte budget; a non-version prefix and a non-digit framing stay damage.
- `installer_records_of_other_formats_are_named_newer_or_older` (`wiki-store`): format version and catalog/FTS5 schemas higher and lower, an unknown index role, and a record without a version (left to verification).
- `hostile_packs` (`wiki-ffi`): the version cases now expect the new outcomes. Versions 0 and 1 → `FormatNoLongerSupported`; version 3, `u32::MAX`, the v3 prefix, `FWPACK02` and a catalog schema of 99 → `NeedsNewerApp`. Every other attack still gives `VerificationFailed` and leaves nothing behind.
- Android `anotherFormatVersionIsNamedAndNeverCalledDamage`; desktop `official_failures_say_what_was_kept` extended so the new messages never say "damaged".

**Totals:** 1,490 Rust workspace tests and 102 `wiki-ai` tests pass; clippy and formatting are clean; fixture provenance is verified. The desktop's 68 Rust and 157 frontend tests pass. Android unit tests, lint and both APK builds pass.

## CI

`872c16bb`: [Rust workspace 47183198683](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198683), [Platform shells 47183198446](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198446), [Android FFI bridge 47183198536](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198536), [Android Rust ABI qualification 47183198492](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198492), [Android install smoke 47183198671](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198671), [Android record codec probe 47183198547](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198547), [Pack inputs on Windows and macOS 47183198572](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198572), [Desktop Windows and macOS 47183198804](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198804), [Desktop launch smoke 47183198904](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47183198904) passed.

## Not yet

- **No pack format has been retired yet.** "Gracefully migrates" therefore has nothing to migrate today: v1 packs never shipped (ADR 0007), and records with an older codec minor version are already rewritten on read (MOD-003). When a later format arrives, its app can read or migrate v2 packs, or decline them clearly through this path.
- **The desktop app update** was not run as a separate binary: it uses the same Rust library calls as the simulated update test.
