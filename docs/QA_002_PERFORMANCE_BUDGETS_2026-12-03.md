# QA-002 — measured performance and budgets (2026-12-03)

Code: `a503965c`.
- **`crates/wiki-ffi/examples/perf_probe.rs`:** times the library's core operations as the apps call them: install a `.wpack` (full verification), activate it (verified open), search, and open articles for display.
- **`crates/wiki-ffi/tests/performance_budgets.rs`:** the regression check.

## Hardware

| | Device | CPU | Memory | Storage |
|---|---|---|---|---|
| Phone | Samsung Galaxy A54 (SM-A546E), Android 16 | Exynos 1380 (`s5e8835`), 8 cores | 5.3 GB | internal UFS and a 64 GB exFAT microSD card |
| Desktop | development laptop, Linux | AMD Ryzen 7 5825U, 16 threads | 27 GB | NVMe SSD |

**Pack:** `simplewiki-sample-images`, 10 Simple English articles with their images: an 18.6 MB `.wpack`, 19.1 MB installed, the largest article 0.9 MB of HTML. Each search is one of 10 fixed words, repeated 20 times (200 searches), followed by opening the top hit (200 opens).

## The core, release build (`perf_probe`), three runs each

| | Desktop | A54 internal | A54 card |
|---|---|---|---|
| Install (verify, stage, index check) | 278–293 ms | 716–883 ms | 5.4–5.9 s |
| Activate (verified open) | 34–38 ms | 89–107 ms | 0.19–0.51 s |
| Search p50 / p95 | 4.2–4.3 / 4.8–6.0 ms | 10.5–10.6 / 11.7–12.0 ms | 18.1–18.5 / 24.2–24.5 ms |
| Article open p50 / p95 | 10.3–10.5 / 52–54 ms | 16.8–16.9 / 87 ms | 19.2–19.9 / 97–99 ms |
| First article open | 10.3–10.6 ms | 17.6–26.5 ms | 26–74 ms |
| Peak memory (core alone) | 21–22 MB | 22 MB | 22 MB |

- **The card:** writing to the card (exFAT through Android's FUSE layer, MOBPACK-004) makes installing about 7 times slower than internal storage. Reading costs less: search 1.7 times, article open 1.15 times.
- **Article open p95:** this is the 0.9 MB article, sanitised for display on every open.
- **Thermal:** the phone's thermal status stayed 0 (none) throughout.

Run it with `cargo run --release -p wiki-ffi --example perf_probe -- <pack.wpack> <empty-dir> [rounds]`. On the phone, cross-compile for `aarch64-linux-android` and run it from `/data/local/tmp` (see LOCAL-003 for the toolchain).

## The Android app on the A54 (debug build)

- **Cold start** (`am start -W -S`, five runs, library on the card): 1,521, 1,315, 1,228, 1,340 and 1,277 ms to the first frame, a median of **1.32 s**. This is the debug APK; a release build is expected to be faster.
- **Rendering and scrolling** the Moon article (`dumpsys gfxinfo`, 12 swipes):
  - 487 frames, 2 janky (**0.41%**).
  - Frame time **12 ms** at p50, 19 ms at p90 and p95, 21 ms at p99; GPU 3 ms at p50.
- **Memory** (`dumpsys meminfo`, PSS): **231 MB** after start, **274 MB** after opening and scrolling the article (RSS 328 and 380 MB).
- **Disk:**
  - The debug APK is 159 MB. It carries the bundled embedding model (46 MB), a test chat model and native libraries for two ABIs.
  - The library on the card is 584 MB, of which 550 MB is the downloaded 0.8B chat model and the rest three image packs.
- **Local inference** (LOCAL-003, same device and model, Qwen3.5-0.8B Q4_0 with the dot-product build):
  - A cited answer takes a median of **26.1 s** (range 9–67 s) over the 100 RAG-003 questions.
  - The thermal status stayed normal.

## Pack build and update

- **Building a pack** is dominated by reading the dump member and fetching each rendered article and its images from Wikimedia.
  - For 9 Simple English articles (PUI-004, UPD-003): one pass over the 485 MB dump member, then 2.8 MB downloaded.
  - A 9-article build finished in minutes. A debug-build dump read once took 19 minutes, so builds use the release CLI.
  - Builds are not budgeted: their time depends on Wikimedia's servers and the network.
- **Category resolution on enwiki** (PACK-005): 19 minutes and 1.5 GB of memory per run over the 7.1 GB of tables.
- **An update** (UPD-002) is a resumable download followed by the same install as above. It runs at the measured install speed plus the download time.

## Budgets and the regression check

`performance_budgets` (`wiki-ffi`) builds a synthetic **500-article** pack, the builder's pack cap, with about 60 paragraphs per article. It installs and activates it through the app's library object, then runs 50 searches and 50 article opens.

In a debug build on the desktop, three runs measured:

| | Measured | Budget |
|---|---|---|
| Install | 2.05–2.08 s | 20 s |
| Activate | 0.63–0.78 s | 8 s |
| Search p95 | 8.8–9.4 ms | 100 ms |
| Article open p95 | 8.6–9.2 ms | 100 ms |

- **What the budgets catch:** they are set about ten times the debug measurements, so a slower CI runner passes. A change that makes these operations scale badly fails: re-verifying the whole pack on each search, or a scan where an index lookup belongs.
- **Where it runs:** in the Rust workspace CI job on every push.

**Budgets for users,** from the release measurements above, at least on the A54-class phone:
- Search answers within **25 ms**, even from the card.
- An article opens within **100 ms** at p95, even a 0.9 MB one.
- The reader scrolls with under **1% janky frames**.
- The app reaches its first frame in about **1.3 s** from a cold start (debug build).

## CI

`a503965c`: [Rust workspace 47209336272](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47209336272) (runs `performance_budgets`), [Platform shells 47209336347](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47209336347), [Android Rust ABI qualification 47209336418](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47209336418) and [Pack inputs on Windows and macOS 47209336308](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47209336308) passed.

[Android FFI bridge 47209336251](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47209336251) **passed on its third attempt** with `OK (70 tests)`. The two earlier attempts failed:
- First attempt: `StreamedDraftUiTest.anUnreachableModelServerIsReportedBesideTheQuestion` timed out after 30 s.
- First rerun: `ReaderRestoreUiTest.recreationReturnsToTheSameArticleAtTheSameScrollPosition` failed instead.
- The commit changes no Android code, and the workflow builds only the `wiki-ffi` library, not its examples or tests. The workflow passed on the previous eight heads.

**Follow-up:** these two emulator UI tests are worth watching for flakiness. Both wait on timing: a 30 s error wait, and scroll restoration after recreation.

## Not yet

- **A release APK** was not measured; the cold start above is the debug build's.
- **Device-level regression checks** (cold start, frame times) are not automated: there is no device in CI. The core budgets above are, and the commands above repeat the device measurements.
- **Desktop app start-up and WebView rendering** were not measured separately from the core.
