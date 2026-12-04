# REL-001 — desktop packages and clean-install acceptance (2026-12-04)

Code: `efedb529`, with the macOS and CI follow-ups `49b02206`, `85e6b310` and `24b0100e`.

## The owner's decisions (2026-12-04)

- **Packages:** Linux **AppImage** and **.deb**, a Windows **NSIS installer**, and a macOS **.dmg**.
- **Code signing:** **unsigned** for v0.1.
  - On first launch, Windows SmartScreen and macOS Gatekeeper warn; on macOS the user chooses right-click › Open.
  - Users check the published SHA-256 instead.

## The build

**`desktop/src-tauri/tauri.conf.json`:**
- Bundling is on, with targets `appimage`, `deb`, `nsis` and `dmg`.
- Package metadata: publisher, the Education category, and short and long descriptions.
- The bundled embedding model is a resource, as before.

**`desktop/package.json`:** `tauri build` refused to run while the crate (2.12.6) and the JavaScript packages (`@tauri-apps/api` 2.8.0, CLI 2.8.4) were on different minor versions. They are now aligned: `@tauri-apps/api` 2.12.5 and `@tauri-apps/cli` 2.12.6. The frontend tests and the license audit (71 packages) pass.

**Stable data paths:**
- The packaged app uses the platform's per-app data folder for identifier `org.foundationlibrary.reader`, the same as the development build:
  - Linux: `~/.local/share/org.foundationlibrary.reader`
  - Windows: `%APPDATA%\org.foundationlibrary.reader`
  - macOS: `~/Library/Application Support/org.foundationlibrary.reader`
- It reads the embedding model from its bundled resources.

## Linux, built and clean-install tested here

**Build:** `npm run tauri -- build --bundles appimage,deb` on Debian 13 (x86_64).

| Package | Size | SHA-256 |
|---|---|---|
| `Foundation Library_0.1.0_amd64.AppImage` | 140 MB | `36d747b87d0629dc603d39b5923b1469fee85ed790a62453792c85b883ac7d8a` |
| `Foundation Library_0.1.0_amd64.deb` | 52 MB | `ded93f95186d52cfacbc21a792578c5b8f1f3aeaf8dcd5e2aac33b473c6d0dc6` |

**Setup:**
- The AppImage ran in a virtual display (Xvfb) with its own session bus, and `HOME` pointed at an empty folder: a first run with no data.
- The owner's real app data was not touched.
- The app was driven by keyboard, mouse and its accessibility tree (AT-SPI).
- The .deb was built but not installed, since that needs root. The AppImage contains the same binary.

