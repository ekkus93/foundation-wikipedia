# REM-003 — Installed publisher trust is decided again under current keys (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-003 / F03 / TRUST-001/002, SEC-001, MOBPACK-001, REL-003. Requirement [R-003](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-003).

**Exact tested code SHA:** `886e4729898e29da8b5ad8cf24779759c09d4849` (one commit). This document changes no code.

## Baseline failure and corrected behavior

The library stored an official pack's `publisher` and `key_id` once, at install. From then on, both apps' `OfflineLibrary::list_packs` reported **Verified publisher** whenever `publisher` was non-empty (`trust_of(pack.publisher)`). Official update selection (`available_updates`) also offered updates for any pack with a stored publisher. A key later revoked, unpinned or retired was never consulted again. The pack kept reading, searching and qualifying for official updates.

The new regression `installed_trust_follows_the_current_keyring_after_reopening` (`crates/wiki-ffi/src/android.rs`) does the following:

1. Installs an official pack and its volume, signed by a throwaway key, through `install_pack_file`.
2. Closes the library.
3. Reopens it with that key revoked, unpinned, retired before the snapshot, or assigned to another publisher.
4. Lists the packs.

Against the baseline it failed on the first case:

```
assertion `left == right` failed: revoked
  left: VerifiedPublisher
 right: VerificationFailed
```

Corrected behavior (`wiki_store::library`, used by both apps through `OfflineLibrary`):

- **Decided again on every open.** Recovery reads each installed pack's header, at most a few KB, and runs the full `FWPACK02` header verification under the keyring the library is opened with. That covers pinned key, revocation, validity window against the snapshot, and publisher equal to the manifest's. The header digest must still equal the recorded pack identity, and the verified publisher must equal the recorded one. A custom pack must still carry no signature.
  - The decision is not cached across opens. Each open derives it from the current header bytes and the current keyring, so a changed key policy or changed header or signature bytes cannot keep an old decision.
  - `key_id` is updated to the key that verified it this time, so rotation is reflected.
- **State.** A pack that fails is put in a new `untrusted` state, distinct from `missing`. Schema version 2 adds the state. A version 1 library is migrated by rebuilding the packs table in one transaction, with a foreign-key check, keeping every row.
- **Reading policy, the owner's decision on 2026-12-14.** A failed pack's articles, titles, search entries and images are not read, exactly like a missing pack's, until it verifies again or is removed. Another verified copy of an article takes over its search entry.
  - Its file and rows are kept for inspection or recovery. Nothing is deleted because trust failed.
  - Content shown from verified packs keeps every existing sanitation boundary.
- **One trust value everywhere.** `InstalledPack.trust` takes one of these values:
  - `VerifiedPublisher`
  - `Custom`
  - `Failed`
  - `Unchecked`, when the file is missing, so it could not be checked. Before, a missing official pack still said Verified publisher.

  `OfflineLibrary::list_packs` maps it to the shared trust statuses (`VerificationFailed`, never a downgrade to Custom). Both apps' pack lists show the label and description, and the desktop's set review uses the same mapping.
- **Updates.** `available_updates` offers updates only for packs whose current trust is `VerifiedPublisher`.
- **Full validation.** `Library::verify_files` now checks the header digest, the origin and signature policy under the current keyring, and every object.
- **App text.**
  - Desktop and Android no longer say "file is missing" for a failed pack. They say it failed verification with this app's publisher keys, is kept so it can be checked, and can be removed or replaced by a verified copy.
  - Android's storage move used to require every pack to be readable. It now requires every pack that read before the move to read after it, so a pack that already failed does not block a move.

## Tests and environment

