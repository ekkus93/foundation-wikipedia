# REL-003 — cross-device acceptance (2026-12-04)

A pack built in the packaged desktop app was installed on the owner's phone and used there with no network. The spec reconciliation (the fourth sub-box) is in [REL_003_SPEC_REQUIREMENTS_RECONCILIATION_2026-12-04.md](REL_003_SPEC_REQUIREMENTS_RECONCILIATION_2026-12-04.md).

## 1. Desktop: snapshot import, build with images, export

Done in REL-001's clean-install acceptance ([REL_001_DESKTOP_PACKAGES_2026-12-04.md](REL_001_DESKTOP_PACKAGES_2026-12-04.md)):
- The packaged Linux app (AppImage) ran with an empty home folder.
- Its Source Data screen imported a Simple English Wikipedia dump file. Its SHA-256 matched Wikimedia's published `SHA256SUMS`.
- It built a pack of *Moon*, *Tide* and *Sun*: 3 articles, 13 images, 2.1 MB.
- Export `.wpack` wrote a file byte-identical to the built pack, which reinstalled as "Custom — integrity verified".

That exported file is the one used below. It came from the packaged app built from `efedb529`.

## 2. Android: import, trust label, and use in airplane mode

**Device:** the owner's Galaxy A54 (SM-A546E, Android 16), running the signed release APK from REL-002 (built at `c95c87e4`).

**Driving the phone:** through the app's real screens and the system file picker, by accessibility names. The owner unlocked the phone; nothing was changed in system settings except airplane mode, with the owner's approval.

| Check | Result |
|---|---|
| Import | Settings › Wikipedia & Offline Data › Import a .wpack file, then the desktop-built file in Downloads. The review: "Install custom pack?", **Custom — integrity verified**, pack `my-pack`, simplewiki, 3 articles, 2.0 MB, "13 images, each credited with its creator and licence". Installed, then activated. |
| Airplane mode | `airplane_mode_on=1`; a ping failed. |
| Search | "Tide" found *Tide* in the pack. |
| Images and diagrams | *Tide* (revision 10845589, "offline copy") showed its two Bay of Fundy photographs and the tide schematic diagram, served from the pack, with captions. |
| Maths | The sample pack already on the phone (`simplewiki-sample-images`), still in airplane mode: *Pythagorean theorem* drew a² + b² = c² from MathML. The desktop-built pack has no formulas. |
| Local model and citations | Chat on *Tide* with the downloaded Qwen3.5 0.8B. The sheet said "Model qwen3.5-0.8b-q4_0 on this phone. Nothing is sent over the network." The request review listed the passages. **Send** answered in under two minutes: "…in most places, there are two tides a day", quoting the 12 hours 25.2 minutes period. It cited [1] and [2] *Two tides a day* and [3] *Introduction*. These are passages from article sections, the kind whose IDs broke desktop chat before REL-001's fix. Android accepted them. |

**Afterwards:**
- Airplane mode is off.
- `simplewiki-sample-images` is active again.
- `my-pack` stays installed (2 MB). The `.wpack` file stays in Downloads.

### Found and fixed: images without alt text were named by their hash

**The fault:**
- Wikipedia gives many figures no alt text, only a caption; *Tide*'s photographs are an example.
- The reader kept them without an `alt` attribute.
- Android's WebView then names such an image by its URL. For a pack image that URL is a SHA-256 (`e0eee3ff…`), so TalkBack would read 64 hex digits.
- The desktop reader and the online readers use the same sanitizer.

**The fix:** both sanitizers in `crates/wiki-source/src/reader_document.rs` now give every image without alt text an empty one.
- Screen readers skip the image itself; its caption still names it.
- Alt text an article does provide is kept.
- A `title` value containing `alt="…"` is not mistaken for an attribute.

**The test:** `images_without_alt_text_get_an_empty_one_so_screen_readers_skip_the_hash` covers both the pack and online sanitizers. It fails without the fix and passes with it.

The APK used above predates the fix. **On 2026-12-05** a new release APK built from `b13c6990` (signed with the release key, certificate SHA-256 `4b4687ed…8889`; APK SHA-256 `f28e9348…70bf`, 89.5 MB) was installed over it with `adb install -r`. The app's data was kept: the installed packs were still listed afterwards. A TalkBack listen (QA-001, MOB-003) now runs on code with the fix. Exact-head CI on `08e42b3b` (this note): [Rust workspace 47500123212](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47500123212) and [Platform shells 47500123235](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47500123235) passed.

## 3. Official pack, media, return state, rollback

**Ticked on the owner's decision (2026-12-04).** Everything except the rollback was seen on the A54. For the rollback, the owner accepted UPD-002's evidence rather than publishing a sequence-2 catalog or replacing the phone's release build.

| Part | Evidence | Where |
|---|---|---|
| Official signed pack shows Verified publisher | **A54, release build, Wi-Fi (2026-12-04, later session):** Settings › Wikipedia & Offline Data › Official packs › Check for official packs. The app first asked "Download from GitHub?", saying what GitHub sees. After Continue it showed "Pack list from foundation-wikipedia, published 20261116" with the signed test pack (`test-sample`, enwiki, 30,215 bytes) as "Not yet checked". Download opened "Install official pack?" with **Verified publisher**: "Signed by the official publisher, and every file matches that signature." Installed, it is listed with the same label. Your active pack was not changed. | A54 |
| Audio and video only with a connection | REL-002: refused on mobile data under "Wi-Fi only", streamed on Wi-Fi after the notice | A54, release build |
| Settings and back keep the page and position | **A54:** *Water*, scrolled into the infobox (Solubility, Vapor pressure), then Actions › Settings › Appearance & Reading, then Back twice. The reader returned to *Water* at exactly the same position (screenshots identical in content). Also `ReaderRestoreUiTest` (MOB-004) in CI, and the desktop in REL-001. | A54; CI; desktop package |
| A failed update rolls back | UPD-002: a failed or interrupted update leaves the earlier version active, and activating the earlier version rolls back. Tested with real signed packs and catalogs against a local TLS server standing in for GitHub. | Tests and emulator, **not on the phone** |

**Not done on the phone:** an update on the phone would need either of these:
- a published catalog with sequence 2 offering a newer pack (UPD-001: publishing needs your approval);
- a debug build on the A54 to run UPD-002's instrumented test. That means uninstalling the release build, which loses the phone's app data.

## CI

**`b9704038`** (the fix and these documents, exact head), all three workflows passed:
- [Rust workspace 47432732216](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47432732216), including the new sanitizer test;
- [Platform shells 47432732232](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47432732232);
- [Android FFI bridge 47432732236](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47432732236), `OK (72 tests)`.

**`e7446f9d`** (the third sub-box ticked on the owner's decision; docs only), exact head: [Rust workspace 47477869138](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47477869138) and [Platform shells 47477868732](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47477868732) passed. The Android FFI bridge does not run for documentation-only changes.
