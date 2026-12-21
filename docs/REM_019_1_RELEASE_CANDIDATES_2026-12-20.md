# REM-019.1: release candidate builds (2026-12-20)

This records the first v0.1 release-candidate builds: the Linux desktop packages and the signed Android release APK. **REM-019.1 stays open.** The Windows and macOS packages, the update-preservation check on a real install, and format diagnostics are still to do (see "Still open").

## Linux desktop packages

- **Source:** `cea0d4d2`. During the build, only an unused function was deleted from `wiki-store` (it shipped as `75196eb1`); behaviour is unchanged.
- **Build:** `npm run tauri -- build --bundles appimage,deb` on Debian 13 x86_64, Rust 1.90.0 for the app. It took 9 min 35 s.

| File | Size | SHA-256 |
|---|---|---|
| `Foundation Library_0.1.0_amd64.AppImage` | 148,277,752 B (141.4 MiB) | `9fb45d6fff51d5c031988de57c84f646668dddb576e0b1e986841d36dd127948` |
| `Foundation Library_0.1.0_amd64.deb` | 55,459,246 B (52.9 MiB) | `3c988cac185d0f2e77efd6651ce383cbf1187e0a2882613ae765bd1b64411398` |

**Checks**
- The .deb control file reads: package `foundation-library` 0.1.0, amd64, depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`, installed size 81,660 KiB.
- The .deb contents:
  - `/usr/bin/foundation-library-desktop`;
  - `/usr/lib/Foundation Library/models/all-minilm.gguf`, which is byte-identical to `models/all-minilm.gguf` (SHA-256 `797b70c4edf85907…`);
  - `/usr/lib/Foundation Library/licenses/OFL-STIX-Two-Math.txt`;
  - the desktop entry and the 32, 128 and 256 px icons.
- `ldd` on the unpacked binary reports no missing libraries.
- **First run.** The AppImage ran in a virtual display (Xvfb, 1400×1000) under its own session bus, with `HOME` and every `XDG_*` folder pointed at an empty test folder.
  - The window appeared 3.1 s after launch.
  - The reader page drew with the edition picker, search, Work offline (off) and the ✦ button clear of the content.
  - The app created its data folder `org.foundationlibrary.reader` inside the test data folder and nothing outside it.
  - The app was closed by its process ID.
- The .deb was unpacked and inspected, not installed, since installing needs root. It holds the same binary as the AppImage.

## Android release APK

- **Source:** `86a944e4`, a clean tree. The temporary `.remtest` suffix was not in `build.gradle.kts`.
- **Build:** `FOUNDATION_ANDROID_SIGNING=<release properties> gradle :app:assembleRelease` with JDK 17.

| File | Size | SHA-256 |
|---|---|---|
| `app-release.apk` | 92,904,987 B | `76ba24e73ed88dadb7317d05c920d1fc5e4841b8a548ca29c00588b37fe76302` |

**Checks**
- **Package:** `org.foundationlibrary.reader`, versionCode 1, versionName 0.1.0. minSdk 26, targetSdk 35, compileSdk 35. Native code: `arm64-v8a` only.
- **Signing (`apksigner verify -v --print-certs`):** APK Signature Scheme v2, one signer. Certificate SHA-256 `4b4687ed9f1766dddffaf167b8380512589f29beeaf0cd462098808382ec8889`, the pinned release certificate (REL-002).
- **Native libraries:** `libwiki_ffi.so` and `libwiki_ffi_dotprod.so` (about 18.8 MB each), `libjnidispatch.so` and `libandroidx.graphics.path.so`.
- **Assets:** `assets/all-minilm.gguf` is byte-identical to the repository model.
- **Fonts:** Literata (regular, bold, italic, bold italic), Inter (regular, medium, semibold) and STIX Two Math, with the licences `raw/ofl_literata`, `raw/ofl_inter` and `raw/ofl_stix_two`.

## Update preservation on the A54 (owner-approved)

The owner approved installing the candidate APK over their everyday app on the Galaxy A54 (Android 15). Data was kept with `adb install -r`, with the same package and the same release key.

- **Before:** the app (0.1.0, from an earlier build that day) listed 75 installed packs, 49 article packs and 26 image volumes, all "Text and images installed". Library on the SD card: 30 GB of offline data. No bookmarks or saved history (history recording off).
- **Install:** "Success" at 23:22:47; `firstInstallTime` is unchanged (2026-12-04), so it was an update, not a fresh install.
- **After:**
  - Pack list: the same 75 pack names and versions; the before and after lists match exactly. None shows missing, unavailable or damaged.
  - Cold starts (`am start -W` after `force-stop`): 934, 649 and 557 ms.
  - Offline read: in Packs mode, "Photosynthesis" returned results from four packs. The article opened at revision 1379238357 ("offline copy") with its figure, in dark mode.
  - Image viewer: dark page around the image, with the image on its white backing (`86a944e4`).
- **Not covered:** the owner has no saves or bookmarks, so preserving those was not exercised on this device. The remediation tests cover it on the host, and on the `.remtest` app in REM-008.4 and REM-009.3.

## Still open for REM-019.1

- **Windows and macOS packages** (NSIS, .dmg) from the same candidate. The CI desktop workflows build them; their artifacts need the same checks.
- **Desktop update preservation:** run the candidate package over an existing desktop test library.
- **Stable paths and format diagnostics:** a candidate opening a library from an older or newer format should report the difference clearly, not fail without saying why.