| Test | What it shows |
| --- | --- |
| `installed_trust_follows_the_current_keyring_after_reopening` (wiki-ffi) | REM-003.1: install → close → reopen under revoked, unpinned, expired and other-publisher keyrings. Every list shows Verification failed with the shared label, both packs are kept and none is available, search finds nothing, and the catalog offers no update. Under the original keyring, or a rotation (old key retired after the snapshot, new key added), the packs are Verified publisher again, search finds the article and the update is offered |
| `installed_trust_is_decided_again_under_each_keyring` (wiki-store) | revoked, unpinned, retired-before, not-yet-valid and other-publisher keys: the official pack is `Failed` and unavailable; article, title lookup and search find nothing; the custom volume stays `Custom`; `verify_files` fails exactly that pack with a signature error; its file is kept. Trusted again, it reads, searches and validates |
| `changed_signature_or_header_bytes_cannot_keep_a_verified_decision` (wiki-store) | the stored file's signature replaced by an unpinned key's (same digest: signatures are outside it) → `Failed`; a different manifest under the same name → `Failed`; original bytes restored → verified |
| `several_signatures_and_a_key_rotation_keep_a_pack_verified` (wiki-store) | a pack signed by an unknown key, the pinned key and a new key installs verified through the pinned key. With only the new key pinned, or the old key revoked and the new pinned, it stays verified, records the new key ID and reads |
| `a_schema_1_library_is_migrated_keeping_its_packs` (wiki-store) | a version 1 packs table, which refuses `untrusted`, is migrated: both packs are kept, a failed pack can be recorded, and once trusted again it reads and searches; `user_version` is 2 |
| `a_pack_whose_file_went_missing_is_marked_unavailable_not_forgotten` (updated) | a missing pack's trust is `Unchecked`, not verified |

Local, at the tested code:
- `cargo fmt --all -- --check`, clippy and `cargo test --workspace --locked`.
- Python: 672 tests at the known baseline of 3 failures and 26 errors; provenance verified.
- Desktop: `cargo +1.90.0 test --locked` (68 passed), `npm run lint`, `npm test` (168 passed).
- Android: Kotlin compile, with UniFFI bindings regenerated for the changed `LibraryPack.available` doc comment.

## CI

Exact-head CI for `886e4729898e29da8b5ad8cf24779759c09d4849`, all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 49427211111 |
| Platform shells | 49427211014 |
| Android FFI bridge | 49427211084 |
| Android Rust ABI qualification | 49427210989 |
| Android install smoke | 49427211043 |
| Android record codec probe | 49427211093 |
| Desktop Windows and macOS | 49427211112 |
| Desktop launch smoke | 49427210944 |
| Pack inputs on Windows and macOS | 49427211038 |

REM-003.1, .2 and .4 are qualified by this evidence. REM-003.3 is done through the shared DTOs, update selection and full validation, but stays open until the apps' failed-pack wording and the Android storage-move rule run in an instrumented test or on a device.

## Remaining gaps

- **Device and UI.** The failed-pack wording and the storage-move rule were compiled and type-checked, not exercised in an instrumented test or on the A54.
- **Restoring a failed or missing pack.** Reinstalling the same digest is still refused as already installed. Same-digest verified restoration is REM-005.
- **Replacement authority.** A verified newer version of the same lineage still supersedes, and so deletes, an older failed version. That is the accepted same-family update. Family identity across publishers and custom definitions is REM-004.

## Update (2026-12-20): REM-003.3 device coverage

`e5d3284b` (exact-head CI 4/4: Rust workspace, Android FFI bridge with `OK (88 tests)`, Android install smoke, Platform shells):

- `FailedPackUiTest` (instrumented, `android/app/src/androidTest`):
  - `aPackThatFailedVerificationIsShownAsFailedWithWhatToDo`: a pack the library reports as `VERIFICATION_FAILED` / `FAILED_VERIFICATION` shows the failed-trust badge with its shared label and the "failed verification with this app's publisher keys… remove it, or install a verified copy" note, and no verified-publisher badge.
  - `aReadyOfficialPackHasNoConditionNote`.
  - `aPackThatAlreadyFailedDoesNotStopALibraryMove`: the storage-move rule (`packsStillRead`). A move goes on when a pack had already failed, and stops when a pack read before the copy is not read after it.
- The library's own mapping, a re-signed installed official pack becoming `Untrusted` → `FailedVerification`, is covered by the REM-003.2 Rust tests. The UI test feeds the screen that report directly, because a real failed official pack on the phone would need a pack signed with the production publisher key.
- To make this testable, the pack card's name, badge and note became the composable `InstalledPackStatus`, and the move check became the function `packsStillRead`. Behaviour is unchanged.
- **A54 (Android 17, `.remtest` build):** the new class together with `StorageSectionUiTest` and `PackLibraryTrustUiTest` passed 3 runs out of 3. The very first run after installing failed once, the known first-run-after-install effect. The test now waits for the first frame.
