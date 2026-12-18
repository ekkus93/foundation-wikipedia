# REM-018.1 — Current docs reconciled with the implementation (2026-12-18)

**Remediation ID / requirement:** REM-018.1 / [R-018](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md). Documentation only; no code changed. Dated evidence documents, the canonical TODO and the remediation TODO/spec were not edited. This does not close REM-018 or claim any checklist item complete.

Checked against the worktree at `74872133`. Line numbers are in the edited files.

## Claims changed

| File:line | Was | Now | Code that confirms it |
| --- | --- | --- | --- |
| `docs/DEVELOPMENT.md:3` | "describes the bootstrapped projects" | describes how to build and check the projects as they are | n/a (framing) |
| `docs/DEVELOPMENT.md:5-22` | `cargo run -p wiki-pack -- --help`; no model fetch, cmake or script-test steps | `--bin wiki-pack` (the package has two binaries and no `default-run`); the two model fetches, cmake/C++, the jsonschema venv and the script tests | `cargo run -p wiki-pack -- --help` fails with "could not determine which binary" (run); `tools/wiki-pack/src/bin/wiki-related-preview.rs`; `.github/workflows/rust.yml:24-36,81-86`; `third_party/llama-cpp-sys-2/Cargo.toml` (`cmake` build-dependency); `scripts/requirements-rag003.txt` |
| `docs/DEVELOPMENT.md:24-33` (new) | "The `wiki-pack` CLI builds, converts and inspects packs (see its `--help`)" | the real pipeline: `build-public-dump-pack` (v1-shaped, input only) → `convert-v2 [--sign]` → `library-install` → `catalog-entry`/`catalog-build`/`sign-catalog`/`verify-catalog`; `sign-pack`/`verify-pack-signature` are `FWPACK01` only; `verify`/`inspect` on a file take both formats | `tools/wiki-pack/src/main.rs:326,1315-1440`; `convert_v2.rs:10,88`; `signing.rs:96-100,123-125` (`V2_SIGNATURES` refusal); `inspect_v2.rs`; `build_dump_pack.rs:520` ("not installable by itself") |
| `docs/DEVELOPMENT.md:39` | host curl helpers "not yet wired into the desktop reader UI" | the desktop online reader and search use `CurlTransport`, so the desktop needs system curl 7.63+ to read online; Android has no curl | `desktop/src-tauri/src/lib.rs:20,196,231,274` |
| `docs/DEVELOPMENT.md:45` | desktop prerequisites without the embedding model or cmake | adds `models/all-minilm.gguf` (bundled) and cmake/C++ | `desktop/src-tauri/tauri.conf.json:39-41` |
| `docs/DEVELOPMENT.md:51` | apt list without `libdbus-1-dev` | adds it | `.github/workflows/platform-shells.yml:119`; `desktop/src-tauri/Cargo.toml:33-35` (keyring, Secret Service) |
| `docs/DEVELOPMENT.md:62` | "a committed transitive lockfile and installer qualification remain TODO work" | kept as true and made exact: no `desktop/package-lock.json` is tracked (`git ls-files desktop`); installer/package qualification is REM-019 | `git ls-files desktop | grep -i lock` shows only `src-tauri/Cargo.lock` |
| `docs/DEVELOPMENT.md:69` | "does not yet include Gradle wrapper artifacts"; no mention of the model | "has no Gradle wrapper"; `checkEmbeddingModel` needs the model | `find` for `gradlew*` finds none; `android/app/build.gradle.kts:93-118` |
| `docs/DEVELOPMENT.md:76` | Android "makes no network requests while reading" | none while Work offline is on; with it off a live page loads and its images load from Wikimedia image hosts only; WebView has JS/DOM storage/file access off | `ArticleReader.kt:340-349,860-890`; `ReaderWebViewPolicy.kt:14-20` |
| `docs/DEVELOPMENT.md:93` | normal APK assembly "still builds a placeholder shell without Rust" | compiles without Rust, but the bindings fail at run time without `libwiki_ffi.so` in `jniLibs` | `android/app/build.gradle.kts:80-83` |
| `docs/DEVELOPMENT.md:95` | `OfflineLibrary` can "activate" packs | install, list, search, open; no active pack | `crates/wiki-ffi/src/android.rs` method list (no activate); `library.rs:1-37` ("one copy of an article wins") |
| `docs/DEVELOPMENT.md:348` (new) | the PACK-003/SEC-002 paragraph says rendered HTML/CSS etc. are "still missing" | keeps the original text, adds a dated current-state paragraph: image volumes, and the four builder image-omission categories with their owner decisions and dates, flagged as not yet reconciled with PACK-003 wording (REM-014.2) | `public_dump_pack.rs:294-322,630-640,786,845-866`; `PACK_003_OFFLINE_IMAGES_2026-11-17.md` |
| `docs/DEVELOPMENT.md:352` | "prototype shell"; CI line omitted script tests | "the app"; names the models, script tests, provenance | `.github/workflows/rust.yml` |
| `README.md:7` | "the desktop app can also read online" | both apps can read live pages when Work offline is off | `ArticleReader.kt:340-349` |
| `README.md:13-14` | no CLI binary note; no format/store summary | notes the two binaries and `--bin wiki-pack`; one-line description of `FWPACK02`, `library.sqlite` schema 5 with saved articles, embedded signatures | `library.rs:61`; `library/saved.rs`; `wiki-pack-format/src/v2` |
| `README.md:22-29` | quick checks without models/cmake; "Android shell" | adds the model fetches, cmake, the Android model requirement | as DEVELOPMENT |
| `android/README.md:1-6` | "unfinished", "No Wikipedia data is fetched during bootstrap"; no model prerequisite | current description and the model prerequisite | `build.gradle.kts:93-118` |
| `android/README.md` (MOB-001 paragraph) | "installs a custom `.wpack`, activates a snapshot"; fixture name `android-sample-v2.wpack` | installs `FWPACK02` packs, no active pack; fixture is `fixtures/synthetic/wpack/android-sample.wpack` (the test copies it to `-v2`) | `RustOfflineLibraryTest.kt:33-37`; `head -c 8` of the fixture is `FWPACK02` |
| `android/README.md` (last paragraphs) | "presentation preferences only", "The manifest grants no Internet permission", "placeholder WebView", "Chat sends no data", "bundled bootstrap HTML" | replaced with the current network/privacy description; the old reports are pointed to as historical | `AndroidManifest.xml` (no INTERNET line; it is merged from the AAR, `build.gradle.kts:134-138`); `ReaderWebViewPolicy.kt`; `ArticleReader.kt` |
| `docs/adr/0012-…md` (new status block) | Status ended "Not yet implemented." | dated implementation-status note: what is built, differences (v2 signing is `convert-v2 --sign`, not `sign-pack`; more pack states; `replacements` table and families; digest tie-break; catalog v2), supersession, §6 removals still partly open | `library.rs:61,567-568,602-656`; `signing.rs:96-100`; `publisher_catalog.rs:33,202`; `REM_008_5_CALLER_INVENTORY_2026-12-18.md` |
| `docs/adr/0006`, `0007`, `0008`, `0009` | no mention of supersession | dated amendment each (one library index; `FWPACK01` no longer installed; detached `.sig` is v1 only; catalog v2 replaces v1, and the live sequence-1 test catalog is v1) | `publisher_catalog.rs:202-203` (any other `format` is refused); `v2/signature.rs:1-20` |
| `docs/adr/0001-shared-rust-boundary.md` | "runtime bridge pending" | dated note that the UniFFI bridge exists | `crates/wiki-ffi/src/lib.rs:1-7`; `android/README.md` |
| `docs/adr/README.md` | one-paragraph stub | adds a status/supersession table | the ADR notes above |