| Step | Result |
|---|---|
| Fresh install | It starts; every control on the start screen is named. On first use it creates `~/.local/share/org.foundationlibrary.reader` and nothing else. |
| Settings and back | Settings opened by keyboard; a page and back to the list; back to the reader. Focus returned each time to the control that opened it. |
| Import | Settings › Wikipedia & Offline Data › Import, through GTK's file dialog. The science sample pack showed "Custom — integrity verified" in the review, installed and activated. *Moon* read offline (Work offline, Simple English), with focus on its heading. |
| Build | A blank definition (simplewiki, dump 2026-11-01, titles Moon, Tide, Sun), saved. Source Data imported the 488 MB dump member through the file dialog ("its SHA-256 matched"). Estimate and build: **3 articles, 13 images, 2.1 MB, in about 4.3 minutes** (one pass over the dump, 2.4 MB downloaded). |
| Export | Export .wpack through the save dialog. The file is byte-identical to the built pack (`a755d378…`). Inspect and install put it through full verification; it installed and activated, and *Tide* read from it. |
| AI | Settings › AI Assistant: a local Ollama profile at `http://127.0.0.1:11434` (a tunnel to the owner's model machine). Discover listed its models, and `qwen3.5:2b` was saved. On the pack's *Tide*: the request review named the destination, model and six passages. Send gave a cited answer in under a minute, with [1] and [2] from the Introduction and [3] from *Two tides a day*. |

### Found and fixed

| Problem | Fix |
|---|---|
| Desktop chat failed with "Error: Invalid chat data" on any article with sections. The parser accepted only lead-section block IDs (`wkb:…:b0`), but passages from sections carry their section path (`wkb:simplewiki:56178:10845589:2:3:b0`). The earlier test packs had lead-only articles. | The parser accepts the section path, up to 64 levels deep (`wiki_model`'s `MAX_SECTION_DEPTH`), and heading paths of the same depth. A test with real section IDs failed before the fix. The rebuilt AppImage answered as above. |
| The Pack Builder's buttons used WebKitGTK's default grey styling, with a clipped shadow, in the light theme | They use the theme's surface, text and border colours, plus a focus ring and a disabled state |
| `tauri build` refused to run (the version mismatch above) | Versions aligned |

### Recorded, not changed

- **Two out-of-date texts:**
  - The reader's start page still says "Official pack downloads and some settings are still in development on the desktop". The Pack Builder has had an Official Packs tab since UPD-002. This is the owner's copy to reword.
  - Settings › AI Assistant says that with Work offline on, "Localhost and LAN connections are disabled". Discovery is indeed refused then, but a chat question still went to the local server. Either the text or the rule should change: an owner decision.
- **A crash under test tooling only:** the WebKit web process crashed twice when the test script set accessibility focus on the action menu's Chat item through AT-SPI. Mouse and keyboard, including Enter on that item, never crashed it. A live Orca session belongs with the owner's screen-reader check (QA-001).
- **Layout:** in Settings › AI Assistant the "Profile name" label sits at the end of the profile buttons' row.

## Windows and macOS, in CI

The `package` job of `desktop-windows-macos.yml` runs on `windows-2022` (NSIS) and `macos-15` (dmg). For each platform it:
- builds the package with `npm run tauri -- build --bundles <kind>`;
- installs it the way a user would:
  - Windows: the setup program runs silently, per user;
  - macOS: the disk image is mounted and the app copied out;
- checks the bundled embedding model's SHA-256;
- launches the installed app, which must still be running after 20 seconds;
- lists its data folder;
- keeps the package with a `SHA256SUMS` file as a 30-day artifact.

### Found and fixed on macOS

- **Deployment target:** `tauri build` sets Tauri's default deployment target, macOS 10.13. llama.cpp needs `std::filesystem` (10.15), so it failed to compile. The app now declares `minimumSystemVersion` 11.0, which every Apple Silicon Mac meets (`49b02206`).
- **Link error:** with a deployment target older than the SDK, clang compiles ggml-metal's `@available` checks into calls to `__isPlatformVersionAtLeast`. That function lives in clang's runtime library, which rustc's link line leaves out, so linking failed. The patched `llama-cpp-sys-2` build script now links `libclang_rt.osx.a` for `*-apple-darwin` targets, found with `xcrun clang --print-resource-dir` (`85e6b310`; see `third_party/README.md`). Plain `cargo build` targets the SDK's own version, which is why the existing macOS build job never hit this.
- **The CI check:** it required the data folder to exist right after launch. The app creates it on first use, and in one Windows run it had not yet done so. The check now reports the folder instead of requiring it (`24b0100e`).

### The packages CI built and install-tested at `24b0100e`

| Package | SHA-256 | Install check |
|---|---|---|
| `Foundation Library_0.1.0_x64-setup.exe` (Windows, NSIS) | `6894e401939041cbf142a135b7f67fa1e595ca65c34c938d3f8624998e1f7062` | Silent per-user install to `%LOCALAPPDATA%\Foundation Library\`; launched and running after 20 s; model verified; data folder `%APPDATA%\org.foundationlibrary.reader` created |
| `Foundation Library_0.1.0_aarch64.dmg` (macOS, Apple Silicon) | `625cdd20c901855dbb961871cbe69559fe5712d7bd5548c6bfe27a3a7b382503` | Mounted, app copied out; launched and running after 20 s; model verified; data folder `~/Library/Application Support/org.foundationlibrary.reader` created |

They are kept as the run's `foundation-library-nsis` and `foundation-library-dmg` artifacts, with `SHA256SUMS`, for 30 days.

**The Linux packages:** built from `efedb529`. The later commits change only macOS settings, a macOS-only branch of the patched build script and CI, so the Linux binary's code is the same at `24b0100e`.

## Not yet

- **Publishing:** no GitHub release, so no published checksum beyond the CI artifacts and this document. Publishing needs the owner's go-ahead.
- **Signing:** unsigned, by decision.
- **Interactive checks on Windows and macOS:** none past launch. The import/build/export/AI acceptance above ran on Linux.

## CI

**Earlier runs of Desktop Windows and macOS:**
- `efedb529`: the Windows package passed; macOS failed to compile (deployment target).
- `49b02206`: Windows passed; macOS failed to link.
- `85e6b310`: macOS passed; Windows failed only the over-strict data-folder check.

**`24b0100e` (exact head):**
- [Desktop Windows and macOS 47323232246](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47323232246) passed, all four jobs: the native build and tests, and the package, install and launch on each of `windows-2022` and `macos-15`.
- [Rust workspace 47323232092](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47323232092) and [Platform shells 47323232063](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47323232063) passed.

**`85e6b310`:**
- [Desktop launch smoke 47320319166](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47320319166) passed. It runs the Linux desktop build, and nothing it covers changed afterwards.
- [Android FFI bridge 47320319146](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47320319146) and [Android Rust ABI qualification 47320319049](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47320319049) passed, covering the third-party build script change.
