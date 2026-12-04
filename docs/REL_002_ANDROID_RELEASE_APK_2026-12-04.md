# REL-002 — the signed Android release APK, qualified on a real phone (2026-12-04)

## The owner's release decisions (2026-12-04)

- **Format:** a signed APK, installed directly (sideloaded, for example from GitHub Releases). No AAB or store listing for now.
- **Devices:** **arm64-v8a** only, Android 8.0 (API 26) and newer.
- **Signing key:** a new release key, kept outside the repository like the pack-signing key:
  - `~/.config/foundation-wikipedia/android-release.jks` (PKCS12, alias `foundation-library`, RSA 4096, valid until 2057);
  - its password in a file beside it, both mode 600;
  - never printed, copied or committed.
- **Certificate:** `CN=Foundation Library, O=Foundation Library`, SHA-256 `4b4687ed9f1766dddffaf167b8380512589f29beeaf0cd462098808382ec8889`.
- **Before the first public release:** the owner moves or backs up the key. Every later update must be signed with it, or phones refuse the update.

## The build

`android/app/build.gradle.kts` (`894d6b26`):

- **Signing:** `FOUNDATION_ANDROID_SIGNING` names a properties file (`storeFile`, `storePasswordFile`, `keyAlias`), and `release` signs with it. Without it the release APK is built unsigned, and cannot be installed.
- **Native code:** `release` packages `arm64-v8a` only.
- **Assets:** the 1.2 MB test chat model in `models/` (used only by `wiki-local-model`'s Rust tests) was being packed into every APK. It is now excluded from all of them.

**Command:**

```
RUST_ANDROID_ABIS=arm64-v8a gradle :app:buildRustArm64
FOUNDATION_ANDROID_SIGNING=~/.config/foundation-wikipedia/android-release.properties gradle :app:assembleRelease
```

**The artifact** (`app-release.apk`, built from `894d6b26`; rebuilt at `c95c87e4` it is byte-identical, with the same SHA-256):
- **Size:** 89.5 MB, against 159 MB for the debug APK.
- **SHA-256:** `2141b5e79a34cdee22d173f33e540fc501bbeec5242956e1ac47884585cea997`.
- **Signature:** `apksigner verify` reports one signer with the certificate above, APK Signature Scheme v2.
- **Manifest:** `minSdkVersion 26`, `targetSdkVersion 35`, `native-code: 'arm64-v8a'`, not debuggable.
- **Native libraries:** `libwiki_ffi.so`, `libwiki_ffi_dotprod.so`, JNA's `libjnidispatch.so` and `libandroidx.graphics.path.so`.
- **Only asset:** the bundled embedding model, `all-minilm.gguf`.

## On the owner's Galaxy A54 (SM-A546E, Android 16)

**Installing:**
- **Removing the debug build:** a release-signed APK cannot replace a debug-signed one. With the owner's approval:
  - the debug app's data was backed up first to `tmp/a54-backup/2026-12-04/`: 585 MB from the SD card (five packs, the 0.8B model) and 50 MB of internal data (settings, chat history);
  - the debug app was then uninstalled.
- **Result:** the release APK installed: `arm64-v8a`, version 0.1.0, not debuggable.

**Cold start** (`am start -W -S`, fresh app, empty library): 727, 661, 474, 562 and 569 ms, a median of **569 ms**. The debug build measured 1.32 s in QA-002, though with a full library on the card, so the two are not like for like.

**Checks, driven through the real UI** by accessibility names (no screenshots from the file picker kept):

| Check | Result |
|---|---|
| UniFFI, the native core | The library opened and moved to the SD card (Settings › Storage, MOBPACK-004). It installed `science-sample.wpack` through Android's file picker: the review showed "Custom — integrity verified", 10 articles and 91 credited images. Activating it worked. |
| Airplane-mode pack | With airplane mode on (`airplane_mode_on=1`, ping failed), searching "Moon" listed Moon, Tide, Gravity, Water and Albert Einstein. *Moon* opened as an offline copy, with its photo served from the pack. |
| WebView | Offline and live articles rendered; links, infobox and images displayed. |
| Live Wikipedia, TLS | *Night of the Living Dead* opened live ("live from Wikipedia, not saved"). The release build's certificate verification works. |
| Audio and video online | On mobile data the app refused: "Wi-Fi only is set…" (the default). On Wi-Fi, "Play online" asked "Play from Wikimedia?" first. After Play, the 1:35:52 film streamed: 0:21 elapsed after 20 s. |
| Local model, when installed | The verified download of Qwen3.5 0.8B (537 MB) over Wi-Fi went to "Installed · used for chat". Asked "What is the chemical formula of water?" on the offline *Water* article, it answered in about 30 s, citing the passage that gives H₂O. The sheet said "Model qwen3.5-0.8b-q4_0 on this phone. Nothing is sent over the network." |

### Found and fixed: the reader kept a closed library after a move

**The fault:**
- After the library moved to the SD card, offline search showed no results.
- The log had `IllegalStateException: OfflineLibrary object has already been destroyed`.
- The reader had fetched the library object once and kept it. A move closes that object and opens a new one, so every later call failed until the app restarted.
- The failure was reported only as a passing generic message.

**The fix** (`7dbca13a`):
- `OfflineLibraryHolder.generation` changes whenever the library is closed for a move.
- The reader fetches the library again when it changes.

**The test:** `LibraryReopenUiTest` closes and reopens the library under an open reader, then searches. It passes with the fix and times out without it, on the emulator. The release APK above includes the fix, and search after the move worked on the A54.

### Afterwards

- **Restored:**
  - The two Noble gases packs from Downloads were imported again. With the sample images pack, which stays active, that is three installed packs.
  - The 0.8B model is installed.
  - Airplane mode is off.
- **Wi-Fi:** turned on for the video and model checks, with the owner's approval.
- **Not restored:** the two synthetic test packs (`android-sample`, `android-images`), bookmarks and chat history. They are in the backup.
- **Cleaned up:** temporary files on the phone were removed.
- **Debug builds:** the A54 now runs the release build, so a debug build there needs another uninstall.

## Not yet

- **Publishing:** no GitHub release, no published checksum. Publishing needs the owner's go-ahead.
- **Signing on CI:** release signing runs only where the key is (this machine). CI builds and tests debug builds.
- **Markdown in chat replies:** the model's markdown shows as literal asterisks (`**…**`), because chat replies are deliberately shown as plain text.

## CI

**`7dbca13a`** (the fix and `LibraryReopenUiTest`) and **`894d6b26`** (the release build) were pushed together. On `894d6b26` the Android FFI bridge failed only in QA-001's accessibility walk (keyboard timing, fixed in `c95c87e4`).

**`c95c87e4`** (exact head; its release APK is byte-identical to the one tested on the A54): all four workflows passed:
- [Android FFI bridge 47303399818](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399818), `OK (72 tests)`, including `LibraryReopenUiTest`;
- [Rust workspace 47303399975](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399975);
- [Platform shells 47303399834](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399834);
- [Android install smoke 47303399922](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399922).

CI builds and tests the debug app. The release APK is built and signed only where the key is.
