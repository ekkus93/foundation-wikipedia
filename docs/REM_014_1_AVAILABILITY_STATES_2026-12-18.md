# REM-014.1 — Separate availability states and named repair actions (2026-12-18)

**Requirement:** [R-014](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-014). REM-014.1 asks to separate installed-text, missing-volume, approved-omission and origin-trust states in shared status DTOs and both apps, and to provide named missing-dependency and repair actions.

**Design:** [survey and proposal](REM_014_1_AVAILABILITY_STATES_SURVEY_2026-12-18.md). **Owner decisions** 2–6 of [2026-12-18](OWNER_DECISIONS_2026-12-18.md).

**Status:** implemented, with CI on every commit; **box not ticked.** Neither app's screens have been looked at running, on the A54 or on a desktop. That run, and REM-014.4's tests of volumes arriving later on a device, are what is left.

## Commits

| Commit | Layer |
| --- | --- |
| `a10deefa` | Pack format, builder and store: each image's volume, each volume's state |
| `30b1550e` | Shared app layer (FFI): pack and article availability, repair actions, notes in article HTML; Kotlin bindings |
| `0ed6a022` | Official volume found by lineage so it can be downloaded alone |
| `8c85680f`, `94e61e6f` | Android screens |
| `10eba60e`, `5a044c7f` | Desktop screens |

## The four facts, kept apart

| Fact | Where it is | Never implied by |
| --- | --- | --- |
| Text installed | `LibraryPack.text_installed` (`condition == Ready`) | image or trust state |
| Images available | `LibraryPack.volumes` (one `VolumeDependency {lineage, status}` per named volume), `images_complete`; per article, `ArticlePage.unavailable_images` / `ReaderPage.unavailable_images` | text or trust state |
| Approved omission | `ArticlePage.omitted_images`. **Reserved** (decision 2): always empty until REM-014.2 names the accepted categories | missing volumes |
| Origin trust | `LibraryPack.trust` (`PackTrust`), unchanged | anything above |

`VolumeStatus` is one of `Present`, `NotInstalled`, `FileMissing`, `Damaged`, `FailedVerification` or `OtherSource`. It is computed in one place, `wiki_store::library::volume_dependencies`.
- `OtherSource` means only another authority's volume of that lineage is installed. It is shown as "present, but from another source; not used", not as not installed (decision 6).
- `missing_volumes` stays for one release, derived from the same statuses (decision 4).

## Which volume holds each image (decision 3)

Article packs may carry an optional object, `image-volumes.bin` (`wiki_pack_format::v2::image_volume_map`):
- **Format:** 34-byte entries, each an image SHA-256 then a big-endian `u16` index into the manifest's `image_volumes`, in strictly increasing digest order. It is bounded to 1,000,000 entries.
- **Who writes it:** `convert-v2` writes it from the conversion registry.
- **Install:** the store checks it against the pack's own volumes and records it (schema 6, table `image_volume_of`). A map naming a volume the pack lacks is refused, and nothing is left behind.
- **Older packs** have no map. A missing image then names the pack's only volume, or none when the pack names several.
- **Compatibility:** apps from before this change refuse article packs that carry the map. Update the app before installing newly converted packs.

## Missing images in articles

`Library::missing_images` reads only the index, never image bytes. An image counts as missing when no ready volume holds it and no save owns it. When an article opens, both apps' paths do the same thing:
- **Which paths:** the desktop's `open_page_for_display`, and Android's `open_reader_page`, `open_reader_title` and the cited reader page.
- **What happens:** each missing figure loses its source and shows a note in its place (`<span class="foundation-image-note foundation-image-unavailable">`), worded by the volume's state. For example: "Image not installed: it is in image volume enwiki/images/biology/02."
- **Saved copies:** a saved copy's images are its own, so nothing is marked.

## Repair actions (decision 5)

`LibraryPack.repair_actions` lists the actions, so the apps don't work them out themselves.
- **Official pack:** `DownloadOfficialVolume` is offered for every volume that is not present.
- **Always:** `ImportVolumeFile`, or `RestoreVolumeFile` when the volume's file went missing or was damaged. Importing works with no connection.
- **Download path:** `OfflineLibrary::official_volume_pack_id(lineage)` finds the volume in the last verified catalog, with no network. The volume then downloads through the existing `download_official_pack`, with the same signature check and review.

