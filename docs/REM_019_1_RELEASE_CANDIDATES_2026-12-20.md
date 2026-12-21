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

The owner approved installing the candidate APK over their everyday app on the Galaxy A54 (SM-A546E, Android 17). Data was kept with `adb install -r`, with the same package and the same release key.

- **Before:** the app (0.1.0, from an earlier build that day) listed 75 installed packs, 49 article packs and 26 image volumes, all "Text and images installed". Library on the SD card: 30 GB of offline data. No bookmarks or saved history (history recording off).
- **Install:** "Success" at 23:22:47; `firstInstallTime` is unchanged (2026-12-04), so it was an update, not a fresh install.
- **After:**
  - Pack list: the same 75 pack names and versions; the before and after lists match exactly. None shows missing, unavailable or damaged.
  - Cold starts (`am start -W` after `force-stop`): 934, 649 and 557 ms.
  - Offline read: in Packs mode, "Photosynthesis" returned results from four packs. The article opened at revision 1379238357 ("offline copy") with its figure, in dark mode.
  - Image viewer: dark page around the image, with the image on its white backing (`86a944e4`).
- **Not covered:** the owner has no saves or bookmarks, so preserving those was not exercised on this device. The remediation tests cover it on the host, and on the `.remtest` app in REM-008.4 and REM-009.3.

## Windows and macOS packages (CI)

- **Built by** the `Desktop Windows and macOS` workflow, run 50755755865 (manually started, `workflow_dispatch`) on `7a8e20eb`. All four jobs succeeded.
- **Downloaded** from the run's artifacts. Each artifact's `SHA256SUMS` checks out with `sha256sum -c`.

| File | Size | SHA-256 |
|---|---|---|
| `Foundation Library_0.1.0_x64-setup.exe` (NSIS) | 48,697,910 B | `8a0b569e34899d913ffd7cfeae8eaac4590525a5b20d8d3c5661643a5c37842a` |
| `Foundation Library_0.1.0_aarch64.dmg` | 54,359,366 B | `0cb62cd0fb6358a69589cb7cf6d8144a6776a2e899b96866cf0a51caefe0f275` |

**Contents** (unpacked with 7-Zip)
- **Windows:** `foundation-library-desktop.exe` (PE32+ x86-64 GUI, 30.1 MB), `models/all-minilm.gguf` and `licenses/OFL-STIX-Two-Math.txt`.
- **macOS:** `Foundation Library.app`, which holds:
  - an arm64 Mach-O binary of 34.7 MB;
  - `Info.plist` with bundle id `org.foundationlibrary.reader`, version 0.1.0, minimum macOS 11.0;
  - `Resources/models/all-minilm.gguf` and `Resources/licenses/OFL-STIX-Two-Math.txt`.
- **Search model:** both copies are byte-identical to the repository model (`797b70c4edf85907…`).

**Signing**
- The Windows executable has no Authenticode signature: its certificate table is empty.
- The macOS app is not notarized and has no Developer ID signature.
- On first launch, Windows SmartScreen and macOS Gatekeeper will warn. Whether to buy code-signing certificates, or to ship unsigned and document the first-launch steps, is the owner's decision under REM-019.4 and REM-019.5.

**Launch checks:** the workflow's `desktop` jobs launch the app on Windows Server 2022 and macOS 15 and pass. They launch a development build, not these installers, and nothing here ran the installers themselves.

## Library format diagnostics and upgrade

- **Newer format (`a5857fc5`).** A library database written by a later app version (`user_version` above 6) was reported as `Corrupt`. The app API turned that into `VerificationFailed`, so both apps would have said the library "failed verification", and desktop's fallback would have said "request was not valid".
  - It is now `NewerLibrary { version }` in the store and `LibraryNeedsNewerApp` in the app API. Both apps say: "Your offline library was saved by a newer version of Foundation Library. Update the app to open it. Nothing was changed."
  - Tests:
    - `a_library_from_a_newer_app_is_named_and_left_untouched`: the database bytes are unchanged after the refused open;
    - the app API mapping test;
    - desktop `message` tests;
    - Android `PackErrorMessageTest`, which checks the message is named and not reported as an unexpected error.
- **Previous format.** `a_library_in_the_previous_format_upgrades_keeping_its_packs` opens a library left at format 5 (no image-volume map) with an installed pack. It upgrades to 6 in place; the pack stays installed and searchable, and the map table is added. The test passed on its first run, so this is a regression guard, not a fix.

## Candidates rebuilt from `272b856d` (2026-12-21)

Built from a clean worktree at `272b856d` (detached; `git status` showed no tracked changes), so no uncommitted work could enter them. This head includes `a5857fc5` (the newer-library message) and `65af1471`. CI on `272b856d`: Rust workspace, Platform shells, Android FFI bridge and Android install smoke all passed (runs 50758118124, 50758118086, 50758118253, 50758118205).

| File | Size | SHA-256 |
|---|---|---|
| `app-release.apk` | 92,904,915 B | `bb14216fa8b1fb91b7ee17468c02e863345241a1182997cc660cc7a77e68650b` |
| `Foundation Library_0.1.0_amd64.AppImage` | 148,273,656 B | `5ae780ad6c6fb08fac8775057487b46db06a0da731df3f19f022b2c8add30a2f` |
| `Foundation Library_0.1.0_amd64.deb` | 55,448,004 B | `fcbf3d64160d78e1d024a7f70508a6f7b68db61d53b1b42e55163f9cbdddcada` |

**Checks**
- APK: v2 signature verified, one signer, certificate SHA-256 `4b4687ed9f1766dddffaf167b8380512589f29beeaf0cd462098808382ec8889` (the release key). Package `org.foundationlibrary.reader` 0.1.0 (code 1), minSdk 26, targetSdk 35, `arm64-v8a` only.
- APK contents: `assets/all-minilm.gguf` is byte-identical to `models/all-minilm.gguf` (`797b70c4edf85907…`). The eight fonts (Literata ×4, Inter ×3, STIX Two Math) and `raw/ofl_literata`, `raw/ofl_inter`, `raw/ofl_stix_two` are present (checked with `aapt2 dump resources`, since release resource file names are shortened).
- .deb: package `foundation-library` 0.1.0 amd64, depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`, installed size 81,665 KiB. The bundled model is byte-identical, `licenses/OFL-STIX-Two-Math.txt` is present, and `ldd` reports no missing libraries.
- Start-up from this AppImage is in `REM_017_4_STARTUP_MEASUREMENTS_2026-12-21.md`.
- Not installed on the A54: the phone still runs the `86a944e4` APK. Installing this one needs the owner's approval.

## Still open for REM-019.1

- **Run the installers:** install the NSIS and .dmg packages on real Windows and macOS machines and start them. Nothing here has executed them.
- **Desktop update on a real library:** run the next candidate package over an existing desktop library that has packs. The format upgrade itself is covered by the host test above.
- **Code signing for Windows and macOS:** an owner decision (see Signing).
- **Rebuild again from the final release head.** The `272b856d` candidates include `a5857fc5`. Later commits (for example `98f7c3a6`, which moved desktop install code into helper functions) are not in them.
