# UPD-002 — whole-pack updates, kept earlier version and rollback (2026-12-03)

Code: `bdce6ab0` (core and Android) and `7297b6cd` (desktop).

Before this, the signed catalog, resumable verified downloads and the installer existed (MOBPACK-001), but nothing linked a newer pack to an installed one: a new snapshot of a pack was just another pack.

## How an update is recognised

- **Catalog format:** a catalog pack may now list `replaces`, the IDs of earlier official packs it supersedes (`wiki_pack_format::publisher_catalog`).
  - The field is omitted when empty, so catalogs published before it keep their exact form and still verify. The published test catalog (sequence 1) is unchanged.
  - Validation refuses a pack naming itself, a duplicate, an unsafe ID or more than 16 IDs.
  - `wiki-pack catalog-entry … --replaces <earlier-pack-id>` (repeatable) writes it.
- **Which packs are offered as updates** (`official_packs::available_updates`): a catalog pack that is not installed and names an installed pack in `replaces`, provided the installed pack:
  - still shows as Verified publisher under the pinned keys (custom and damaged packs are never updated);
  - is for the same project;
  - has an older snapshot.
  - Where several packs replace one installed pack, the newest is offered.
- **Real size and trust:** the offer carries the catalog's exact byte size, and the free-space figure counts the download plus the installed copy, because the earlier version stays. The trust shown is "Not yet checked" until the pack's signature and every byte verify; the review dialog then shows Verified publisher.

## Installing an update

- **Download** (`official_packs::download_update`): only an offered (installed, update) pair is accepted. The update uses the existing path: resumable download, signature check against the catalog transcript, staging, full verification and the user's review, then installation as a new snapshot beside the earlier one.
- **Switch** (`OfflineLibrary::update_official_pack`): only if the earlier version was the active pack does the app switch to the new one. It opens it verified, then replaces the active-pack pointer atomically. If that fails, the earlier version is still active and the unusable new copy is removed.
- **Kept, not replaced:** the earlier version stays installed. The user can switch back (activate it) or remove it in the installed packs list. Nothing is deleted by an update.

## Update checks and connectivity (Android)

- **Setting:** Settings › Wikipedia & Offline Data › Official packs adds "Check for pack updates automatically": Off (default), Daily or Weekly.
- **The automatic check** (`runAutomaticUpdateCheck`, at app start):
  - It runs only when the interval has passed and the existing download policy allows a request without asking: the GitHub notice accepted, Offline mode off, a network, and not mobile data unless allowed.
  - It refreshes only the signed pack list. It never downloads or installs a pack; if updates are found it shows a short notice pointing to Settings.
  - An attempt counts even if it fails, so a bad network is not retried at every start. A clock moved backwards does not stop checks for good.
- **Manual "Check for official packs"** reports when updates are available.
- **The update card** says which installed pack it updates and that the earlier version is kept. The button reads Update, or Resume download after an interruption.
- **Privacy & Network** now mentions the optional automatic check.

## Desktop

- **Same library:** the desktop's official packs view (Pack Builder › Official packs) uses the same library object. Its catalog now marks a pack that updates an installed one ("Update for your installed pack …; … is kept until you remove it"), and the button reads Update.
- **Installing:** `builder_update_official` runs the same verified update and switch, and reports whether it switched and which earlier version was kept.
- **Checking:** the desktop checks the catalog only when the user chooses "Check for official packs"; it has no automatic check.
- **Test:** the frontend test `an official update names the installed pack it replaces and keeps it (UPD-002)`.

## Forced failures leave the last working version usable

`a_failed_update_leaves_the_working_version_active_and_installed` (`crates/wiki-ffi/src/official_packs.rs`) starts from "science" installed and active, with "science-20261201" offered as its update. After each failure it checks that only "science" is installed, that it is still active, and that it still opens verified.

| Forced failure | Result |
| --- | --- |
| Network: the connection drops after 100 bytes | download error; the partial download is kept for resuming |
| Checksum: one flipped byte in the new pack | installation refused; the bad download is deleted |
| Disk: the library's staging folder cannot be written | installation refused |
| The user declines the review | nothing installed |

The test then installs the update successfully. Both versions are installed and the earlier one is still active, since that test switches nothing.

Other tests:
- `a_newer_pack_that_replaces_an_installed_one_is_offered_and_installed_beside_it`: the offer, refusal of pairs that are not offered, the Verified publisher review, both versions kept, and no offer once installed.
- `only_verified_same_project_older_packs_are_updated`: older, same-day, other-project and unrelated packs are not offered; of two updates the newest is; nothing is offered when the publisher key is no longer trusted.
- `an_update_of_the_active_pack_switches_to_it_and_keeps_the_previous_version` (`crates/wiki-ffi/src/android.rs`):
  - through the app's library object: a declined update leaves search working on the old pack;
  - an accepted one switches, search works on the new one, both are listed with only the new one active;
  - activating the old one rolls back.
- `replaced_packs_are_listed_only_when_present` and new invalid-document cases (catalog format); the CLI's `--replaces` in `signing_cli`.
- Android unit tests: `automaticUpdateChecksAreOffUntilChosenAndFollowTheDownloadPolicy`, `anUpdateMessageSaysThePreviousVersionIsKept`.

**Totals:** 1,482 Rust workspace tests (plus 102 `wiki-ai`) pass; clippy and formatting are clean; fixture provenance is verified. Android unit tests, lint and the instrumented-test build pass; the desktop's 68 Rust and 156 frontend tests pass.

## CI

- `bdce6ab0`: [Rust workspace 47168174242](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174242), [Platform shells 47168174358](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174358), [Android FFI bridge 47168174145](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174145) (`OK (70 tests)`), [Android Rust ABI qualification 47168174250](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174250), [Android install smoke 47168174225](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174225), [Android record codec probe 47168174522](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174522) and [Pack inputs on Windows and macOS 47168174399](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47168174399) passed.
- `7297b6cd`: [Rust workspace 47170709197](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47170709197), [Platform shells 47170709054](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47170709054), [Desktop Windows and macOS 47170709047](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47170709047) and [Desktop launch smoke 47170709049](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47170709049) passed.

## Not yet

- **No real update over the network yet.** The app trusts only the pinned GitHub catalog, and publishing a catalog that offers an update means a new release (catalog sequence 2), which waits for the owner's approval (UPD-001). The update path was exercised against a local TLS server standing in for GitHub, with real signed packs and catalogs.
- **Desktop automatic checks:** none; the desktop checks only when asked. Custom packs are rebuilt with UPD-003.
- **Automatic removal of the earlier version:** none, by design. The user removes it when satisfied.
