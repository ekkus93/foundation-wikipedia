# REM-014.1 — availability states: survey and proposal (2026-12-18)

Scope: survey only; no product code changed. REM-014.1 stays unchecked in
`WIKIPEDIA_AI_READER_REMEDIATION_TODO.md`. Basis: R-014 (`WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md:176-184`),
REM-003 (`REM_003_INSTALLED_TRUST_REEVALUATION_2026-12-14.md`), REM-005
(`REM_005_PACK_RESTORATION_2026-12-14.md`, `REM_005_RESTORATION_UI_AND_DISK_FULL_2026-12-15.md`),
PACK-003 (`PACK_003_OFFLINE_IMAGES_2026-11-17.md`).

## 1. Summary

The four states the requirement wants separated:

| # | State | Exists in core? | Reaches DTOs? | Shown by apps? |
| - | ----- | --------------- | ------------- | -------------- |
| A | Text installed / readable | Yes: `PackState::Ready`, `available` | Yes: `LibraryPack.condition`, `available` | Yes (list, condition note) |
| B | Image volume missing | Partly: `image_volumes` per pack; missing is derived only in the FFI | Pack level only: `LibraryPack.missing_volumes: Vec<String>` | Generic sentence, no names, no action |
| C | Image deliberately omitted (accepted policy) | **No.** No model, store or build record for omitted images. | No | No |
| D | Origin trust | Yes: `InstalledTrust` | Yes: `PackTrust` + `trust_label` | Yes (badge) |

Conflations found:

1. **B is conflated internally.** `missing_volumes` lists lineages with no *available, same-authority* volume
   installed. That one list covers four different causes: volume never installed; volume file missing
   (`PackState::Missing`); volume damaged/untrusted (`Damaged`/`Untrusted`); volume present but of another
   publisher or custom (REM-004 `uses_volume`). The user is told none of this and the volume lineage is not shown.
2. **C does not exist.** The build fails on any unfetchable image (`PACK_003…:13`) and install refuses a pack with a
   missing image (`pack_install` `check_pack_media`, `PackInstallError::Media`). REM-013.2 added article-level
   omission notices in build reports only (`REM_013_2_…:`, `pack_build.rs` `report.notices`). There is no per-image
   omission category/reason, so the reader cannot tell "omitted by policy" from "volume absent". Today every
   absent image looks alike (see 3).
3. **Article level has no state at all.** `ArticlePage` (`crates/wiki-ffi/src/android.rs:480-503`) has
   `images: HashMap<file, sha256>` built from the article's declared `MediaAsset`s
   (`wiki-source/src/reader_document.rs:114-141`), whatever volumes are installed. A missing volume therefore yields
   an `<img>` pointing at a digest that `read_image` (`android.rs:851`) answers with `None`; desktop
   `pack_image_response` returns a bare 404 (`desktop/src-tauri/src/offline_packs.rs:701-722`) and Android returns
   `null` (`ArticleReader.kt:116`). A broken image, no text, no dependency name, no repair link. If C existed it
   would be indistinguishable from B here.
4. **Trust and availability share one flag.** `available: bool` and `PackCondition::FailedVerification` fold trust
   failure (D) into availability (A). `LibraryPack.trust` (`Unchecked`→`NotYetChecked`) is also used for "file missing".
   Both apps special-case it (`condition != missing` hides the badge: `OfflinePacksSettings.tsx:386`,
   `OfflinePacksSection.kt:463`). Acceptable today, but the volume dependency has no trust/condition of its own.
5. **Installed article pack looks complete.** The pack row shows trust + "version N" + counts; the
   missing-volume sentence is the only hint, and nothing marks the pack row as "text only until its volumes arrive".
   R-014 forbids an unconditional offline-images claim. Official-pack download (`official_packs.rs:177-216`) already
   computes and fetches missing volumes, but only via the catalog install path; the installed-pack list offers no
   action.

## 2. Core (`wiki-store`, `wiki-model`)

