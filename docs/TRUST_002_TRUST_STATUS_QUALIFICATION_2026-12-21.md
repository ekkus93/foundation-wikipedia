# TRUST-002: distinct trust statuses, qualification (2026-12-21)

TRUST-002 was ticked on 2026-11-16 with progress notes but no Done note or qualification doc (found by the REM-018.2 register and re-checked on 2026-12-21). Owner decision 2026-12-21: the Done note covers **Android and desktop Settings**; the desktop library detail and confirmation screens are PUI-001 and must reuse the same texts.

## What each box rests on

| Box | Evidence |
|---|---|
| Four statuses with labels and accessible descriptions | `wiki_pack_format::trust::TrustStatus` (`label()`, `description()`; only Verified publisher mentions a publisher), exported through `wiki-ffi` as `PackTrust`, `pack_trust_label`, `pack_trust_description`. Android `PackTrustUiTest.eachStatusIsDistinctVisibleAndAccessible` (Accessibility Test Framework checks), CI `f41492d6`. |
| On library cards, pack details and install/import confirmations | Android: `PackLibraryTrustUiTest.theLibraryCardShowsCustomIntegrityVerified`, `PackTrustUiTest`, `FailedPackUiTest.aPackThatFailedVerificationIsShownAsFailedWithWhatToDo` (A54 and CI `e5d3284b`, per `REM_018_DOCS_RECONCILIATION_2026-12-20.md`). Desktop: Settings › Wikipedia & Offline Data shows `TrustStatus` (label, description, one "Trust status: …" accessible name) on each installed pack and each pack of the import review (`OfflinePacksSettings.tsx`). |
| Block invalid/unverified installs; allow verified custom packs after confirmation | Android `PackTrustUiTest.onlyAVerifiedPackCanBeConfirmed`; the shared installer refuses unverified packs (TRUST-001 tests). |
| Accept: a custom pack never masquerades as official | Listing reads the recorded status strictly, so a record altered to Verified publisher shows Verification failed (Rust tests, 2026-11-16). Trust is decided again under the current keys on every open (`installed_trust_follows_the_current_keyring_after_reopening`, REM-003 at `886e4729`). Desktop tests below. |

## Desktop change (2026-12-21)

The desktop took each pack's label from the `trust_label` string that came with it and its description from the `trust` status. The two could disagree. Now `review_dto` and the new `installed_pack_dto` in `desktop/src-tauri/src/offline_packs.rs` take both texts from the status itself (`pack_trust_label`, `pack_trust_description`).

Tests (`desktop/src-tauri/src/offline_packs.rs`, committed first in `727c7698`):

- `a_pack_that_failed_verification_shows_the_shared_failed_status`: an installed pack in the failed-verification condition is listed with the shared "Verification failed" label and description and no other status's text.
- `a_custom_pack_never_shows_the_publisher_status`: a custom pack in the import review and in the Settings list shows "Custom — integrity verified" and its description, even when the label it comes with says "Verified publisher".

Local: `cargo +1.90.0 test --locked` in `desktop/src-tauri`, 74 passed. Desktop clippy reports an existing `type_complexity` warning at the folder-review function, unrelated to this change; the desktop workflows do not run clippy.

## Not covered

- Desktop library detail and install-confirmation screens (PUI-001).
- REM-016.3/.4 walkthrough items.

## CI

Exact head `6ec943e6e4ff26bb7ef6c429ddef9e7c983f9d92` (tests `727c7698`, fix `6103d5d8`, this doc), all succeeded:

| Workflow | Run |
|---|---|
| Rust workspace | [50896117199](https://github.com/ekkus93/foundation-wikipedia/actions/runs/50896117199) |
| Desktop launch smoke | [50896117332](https://github.com/ekkus93/foundation-wikipedia/actions/runs/50896117332) |
| Desktop Windows and macOS | [50896117274](https://github.com/ekkus93/foundation-wikipedia/actions/runs/50896117274) |
| Platform shells | [50896117253](https://github.com/ekkus93/foundation-wikipedia/actions/runs/50896117253) |