## The three lines REM-016.2 left unverified

- **"no Gradle wrapper"** — true: no `gradlew` or wrapper jar in the repository. Wording kept, "yet" dropped.
- **"prototype shell" (`DEVELOPMENT.md` CI paragraph)** — stale; replaced by "the app".
- **"This preview supports HTTP only" (`AiAssistantSettings.tsx`)** — accurate for the local-server setting: `desktop/src-tauri/src/local_ai.rs:49` reports "Authenticated HTTPS is not supported yet", and `local_ai.rs:507` and `local_ai_profiles.rs:453` treat an `https://` local endpoint as invalid. Left unchanged (desktop source).

## Questionable, not changed (could not verify or out of scope)

- `CLAUDE.md` ("The curl transport … is used only by live smoke workflows") contradicts `desktop/src-tauri/src/lib.rs:196,231,274`, where the desktop reader uses it. Not edited (project instructions); needs an owner decision.
- `wiki-pack --help` closing lines (`tools/wiki-pack/src/main.rs:100-103`): "None of these operations installs a pack" is false for `library-install`, and "Publisher signatures … are NOT verified" is true only for the `FWPACK01` `verify`/`inspect` path (the v2 path checks embedded signatures, `inspect_v2.rs:1-4`). Code string; left for review.
- `wiki-pack verify-stdin`/`inspect-stdin` appear to have no `FWPACK02` branch (`main.rs:1164`+). The doc says "treat as `FWPACK01` only"; I did not run them against a v2 pack.
- ADR 0012 §2 says journal mode "gets measured on the A54 against a rollback journal". The code sets EXCLUSIVE+WAL (`library.rs:567-568`), but I found no measurement in the ARCH-001 evidence docs.
- ADR 0004 and 0005 (both files) are described by their own "partial/provisional" statuses; I did not re-verify them against the code.
- `docs/WIKIPEDIA_AI_READER_SPEC.md`, `docs/STORE_CATALOG_INTEGRATION_NOTES.md` and `docs/DESKTOP_PREVIEW_LINKS_STATUS.md` describe v1 catalogs, the media registry and early desktop preview behaviour. They carry their own dates or status lines and were not changed; they are not current overviews of the v2 store.
- `docs/DEVELOPMENT.md` still has the SRC-001/SRC-003 Python staging/import sections, written October 2026. I checked only that the scripts named exist, not that every described option still behaves as written.
- Desktop npm lockfile: confirmed absent; whether one is intended is an owner/REM-019 matter.
- The ADR 0001 note's "owner closed MOB-001 on 2026-11-26" comes from the owner's recorded decision, not from a file in the repository.