| Item | Where | Notes |
| ---- | ----- | ----- |
| `InstalledPack` | `crates/wiki-store/src/library.rs:243-270` | digest, kind, publisher, `trust`, `image_volumes: Vec<String>` (article packs), `available`, `state` |
| `PackState {Ready, Missing, Untrusted, Damaged}` | `library.rs:275-285` | per pack, REM-005 |
| `InstalledTrust {VerifiedPublisher, Custom, Failed, Unchecked}` | `library.rs:313-331` | re-decided under keyring on every open (REM-003) |
| `uses_volume` | `library.rs:294-303` | same project and publisher, lineage in `image_volumes` |
| `PackSummary.restores` | `library.rs:~225-236` | review-time "restores a missing/damaged pack" |
| Per-article media | `wiki-model/src/lib.rs:127-141` `MediaAsset{source_url,mime_type,sha256:Option,license,creator,attribution,is_av_preview,derivation}` | `sha256: None` exists but is not an omission record; `derivation` records re-encoding (`lossless_webp`, `first_frame_still`, `RenderedMap`) |
| Credits | `wiki-store/src/pack_install.rs:1026-1102` `InstalledMediaCredit`; `media_ownership.rs:158` `MediaNotice` | source/creator/licence, not omission |
| Which volume holds a digest | `Library::image(sha256)` (used by `read_image`) | answers present/absent only; no "which lineage should hold it" |
| Omission | none | grep for `omission`/`omitted` finds only topic warnings and article omissions (REM-013.2) |

Gap: there is no per-article record mapping an image to its volume lineage, so even a missing digest cannot be
tied to a named volume at read time. Pack-level `image_volumes` is the only link (an article pack with several
volumes cannot say which volume a given image is in).

## 3. Shared DTOs (`crates/wiki-ffi/src/android.rs`, consumed unchanged by desktop via `wiki-ffi`)

| DTO | Lines | State fields |
| --- | ----- | ------------ |
| `PackTrust` (4 variants) | 135-146 | D only; plus `trust_label`, `pack_trust_label/description` |
| `PackCondition` | 253-264 | A (`Ready`/`Missing`/`FailedVerification`/`Damaged`) |
| `LibraryPack` | 267-304 | `trust`, `trust_label`, `missing_volumes: Vec<String>`, `available`, `condition`, `images` (count) |
| `PackReview` | 342-362 | `trust`, `restores`; **no** volume info (volumes are added only in the download plan, `official_packs.rs:177`) |
| `ArticlePage` | 480-503 | `images` (declared files → digest), `still_images` (PACK-003 stills); **no** availability |
| `PackImageFile` / `read_image` | 470-478, 851 | present or `None` |
| catalog entries | `official_packs.rs:46,191` | `image_volumes` per catalog entry; installed state via `is_installed` (167) |

Distinguishable today: A vs D (in the pack list), "some volume lineage is unavailable" (B, unnamed in apps, but
**named in the DTO**). Not distinguishable: B causes; C at all; per-article image state; the volume's own condition.
Android generated Kotlin (`android/app/src/main/java/uniffi/wiki_ffi/wiki_ffi.kt`) must be regenerated after any
export change (memory: android-ffi-boundary).

## 4. Apps

### Desktop (`desktop/src/OfflinePacksSettings.tsx`, `desktop/src-tauri/src/offline_packs.rs`)

| Surface | Where | Behaviour |
| ------- | ----- | --------- |
| Installed list | `OfflinePacksSettings.tsx:380-400` | trust badge (hidden when `missing`); `CONDITION_NOTES` (54-58) name an action for A: "import the same pack file again", "remove"; for B one fixed sentence at 389: "Some of its images are in image volumes that are not installed; those images are not shown." **No lineage names, no install/restore action.** |
| Mapping | `offline_packs.rs:413-460` | passes `missing_volumes` and condition string through; names kept in the DTO but the UI drops them (146 stores the names, 389 does not show them) |
| Import review | `OfflinePacksSettings.tsx:355-372` | trust, contents, licence, `restores` note; no dependency status |
| Article view | pack frame + `pack_image_response` (`offline_packs.rs:701`) | missing digest → 404 → browser broken-image. No placeholder, no note. |
| C | n/a | |

### Android (`OfflinePacksSection.kt`, `ArticleReader.kt`, `rust/RustOfflineLibrary.kt`)

| Surface | Where | Behaviour |
| ------- | ----- | --------- |
| Installed list | `OfflinePacksSection.kt:455-495` | same as desktop: `PackTrustBadge`, `conditionNote` (719-730, names the restore action for A), fixed sentence at 474-478 for B, no names, no action |
| Install failure | `OfflinePacksSection.kt:149` | "This pack's images are missing or damaged, so it was not installed." (install-time `Media` error; this is mandatory-media failure, not B) |
| Article view | `ArticleReader.kt:116` (`readImageBlocking`) | `null` → no image; no placeholder or note |
| C | n/a | |