How each app shows them:
- **Android** pack rows:
  - "Download X (official)" uses the official-packs section's existing gate, progress and review. It is disabled until a refreshed catalog lists the volume.
  - "Import X from a file" and "Restore X from its file" open the existing picker.
  - The reader shows a banner naming the volumes, with "Manage image volumes".
- **Desktop** pack rows and the reader banner:
  - Download asks first: from the release host on GitHub, needs a connection, installs only after verification. It then refreshes the catalog, looks up the volume, and runs the existing official install with progress and Cancel.
  - Import and Restore use the existing import and review flow.
  - Missing-image notes are styled apart from left-out-image notes.

## Tests

The new tests could not fail first against the old code: they call types and functions this change introduces.

| Test | Proves |
| --- | --- |
| `wiki-pack-format`: `entries_round_trip_sorted_and_canonical`, `a_bad_size_order_or_volume_is_refused`, `an_article_pack_may_carry_its_image_volume_map` | the map's encoding and the manifest rules |
| `wiki-pack-builder`: `converted_article_packs_name_the_volume_of_each_image` | a converted pack using two volumes names the right one for each image |
| `wiki-store`: `volume_dependencies_distinguish_present_not_installed_missing_damaged_and_other_authority` | five states; text and trust unchanged |
| `wiki-store`: `a_missing_image_names_its_volume_and_clears_when_the_volume_arrives` | the map, the only-volume fallback, recovery |
| `wiki-store`: `an_image_volume_map_naming_a_volume_the_pack_lacks_is_refused_and_leaves_nothing` | a bad map is refused |
| `wiki-source`: `an_unavailable_pack_image_is_replaced_by_its_note` | the note replaces the source and is escaped |
| `wiki-ffi`: `a_pack_without_its_volume_names_the_volume_and_notes_each_figure` | through the exported API: the pack fields, the actions, both article paths, recovery |
| `wiki-ffi`: `repair_actions_follow_each_volumes_state_and_the_packs_authority` | the action rules, official vs custom |
| `wiki-ffi`: `a_missing_official_volume_is_downloaded_alone_by_its_lineage` | an official volume whose file went missing is downloaded alone and restored |
| Android `ImageAvailabilityTextTest` (7) | wording per status; incomplete never claimed complete |
| Desktop `packAvailability.test.mjs` (7) | wording, labels, banner, data validation |

Android `PackFolderImportLibraryTest` and `RustOfflineLibraryTest` now assert on `volumes` and `images_complete`. They ran on the CI emulator (Android FFI bridge on `94e61e6f`).

**Not covered by a test:** `FailedVerification`, which needs an official volume under a changed keyring.

## CI

| Head | Workflows |
| --- | --- |
| `a10deefa` | 6 of 6 passed: Rust workspace `50296147824`, Pack inputs `50296147936`, Platform shells `50296148186`, Android Rust ABI `50296147905`, Android record codec `50296147990`, Android FFI bridge `50296147880` |
| `30b1550e` | 8 of 8 passed: Rust workspace `50298618313`, Pack inputs `50298618152`, Platform shells `50298618279`, Desktop Windows and macOS `50298618215`, Desktop launch smoke `50298618177`, Android install smoke `50298618493`, Android Rust ABI `50298618267`, Android FFI bridge `50298618151` |
| `0ed6a022` | 6 of 6 passed: Rust workspace `50300123333`, Pack inputs `50300123267`, Platform shells `50300123282`, Android install smoke `50300123258`, Android Rust ABI `50300123288`, Android FFI bridge `50300123260` |
| `94e61e6f` | 4 of 4 passed: Rust workspace `50300453477`, Platform shells `50300453564`, Android install smoke `50300453445`, Android FFI bridge `50300453357` |
| `5a044c7f` | 4 of 4 passed: Rust workspace `50301427686`, Platform shells `50301427454`, Desktop Windows and macOS `50301427309`, Desktop launch smoke `50301427519` |

## Open

- Seeing both apps' screens running (A54 and desktop) before REM-014.1 is ticked.
- REM-014.2: the omission categories. REM-014.4: volumes arriving later on a device, and leaving out images with no network.
- Questions the desktop agent left, held until the screens have been seen:
  - Should an image volume's own row show its availability?
  - Should the banner group volumes by pack?
  - Should desktop disable Download until the catalog is refreshed, as Android does?
- Android drops, without a message, a "Download (official)" tap made while another download is running.
