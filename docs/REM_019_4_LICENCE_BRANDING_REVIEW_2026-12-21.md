# REM-019.4 — licence and branding review (2026-12-21)

Scope: the licence and branding part of REM-019.4 for a v0.1 release. Key custody, rotation, backup and release signing are **not** covered. REM-019.4 stays unchecked. This is an engineering review, not legal advice.

## Open-source dependencies

| Item | Obligation | Where it is met | Gap | Owner decision |
|---|---|---|---|---|
| Rust crates, workspace (297 packages) | Licence allowed by policy; notices with binaries | `scripts/check_dependency_licenses.py`; `third_party_notices.txt`; Settings › About › Open-source licences on both apps | Before: no notices shipped, and the gate never ran in CI (only its unit test). Fixed | — |
| Rust crates, desktop (631) | Same | Same | Before: not checked at all; eight licence expressions were outside the list. Fixed | 4 |
| npm (desktop) | Same | `npm run audit:licenses` (CI, all 71 installed); notices list the production packages | Fixed (notices) | — |
| Android/Gradle libraries (99, Apache-2.0; JNA used under Apache-2.0; rustls-platform-verifier MIT OR Apache-2.0) | Same | `android/runtime-dependencies.txt`, checked by `checkThirdPartyNotices`; notices | Fixed (notices) | — |
| llama.cpp, ggml, its vendored code and llamafile kernels | MIT notices | `third_party/README.md`; notices, "Native code" | Fixed (notices) | — |
| Zstandard (C), libffi (in JNA), Rust standard library | BSD/MIT/Apache notices | Notices, "Native code" | Fixed. The libffi holder line is written in the generator, not read from JNA's binary | — |
| bzip2 (`libbz2-rs-sys`, `bzip2-1.0.6`) | Retained notice and disclaimer (`BZIP2_LICENSE_NOTICE.md`) | Notices, "Rust crates" | Fixed | — |
| MPL-2.0 crates (UniFFI, selectors, cssparser and others) | Licence text and where to get the source | Notices: text plus a crates.io source link for each | Fixed. They are used unmodified | — |
| System libraries inside the desktop AppImage (WebKitGTK, GTK and others, LGPL) | LGPL notices, licence text, source offer | Nowhere | **Open.** The set is chosen by the build host's packages. The `.deb` only depends on them | 5 |
| Windows installer (WebView2 bootstrapper), macOS `.dmg` | Microsoft's redistribution terms | Not reviewed | **Open**, no built artifact examined | 5 |

The notices file is generated, deduplicated by wording and covers every platform, so it names some components a given build does not contain.

## Models and fonts

| Item | Obligation | Where it is met | Gap | Owner decision |
|---|---|---|---|---|
| all-MiniLM-L6-v2 (bundled, Apache-2.0) | Licence copy and attribution | About on both apps; notices, "Model and fonts" (licence text now shipped) | The bundled file is Ollama's GGUF conversion; the licence relies on the upstream model card, not re-read in this review | — |
| Qwen3.5 0.8B and 2B (downloaded by the user from Hugging Face, Apache-2.0 per ADR 0011) | The app does not redistribute them; state licence and source | `wiki-local-model/src/catalog.rs`; Android on-device model cards show both | The licence link is not shown; the 2B file is a third-party conversion (unsloth). Desktop offers no download | — |
| Literata, Inter (Android), STIX Two Math (both), OFL 1.1 | Copyright and licence with the font; not sold alone | `res/raw/ofl_*.txt`, desktop bundle resource, About credits, and now the in-app notices | Fixed (texts can now be read in the apps) | — |

## Wikipedia and Wikimedia content and marks

