# Android app shell

This is the native Kotlin/Jetpack Compose Android app (a development preview; release qualification is open). It reads installed offline packs, and live Wikipedia pages while Work offline is off, in a restricted WebView.

Prerequisites: Android SDK Platform 37.1, build-tools 36.x, JDK 17, Gradle 9.5.0 (there is no Gradle wrapper), and `models/all-minilm.gguf` (`python3 scripts/fetch_embedding_model.py`; `preBuild` fails without it).
From `android/`:

```sh
gradle :app:assembleDebug :app:testDebugUnitTest
```

## Rust arm64-v8a ABI build (integration stub)

The `wiki-ffi` crate now produces both an `rlib` and an Android-loadable
`cdylib`. Install the Android NDK, Rust's `aarch64-linux-android` target
for the pinned root Rust toolchain, and export `ANDROID_NDK_HOME`.

```sh
rustup target add aarch64-linux-android
export ANDROID_NDK_HOME="$HOME/Android/Sdk/ndk/<installed-version>"
cd android
gradle :app:buildRustArm64
# Equivalent: bash scripts/build-rust-android.sh
```

The opt-in task uses NDK clang for API 26 and copies the output to
`app/src/main/jniLibs/arm64-v8a/libwiki_ffi.so`. That directory is ignored
by Git. The task deliberately does not run on ordinary `assembleDebug` yet.

`RUST_ANDROID_ABIS` selects ABIs (default `arm64-v8a`; add `x86_64` for the
emulator, which needs `rustup target add x86_64-linux-android`). The
[Android Rust ABI qualification workflow](../.github/workflows/android-native-abi.yml)
cross-compiles `wiki-ffi` for arm64 with Android NDK 27.2.12479018 and API 26
and verifies the ELF target. Normal debug APK assembly does not build Rust.

### Shared Rust bridge (MOB-001)

`wiki-ffi` exports a Kotlin-callable API through UniFFI 0.31 proc macros:
`OfflineLibrary` installs `FWPACK02` packs into the one library database (ADR 0012; there is no active pack), and searches and opens articles through the shared verified offline reader (no network).
Per the owner decision of 2026-11-13, `wiki-ffi` alone relaxes the workspace
`unsafe_code = "forbid"` to `"deny"` so UniFFI's generated scaffolding compiles;
hand-written `unsafe` is rejected by `scripts/test_ffi_unsafe_boundary.py`.

The generated bindings are committed at
`app/src/main/java/uniffi/wiki_ffi/wiki_ffi.kt`, so the app compiles without a
Rust toolchain. Regenerate them after changing the Rust exports:

```sh
bash android/scripts/generate-uniffi-kotlin.sh   # or: gradle :app:generateUniFfiKotlin
```

This builds the host `wiki-ffi` library and runs the workspace-pinned
`tools/uniffi-bindgen` in library mode with formatting disabled, so output is
deterministic; CI fails if the committed bindings drift. App code uses the
coroutine wrapper `org.foundationlibrary.reader.rust.RustOfflineLibrary`, which runs
every call on `Dispatchers.IO`, refuses main-thread calls, and surfaces typed
`LibraryException`s. The bindings load `libwiki_ffi.so` through JNA, so a call
fails at runtime unless the library was built into `jniLibs`.

The [Android FFI bridge workflow](../.github/workflows/android-ffi-bridge.yml)
builds the x86_64 library, checks binding drift, and runs the instrumented test
`RustOfflineLibraryTest` on an API 35 emulator. It installs the committed
`FWPACK02` fixture pack `fixtures/synthetic/wpack/android-sample.wpack` (the test copies it to `android-sample-v2.wpack`), then searches
and opens articles through Rust. A physical-device run is still required for
MOB-001.

The app has native Compose **Settings** categories, System/Light/Dark appearance, a **Work offline** preference and an opt-in reading-history consent preference. Settings and Chat state are described by the app's own Settings pages (see `PrivacyNetworkSection.kt` for the network disclosures) rather than here.

**Network and privacy.** The reader WebView has JavaScript, DOM storage, file/content access and mixed content off (`ReaderWebViewPolicy.kt`). Installed-pack articles load nothing from the network. A live Wikipedia page can be opened only while Work offline is off, and its images then load from Wikimedia's image hosts only (`ArticleReader.kt`). The manifest itself requests no INTERNET permission; it is merged in from the rustls-platform-verifier AAR (`app/build.gradle.kts`) and used for explicit pack downloads, audio/video streaming, live pages and AI requests. AI chat sends nothing until the person reviews a request and chooses Send. Nothing the app keeps (library, saved articles, bookmarks, history, chats, settings) is included in Android backup or device-to-device transfer (owner decision 2026-12-20; `res/xml/data_extraction_rules.xml`, `BackupExclusionTest`, `ManifestBackupTest`); API keys live in `noBackupFilesDir`.

The historical scoped qualification reports for the earlier shell are in the dated documents under `docs/` (for example `MOB_002_004_ANDROID_OFFLINE_SETTINGS_SHELL_2026-10-28.md`); they describe the shell as it was then.