Places a missing volume and an approved omission look the same: both end as a broken/absent image in the article
(today only B occurs, but C would inherit that behaviour). In the pack list B shows a sentence without names, and
a missing/damaged **volume** row shows its own `condition` note while its dependents show only the generic B
sentence, so the user must correlate lineages by eye.

Test inventory (for the proposal): Rust `crates/wiki-ffi/tests/real_pack_install.rs:44` and `pack_images.rs:342`
assert `missing_volumes.is_empty()` only; `android_ffi` unit tests `official_packs/tests.rs`; desktop tests are
`node --test` scripts in `desktop/scripts/*.test.mjs` (there is no vitest; see `desktop/package.json:12`);
Android: `src/test/.../PackErrorMessageTest.kt`, `OfflinePackPolicyTest` family, instrumented
`RustOfflineLibraryTest.kt:140-152`, `PackImagesUiTest`.

## 5. Proposal

Principle: four orthogonal facts, each in its own field; no field's value implies another. Keep existing names
(`PackCondition`, `PackTrust`, `missing_volumes`, `pack_*`).

### 5.1 Core (`wiki-store`)

* `pub struct VolumeDependency { lineage: String, status: VolumeStatus }` and
  `pub enum VolumeStatus { Present, NotInstalled, FileMissing, Damaged, FailedVerification, OtherAuthority }`
  computed in one place: `Library::volume_dependencies(&InstalledPack) -> Vec<VolumeDependency>` (replaces the FFI
  closure at `android.rs:313-321`). `OtherAuthority` = REM-004 mismatch (a custom/other publisher's volume with the
  same lineage is installed but does not count).
* Omission record (needs owner decision 1): `MediaOmission { file: String, reason: OmissionReason }` stored per
  article beside `media` (`Article.omitted_media: Vec<MediaOmission>`, `#[serde(default, skip_serializing_if)]`
  like `derivation`), `OmissionReason` a closed enum of the accepted categories only (REM-014.2 defines them).
  Install must validate each against the accepted list; an unknown category stays a `PackInstallError::Media`.
  Nothing is written until REM-014.2 settles the categories; REM-014.1 can land the enum with a single
  `Unspecified` rejected at install, or defer C entirely.
* Per-image volume binding (needs owner decision 2): optional `MediaAsset.volume: Option<String>` (lineage), so an
  article image can name which volume should hold it. Without this only pack-level dependencies can be named.

### 5.2 Shared DTOs (`wiki-ffi/src/android.rs`)

```
enum VolumeStatus { Present, NotInstalled, FileMissing, Damaged, FailedVerification, OtherAuthority }  // uniffi::Enum
record VolumeDependency { lineage: String, status: VolumeStatus }
// LibraryPack:
//   + volumes: Vec<VolumeDependency>          // all, not just missing
//   + text_installed: bool                    // condition == Ready (explicit; A)
//   + images_complete: bool                   // every dependency Present (and none unspecified)
//   = missing_volumes: Vec<String>            // kept for one release as lineages whose status != Present; then removed
// PackReview:
//   + volumes: Vec<VolumeDependency>          // review shows what else is needed or already present
// ArticlePage:
//   + image_status: ArticleImageStatus
enum ArticleImageStatus {
  Complete,
  MissingVolumes { volumes: Vec<VolumeDependency> },   // B
  Omitted { omissions: Vec<ImageOmission> },           // C, only if decision 1 accepted
  MissingAndOmitted { volumes: ..., omissions: ... }
}
record ImageOmission { file: String, reason: OmissionReason }
```

Trust stays exactly `PackTrust` and is never read to imply anything about A/B/C. `ArticlePage.images` keeps
declared→digest, but `OfflineLibrary::open_page_for_display` drops entries whose digest is absent and reports them
as `MissingVolumes` (it already has `self.library.image(...)`; check via index, no byte read), so the HTML stops
referencing unservable URLs. `image_status` also feeds the sanitizer: an image removed for B or C is replaced
by a `<figure>`/`<span class="image-unavailable" data-state="missing-volume|omitted">` placeholder with its
alt text and file name (the sanitizer already removes disallowed sources and keeps alt, `reader_document.rs:378`).

### 5.3 Rendering