| Item | Obligation | Where it is met | Gap | Owner decision |
|---|---|---|---|---|
| Article text, offline (CC BY-SA 4.0; GFDL is an alternative a reuser need not take) | Credit, licence link, source, note of changes | End of every article (`wiki-source/src/attribution.rs`): pack's licence, exact revision, history | — | — |
| Article text, live | Same | `online_reader_document`: title, revision, history, licence name | The licence is named but not linked, and changes (sanitising, restyling) are not stated | 6 |
| Images, offline | Per-file creator, licence, source, changes | Article credits and pack "Licence and credits"; images without a licence are left out | Image licences are names, not links; the file page link leads to the licence | 6 |
| Images, live | Same | One line: each image's licence is on its Commons page | No per-image credit; some files are on a language wiki, not Commons | 6 |
| Audio and video (streamed, not packed) | Credit and licence | Not reviewed beyond the article's attribution section | **Open**: the player was not checked for a credit or file-page link | 6 |
| Maps | ODbL credit for OpenStreetMap data | Drawn map credit (`map_render.rs`) | — | — |
| Desktop About text on images | Accurate statement | `SettingsPages.tsx` | Says image licences are "shown on their Wikimedia pages"; Android says they are shown in the app. The desktop also has in-article and per-pack credits, so it understates. Wording not changed | 7 |
| Wikimedia trademarks and logos | Descriptive use only, no implied endorsement, no logos | App name "Foundation Library", "FL" icon; non-affiliation in About, articles and README. No Wikimedia logo or puzzle globe found | "Foundation" can be read as the Wikimedia Foundation; "official packs" means ours but does not say whose | 2 |
| Package text | Same | `tauri.conf.json` descriptions say "Offline Wikipedia reader…" | No non-affiliation line in the package descriptions; no store text exists yet | 3 |
| Internal names | Same | — | The repository name, download URL, User-Agent and signing prefixes contain `foundation-wikipedia` (README says some change before the first public release; the signing prefixes are part of the file format) | 2 |
| Published packs and catalog (GitHub Releases) | Licence stated with the content | Inside each pack manifest and in the app | Release page text not reviewed (no network) | 3 |

## The project's own licence

| Item | Obligation | Where it is met | Gap | Owner decision |
|---|---|---|---|---|
| Licence of this code | One clear statement with full texts | `LICENSE` (Apache-2.0 text); workspace `Cargo.toml` says `MIT OR Apache-2.0` | **Open**: no MIT text; the desktop crate and `package.json` state no licence | 1 |
| Copyright holder and headers | Not required by Apache-2.0, recommended | None found | No copyright line, no `NOTICE`, no per-file headers | 1 |
| Shipping our own licence | Recipients get the licence | Not in either app or the desktop bundle | **Open** | 1 |

## Fixes made

Tests first (`734e5464`, `test(rem-019)`), then the fix:

- `scripts/generate_third_party_notices.py` writes `android/app/src/main/assets/third_party_notices.txt`. It fails on a component with no usable licence text or an unreviewed Android group.
- Both apps show the file in Settings › About › Open-source licences; the desktop bundle also carries it as `licenses/third_party_notices.txt`.
- Drift checks: `test_generate_third_party_notices.py` (every crate of both lockfiles, every listed Android library), `thirdPartyNotices.test.mjs` (the npm production closure), Gradle `checkThirdPartyNotices` (the list equals the release classpath). None of them notices a changed licence text for an unchanged name and version, or a changed font or model notice: re-run the generator.
- `check_dependency_licenses.py` now checks both lockfiles and runs in the Rust workflow. The added expressions are choices or combinations of licences already allowed for Rust or npm; our own desktop crate is exempt until decision 1.

Not verified: neither new screen has been looked at in a running app (no device used, no desktop window opened), and no desktop package was built.

## Owner decisions

1. **Project licence**: `MIT OR Apache-2.0` (add an MIT text) or Apache-2.0 only (change `Cargo.toml`)? Name the copyright holder, and say whether to add a `NOTICE` and ship the licence in the apps.
2. **Name**: keep "Foundation Library" and "official packs", given the Wikimedia Foundation reading? Rename the repository and identifiers that contain `foundation-wikipedia` before release?
3. **Public text**: add the non-affiliation line to the desktop package descriptions, release pages and any store listing.
4. **Licence policy**: confirm the eight desktop licence expressions added to the allow list.
5. **Desktop packaging**: which formats ship in v0.1? An AppImage needs LGPL notices and a source offer for its bundled libraries; the `.deb` avoids this. Check Windows and macOS artifacts before shipping them.
6. **Attribution depth**: link the licence on live pages and image credits, add per-image credit on live pages, and check the audio/video player?
7. **Desktop About wording** on where image licences are shown.

## CI

Exact head `6556aabebf98d90fc792d5a89d4f72a23d61d03d` (contains `0cc8501d` and the REM-019.4 commits): all nine workflows passed. Rust workspace 50930077940, Android FFI bridge 50930077889, Android Rust ABI qualification 50930077921, Android install smoke 50930078044, Android record codec probe 50930078116, Desktop launch smoke 50930078166, Desktop Windows and macOS 50930078027, Pack inputs on Windows and macOS 50930078088, Platform shells 50930077944.