## Wrong crate-level doc comments left for review (code files, not edited)

- `crates/wiki-store/src/lib.rs:1-4`: "currently only establishes a dependency boundary. It exposes no production API". `wiki-store` is the library, saved-article, search and user-state store.
- `crates/wiki-pack-builder/src/lib.rs:1-4`: the same sentence; the crate builds packs (`convert_v2`, `public_dump_pack`, `pack_build`, …).
- `crates/wiki-core/src/lib.rs`: the same sentence; the file has three `pub` items, so I did not judge it.
- `crates/wiki-pack-format/src/lib.rs:1-4`: mentions only the manifest, objects, trust and ADR 0008 signatures; it omits `v2` (`FWPACK02`) and `publisher_catalog`. Incomplete rather than wrong.
- `crates/wiki-pack-format/src/signature.rs:1-12`: correct for `FWPACK01` but does not say it is v1-only.

## CI

Merged to master and qualified on exact head `4579c996241399a85f3954739916bacad7b3b0a9` (it also contains REM-009.1), all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 50272823201 |
| Platform shells | 50272823199 |
| Android FFI bridge | 50272823316 |
| Android Rust ABI qualification | 50272823090 |
| Android record codec probe | 50272823146 |
| Android install smoke | 50272823117 |
| Pack inputs on Windows and macOS | 50272823278 |