| State | Pack list (both apps) | Article view (both apps) |
| ----- | --------------------- | ------------------------ |
| A text installed | existing `condition` note only when not ready; "Text installed" line when `text_installed` | n/a |
| B missing volume | "Images incomplete: needs *enwiki/biology-images/02* (not installed)" per `VolumeDependency`, wording by `VolumeStatus` ("file missing", "damaged", "from another publisher"); never the claim "works fully offline" | Banner: "N images are in an image volume that is not installed: *lineage*. [Install image volume] / [Restore from file]". Per-image placeholder labelled "Image not installed" with file name |
| C omitted | "k images intentionally left out of this pack (reason)" on the details view, distinct colour/icon from B and with no action | Placeholder labelled "Image left out of this pack: *reason*"; no install action |
| D trust | existing `PackTrustBadge`/`TrustStatus`, unchanged | credits sheet as today; a custom-authority volume that does not satisfy an official pack says "From another source — not used" |

Named actions (shared strings, shared enum so both apps agree): `InstallImageVolume(lineage)` (official, from the
verified catalog; uses the existing plan `official_packs.rs:177`; offline: disabled with "needs a connection or
import the volume file"), `ImportImageVolumeFile(lineage)` (opens the existing import flow; the review shows
`restores`/volumes), `RestoreImageVolume(digest)` for `FileMissing`/`Damaged` (the existing REM-005 re-import,
preselected by digest), `RemovePack` unchanged. FFI helper: `OfflineLibrary::repair_actions(digest) ->
Vec<RepairAction>` so apps do not re-derive them; `RepairAction { kind, lineage, digest }`.
Once a volume arrives, `list_packs`/`open_page_for_display` recompute, so status and rendering update without
touching history or citations (REM-005 tests already show the image reads again).

### 5.4 Tests that would qualify it

Rust (`wiki-store`, `wiki-ffi`):
* `volume_dependencies_distinguish_not_installed_missing_damaged_and_other_authority` (extends the REM-004/005 fixtures at `library/tests.rs` ~1871-2040).
* `a_missing_volume_does_not_change_text_condition_or_trust` (A and D constant while B flips).
* `volume_arriving_later_clears_the_status_and_the_article_image_resolves` (restore via same-digest import).
* `open_page_marks_unservable_images_as_missing_volume_not_broken_urls` (HTML has placeholder, `image_status` names the lineage).
* If C accepted: `an_accepted_omission_is_listed_and_an_unknown_category_fails_install`, `an_omitted_image_is_never_reported_as_a_missing_volume`; build side: REM-014.2.
* `wiki-ffi` FFI DTO test replacing the `missing_volumes.is_empty()` asserts (`real_pack_install.rs:44`, `pack_images.rs:342`) with `images_complete`.

Desktop (`desktop/scripts/*.test.mjs`, node:test): new `packAvailability.test.mjs` for the data-mapping/wording
function split out of `OfflinePacksSettings.tsx` (each `VolumeStatus` → text, action list, B vs C wording distinct,
never "all images offline" when `images_complete` is false); extend `scripts/check-accessibility.mjs` for the placeholders.

Android: JVM `PackAvailabilityTextTest.kt` beside `PackErrorMessageTest.kt` for the same wording table;
instrumented extension of `RustOfflineLibraryTest.kt:140` (install article pack without its volume →
`volumes[0].status == NOT_INSTALLED`, `images_complete=false`; import volume → complete) and `PackImagesUiTest` (placeholder shown, banner offers install/restore, image appears after import). Both apps: manual A54 + desktop run for the network-off case belongs to REM-014.4.

Also regenerate `wiki_ffi.kt` and check the Kotlin bindings test.

## 6. Owner decisions needed

1. **Is C in scope for 14.1?** Accepted omission categories are REM-014.2's output, and the build currently allows *no*
   image omission. Recommendation: land B/A/D separation and the `ArticleImageStatus` shape with the `Omitted` variant
   reserved but unused until 14.2 names categories; do not invent categories now.
2. **Per-image volume binding** (`MediaAsset.volume`) is a pack-format change (record field, optional, backward
   compatible). Recommended (names exactly which volume an image needs; rebuilds are acceptable per the standing
   "correct fix over hack" decision). Alternative: only pack-level lineages ("one of these volumes").
3. **`missing_volumes` removal:** keep one release for the Kotlin/TS callers or remove at once (no external consumers).
4. **Should the repair action download an image volume on demand** when the pack was imported by file and the
   catalog has the lineage (network use outside Settings' existing policy)? Recommend yes with the existing
   per-download confirmation; otherwise import-only.
5. **Wording for a custom volume satisfying an official pack's lineage** (REM-004 says it does not): show
   "present but from another source, not used", or treat as not installed.