## Follow-up pass (2026-12-18)

Covers the items the first pass left open. Documentation and `//!` comment lines only; no code changed (the diff of `crates/` contains only `//!` lines).

| File | Was | Now | Code that confirms it |
| --- | --- | --- | --- |
| `docs/adr/0004-enterprise-normalization.md` | no note on current role | amendment: the Enterprise route still exists but the pack builder uses the public dump; image join wording superseded for the dump route | `crates/wiki-source/src/enterprise*.rs`; `crates/wiki-source/Cargo.toml` (`ammonia`); `crates/wiki-pack-builder/src/public_dump_pack.rs:1-20` |
| `docs/adr/0005-public-dump-fallback.md` | REST `with_html` described as the renderer | amendment: the builder uses the Action API (`action=parse&oldid=`); the REST script survives as a probe/comparison tool; Commons media acquisition now done for the dump builder | `public_dump_pack.rs:1-20`; `wiki-source/src/rendered_article.rs`; `scripts/render_public_dump_revision.py:54-57`; `.github/workflows/wikimedia-revision-html-probe.yml` |
| `docs/adr/0005-public-dump-import.md` | "not an installable fallback yet" | amendment: Rust readers and `public_dump_pack.rs` build an installable pack | `crates/wiki-source/src/public_dump*.rs`; `public_dump_pack.rs` |
| `docs/DEVELOPMENT.md` (Python staging sections) | no default for `--max-page-bytes`; `--max-dates`/`--months` ranges missing; other staging/import scripts not mentioned | defaults and ranges added; the six undocumented helper scripts listed. All other options, positional arguments, quotas (1,000,000 pages, 256 GiB, 4 TiB, 64 MiB), the 3-attempt/30 s retry rule and the `--local-directory`/`--mirror-base` exclusion were confirmed unchanged | `python3 scripts/<x>.py --help` for the nine scripts the guide names; `import_public_dump_xml.py:24-25,230,383-387`; `discover_public_dump.py:199`; `discover_current_content_export.py:124-125,156`; `stage_current_content_export.py:121-140,312` |
| `crates/wiki-store/src/lib.rs` `//!` | "only establishes a dependency boundary" | describes the library, saved-article, user-state, media and reader modules | its `pub mod` list |
| `crates/wiki-pack-builder/src/lib.rs` `//!` | same sentence | describes pack building, `convert_v2` and selection/series logic | its `pub mod` list |
| `crates/wiki-pack-format/src/lib.rs` `//!` | omitted `v2` and `publisher_catalog` | names both | its `pub mod` list |
| `crates/wiki-core/src/lib.rs` `//!` | same "dependency boundary" sentence | lists `evidence`, `offline_availability`, `soft_anchor` | its three modules' own `//!` lines |

`verify-stdin`/`inspect-stdin`: `docs/DEVELOPMENT.md` and the current `wiki-pack --help` footer (`tools/wiki-pack/src/main.rs:100-101`) already say they read only `FWPACK01`; `main.rs` `inspect_stdin` confirms. The only other current-doc mentions are in dated evidence/TODO text, left as is.

Checks: `cargo fmt --all -- --check` passed; `cargo clippy -p wiki-store -p wiki-pack-builder -p wiki-pack-format -p wiki-core --all-targets --locked -- -D warnings` passed. Full workspace tests were not run.

### Could not verify

- The Python staging scripts' behaviour beyond `--help`, defaults and the constants above; none was run against real or fixture data.
- Whether the Rust dump readers close the "remaining work" list in ADR 0005 (import); whether the Rust builder's NDJSON/output writing is atomic and no-clobber as ADR 0005 (fallback) says of the Python importers.
- ADR 0004: whether the Enterprise path is still intended as a pack input; the amendment records only what the code shows.
- The qualification run IDs in ADRs 0004/0005 were not re-checked.
