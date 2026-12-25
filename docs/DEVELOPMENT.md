# Foundation Library development environment

This document describes how to build and check the projects as they are now (updated 2026-12-20, REM-018.1). Requirements and completion are governed by [SPEC](WIKIPEDIA_AI_READER_SPEC.md) and [TODO](WIKIPEDIA_AI_READER_TODO.md).

## Rust libraries and CLI

Rust **1.85.1** is pinned in the root `rust-toolchain.toml`. Requires Cargo, rustfmt and Clippy, plus `cmake` and a C++ compiler (`wiki-embed` and `wiki-local-model` build llama.cpp from `third_party/llama-cpp-sys-2`; CI uses the preinstalled tools on `ubuntu-24.04`). No Wikimedia account, LLM server or Wikipedia dataset is needed for unit tests, but two small test models must be fetched once (CI does the same, `.github/workflows/rust.yml`):

```sh
python3 scripts/fetch_embedding_model.py   # models/all-minilm.gguf, used by wiki-embed tests, the Android build and the desktop bundle
python3 scripts/fetch_test_chat_model.py   # models/test-stories260K.gguf, used by wiki-local-model tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m venv .rag003-venv && .rag003-venv/bin/python -m pip install -r scripts/requirements-rag003.txt   # jsonschema, for the script tests
.rag003-venv/bin/python -m unittest discover -s scripts && .rag003-venv/bin/python scripts/verify_fixture_provenance.py
cargo run -p wiki-pack --bin wiki-pack -- --help
```

`tools/wiki-pack` builds two binaries (`wiki-pack` and `wiki-related-preview`) and has no default, so `cargo run -p wiki-pack` alone fails: always pass `--bin wiki-pack`.

The eleven library crates are platform independent and **must not** import Tauri or Android APIs.

### The `wiki-pack` CLI and the pack pipeline

`wiki-pack --help` lists every command.

**Custom pack from a dump.** `import` stages a downloaded dump member as a source folder and `build` builds from it; `workspace` and `job` run the same steps with a managed folder, and `build-public-dump-pack` builds straight from one verified dump member. Each writes a folder holding the installable `FWPACK02` article pack(s) and image volume(s); every build is its own custom family at version 1. Internally the build makes an `FWPACK01` pack, converts it with `wiki_pack_builder::build_output::complete` and deletes it. Only `job create --series-input` stops at a verified `FWPACK01` pack, which is the input for `convert-v2` below.

**Official or series library** (re-partitioned, signed, published):

1. `convert-v2 [--sign <secret-key-file>] [--registry <dir>] [--per-pack <articles>] <out-dir> --subject <name> <v1.wpack>...` writes `FWPACK02` article packs (about 5,000 articles by default) and image volumes (at most 1 GiB each). With `--sign` it embeds the publisher signature in each pack (ADR 0012); without it the packs are custom.
   `add-image-map --sign <secret-key-file> --registry <dir> <out-dir> <article.wpack>...` adds the image-volume map to official article packs converted before packs carried it (12 December and earlier). Text and records are copied unchanged; each subject gets its next version, signed again. Give all of a subject's article packs together.
   `add-redirect-titles --sign <secret-key-file> --registry <dir> --tables <dump-tables-dir> --digests <selection-tables.tsv> <out-dir> <article.wpack>...` adds their articles' redirect titles to official article packs that have none (REM-022.4), from the pinned dump's `page` and `redirect` tables, whose SHA-256s must match the list. Only the title table of `records.bin` changes; each subject that gains a name gets its next version, signed again. A name that is the title of any input article is skipped, so give every subject's packs in one run.
2. `library-install <library-dir> <pack.wpack>...` installs `FWPACK02` packs into a library directory with the same code the apps use, for checking converted packs on a computer.
3. Catalog: `catalog-entry` (checks a signed v2 pack against the pinned keyring and prints its entry), `catalog-build`, `sign-catalog` and `verify-catalog` produce and check the `foundation-wikipedia/catalog/v2` catalog (`catalog.json` plus its detached `catalog.json.sig`). The sequence number must exceed that of every catalog already published. A catalog entry names a pack's lineage, version and image volumes; it does not make the pack trusted.

`verify` and `inspect` on a file accept both formats, and so do `verify-stdin` and `inspect-stdin` (they read the first eight bytes to pick the format; the byte budget applies to both). `sign-pack` and `verify-pack-signature` handle only `FWPACK01` packs and their detached `.sig` files (ADR 0008); they refuse an `FWPACK02` pack, which is signed with `convert-v2 --sign`. `export-custom`, `export-official`, `stage-unsigned*` and `verify-staged` are `FWPACK01` tools. `signing-key-generate` creates a new owner-only secret key file; it is never printed.

## Host Wikipedia HTTPS adapter (partial SRC-004)

The host-only `wiki-source::online_curl::CurlTransport` requires an installed **curl** executable with support for `%{stderr}` write-out (curl 7.63 or newer), a working system CA trust store and network access to official Wikipedia hosts. The Rust adapter does not disable certificate verification, does not follow redirects, caps streamed response bytes and enforces request deadlines. It accepts only canonical read-only Action API URLs generated by `WikipediaRequests`, and sends an identifying application User-Agent.

The `wiki-ffi::online_reader` host helpers `fetch_page_cached_host_https` and `fetch_title_cached_host_https` accept an explicit `NetworkState`. `Offline` never spawns curl or fetches hidden resources. `Online` may retrieve current metadata, then revision-pinned sanitized HTML, and write only to the **temporary** revision-keyed cache. The desktop app's online reader and search (`search_wikipedia` and the article preview commands in `desktop/src-tauri/src/lib.rs`) use this transport, so the desktop app needs a system `curl` (7.63 or newer) to read online; it is not needed for installed packs. Cached HTML is **not** an offline-ready article: it is temporary and keyed by revision, and nothing in it is installed. Android has no curl binary; its online reading goes through `RustWikipediaOnline`.

See [SRC-004 host transport evidence](SRC_004_HOST_HTTPS_TRANSPORT_2026-10-13.md). For deterministic offline checks, run the standard Rust workspace tests; their fake executable never contacts Wikimedia. Live Wikimedia acceptance, UI navigation and Android device checks remain separate unqualified gates.

## Desktop (Tauri 2 / React / TypeScript / Vite)

Requires Node.js **22**, npm, Rust **1.90.0** for native Tauri (pinned in `desktop/src-tauri/rust-toolchain.toml`), `models/all-minilm.gguf` (the app bundles it, `tauri.conf.json`), `cmake` and a C++ compiler for llama.cpp, and Linux WebKitGTK 4.1 development dependencies for native builds.

On Ubuntu 24.04:

```sh
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libssl-dev libdbus-1-dev
cd desktop
npm install
npm run lint
npm run build   # also runs the Node tests (npm test)
npm run tauri dev
```

To check native Tauri while at repo root (avoid accidental root Rust 1.85 override):

```sh
cargo +1.90.0 check --manifest-path desktop/src-tauri/Cargo.toml
```

The React app reads installed offline packs, reads Wikipedia online only while Work offline is off, and offers explicit AI chat. The Work offline switch is remembered across restarts (`desktop/src/readerOfflineMode.ts`, as on Android); while it is on, no model server (on this computer included) and no hosted provider is contacted (`docs/WORK_OFFLINE_BLOCKS_AI_2026-12-24.md`). Desktop npm dependencies are directly pinned; no transitive lockfile (`package-lock.json`) is committed in the repository, and installer and package qualification remain open work (REM-019).

## Android (Kotlin / Compose / WebView)

Requires **JDK 17**, **Gradle 9.5.0**, Android SDK Platform 37.1 and build-tools 36.0.0. The APK uses minimum API 26. Install Gradle and the Android SDK separately; the repository has no Gradle wrapper (`gradlew`). `models/all-minilm.gguf` must exist: the `checkEmbeddingModel` task, which `preBuild` depends on, fails the build without it (`python3 scripts/fetch_embedding_model.py`).

```sh
cd android
gradle :app:assembleDebug :app:testDebugUnitTest :app:lintDebug --no-daemon
```

Debug APK expected at `android/app/build/outputs/apk/debug/app-debug.apk` after a successful build. This is not proof of real-device installation until tested. The Android app reads installed offline packs in a WebView with JavaScript, DOM storage and file/content access off (`ReaderWebViewPolicy.kt`). While Work offline is on it makes no network requests, to AI servers included; the on-device model still works. While it is off, a live Wikipedia page can be opened and its images load from Wikimedia's image hosts only. Pack downloads, audio/video streaming and AI requests are explicit user actions (the INTERNET permission comes from the rustls-platform-verifier AAR).

### Shared Rust arm64 build stub

The `wiki-ffi` crate is configured as both `rlib` and `cdylib`. On a supported NDK host, install the pinned Rust target and use the explicit Gradle task:

```sh
rustup target add aarch64-linux-android
export ANDROID_NDK_HOME="$HOME/Android/Sdk/ndk/<installed-version>"
cd android
gradle :app:buildRustArm64
```

This builds `libwiki_ffi.so` using the NDK API 26 linker and copies it to the ignored `app/src/main/jniLibs/arm64-v8a/` directory. The native task is **opt-in**: normal APK assembly compiles without a Rust toolchain, but the committed Kotlin bindings only work at run time when `libwiki_ffi.so` is packaged in `jniLibs`, so a debug APK built without it cannot open packs.

MOB-001 adds the callable UniFFI bridge: `wiki-ffi` exports an
`OfflineLibrary` (install, list, search and open offline packs in the v2 library; there is no active-pack setting), the
generated Kotlin bindings are committed, and an instrumented emulator test
exercises them. Regenerate bindings with
`bash android/scripts/generate-uniffi-kotlin.sh`; build emulator libraries with
`RUST_ANDROID_ABIS="arm64-v8a x86_64"`. See `android/README.md` for the exact boundary.


(Updated 2026-12-22: the "partial" labels in the headings below date from October 2026. The canonical TODO now has SRC-001, SRC-003, SRC-004, PACK-003 and SEC-002 ticked. These sections describe the Python helper scripts; the pack pipeline in use is the `wiki-pack` CLI above.)

### Offline local-file source staging (SRC-001 partial)

A dump member obtained by other means can be staged without a network call,
using the same completed official dump-discovery report and upstream SHA-1
identity as the resumable HTTPS downloader:

```sh
python3 scripts/discover_public_dump.py enwiki > completed-report.json
python3 scripts/stage_local_dump.py completed-report.json \
  enwiki-YYYYMMDD-pages-articles-multistream.xml.bz2 \
  /path/to/verified-local-file.xml.bz2 /path/to/staging
```

The report must refer to a completed generation and contain the exact official
file URL, expected size and upstream SHA-1. The command validates the copied
bytes and emits a SHA-256 receipt, does not overwrite existing final files,
and does not modify an interrupted HTTP `.part` transfer. It does **not**
authenticate a caller-supplied report, install a snapshot or imply publisher
signature verification. The upstream SHA-1 is a legacy integrity check, not
a modern cryptographic authenticity guarantee. The local input must be a
regular non-symlink file; the staging destination must not be a symlink.


### Finalizing a complete public dump staging set

After all members from one completed official discovery report have been
downloaded or staged locally, derive a complete SHA-256 manifest from the
actual bytes (without accepting a partial source generation):

```sh
python3 scripts/finalize_public_dump_staging.py \
  completed-report.json /path/to/staging /path/to/source-manifest.json
python3 scripts/verify_source_staging.py \
  /path/to/source-manifest.json /path/to/staging
```

Finalization checks **every** declared member against the upstream size and
SHA-1 and rejects missing, corrupt, duplicate or symlinked files. The
output manifest is published without overwriting an existing manifest.
It is still **not authenticated publication metadata**: discovery-report
authenticity and legacy SHA-1 limitations remain separate trust concerns.
No snapshot activation or import is performed.


### Complete-generation staging (SRC-001 partial)

Use the generation orchestrator to stage **all** members declared by a
completed official discovery report, either via resumable HTTPS or from an
already-downloaded local directory:

```sh
python3 scripts/stage_public_dump_generation.py \
  completed-report.json /path/to/staging /path/to/source-manifest.json \
  --local-directory /path/to/downloaded-files
# OR
python3 scripts/stage_public_dump_generation.py \
  completed-report.json /path/to/staging /path/to/source-manifest.json \
  --user-agent 'FoundationWikipedia/0.1 (contact: you@example.org)'
```

Network mode additionally re-fetches official dump status (and SHA-1 sums as
needed) over HTTPS before staging any members, rejecting altered inventories or
checksums; if upstream metadata is unavailable it fails closed. Offline
--local-directory mode intentionally does not make network requests. For an
independent preflight check of an archived discovery report, use:

```sh
python3 scripts/verify_public_dump_publication.py completed-report.json
```

This revalidation binds the report to currently published official HTTPS
metadata, but upstream SHA-1 and TLS do **not** provide signed historical
publisher authentication. Do not claim verified publisher trust from it.

It validates the full inventory before copying, verifies each member against
the report's upstream SHA-1 and size, and publishes a SHA-256 manifest only
when every member has passed. Interrupted network transfers leave resumable
`.part` files; an incomplete generation never produces the final manifest.
It does not authenticate a caller-supplied discovery report, import articles,
or activate a snapshot. Run the separate staging verifier before ingestion.

## Preliminary verified public-dump XML import (SRC-003 partial)

After completing full source staging, raw wikitext revisions can be extracted
from a staged official pages XML/XML.bz2 member without activating any snapshot:

```sh
python3 scripts/import_public_dump_xml.py source-manifest.json \
  /path/to/staging enwiki-YYYYMMDD-pages-articles-multistream.xml.bz2 \
  /path/to/raw-revisions.ndjson
```

The default 1,000,000-page import budget is deliberately conservative and
would reject a full English-Wikipedia extraction. Pass `--max-pages 10000000`
(or another justified positive limit) for a large qualified dump, and set
`--max-page-bytes` (default 8 MiB) up to 67108864 for unusually large individual pages.
The streaming XML reader also limits **total decompressed bytes across every
selected shard** to 256 GiB by default (`--max-decoded-bytes` adjusts this,
with a hard maximum of 4 TiB). The decoded-byte budget catches large ignored
metadata and decompression bombs even when individual pages are small. Both
quotas fail closed without publishing incomplete output; large builds require
sufficient staging/output disk space and are not yet device-qualified.

For a single *non-overlapping* dump product split across XML shards, specify
the first member as usual and repeat `--additional-member` for each further
shard (in desired output order). The importer verifies the complete staged
manifest, rejects duplicate page IDs across shards and atomically publishes
one combined NDJSON only after every selected member succeeds. Do **not**
combine alternative dump products (e.g. pages-articles and pages-meta-current)
whose article inventories overlap. The parser requires a MediaWiki export
namespace and rejects foreign-namespace elements; this is input validation,
not a substitute for provenance verification.

Each emitted raw revision record contains the exact `source_member`,
`source_member_url` and the locally verified `source_member_sha256`,
alongside its page/revision/content SHA-256. Member ordering is sorted for
reproducible NDJSON regardless of CLI argument order. These fields are traceable
claims about staged bytes, **not** independent publisher signatures or proof
of a semantically faithful rendered article.

The import verifies the **full staged manifest** before consuming input,
rejects XML doctypes/entities, duplicate page IDs, multi-revision records,
unbounded page text and malformed revision metadata. Output is atomically
published without clobbering an existing result. Raw wikitext is **not**
rendered article HTML; template/Lua/math expansion, revision joins, sanitized
rendering and actual pack installation are still incomplete.

(Updated 2026-12-22: that last sentence is about this script's output. The Rust pack builder does render exact revisions and build installable packs from a pinned dump; see "The `wiki-pack` CLI and the pack pipeline" above.)

## Newer public current-content SHA-256 export discovery (SRC-001 partial)

Wikimedia's separate current-content XML export publishes an official
`SHA256SUMS` inventory only when that monthly export is complete. Discover
recent completed exports (`--months`, default 4, range 1–24) with:

```sh
python3 scripts/discover_current_content_export.py enwiki --months 4 \
  > current-content-report.json
```

The resulting report contains each original, official source URL and upstream
SHA-256 checksum. Resume/download **every** published member, verify hashes,
and write a no-clobber complete staging manifest with:

```sh
python3 scripts/stage_current_content_export.py current-content-report.json \
  /path/to/current-content-staging /path/to/current-content-manifest.json
python3 scripts/verify_source_staging.py \
  /path/to/current-content-manifest.json /path/to/current-content-staging
```

Alternatively, use `--local-directory /path/to/downloaded-shards` for
pre-downloaded XML members stored under **flat basenames**. This mode copies
every file via a no-follow descriptor into a no-clobber staging target,
checks complete upstream SHA-256 and leaves unrelated HTTP `.part` files
untouched. It still requires fresh official Wikimedia SHA256SUMS metadata
over HTTPS; it is not an offline authentication or offline discovery mode.
`--local-directory` and `--mirror-base` are mutually exclusive.

To download from an explicitly configured HTTPS mirror instead of the
original member host, append `--mirror-base https://mirror.example.test/exports/`.
The mirror URL is validated before any I/O, redirects are rejected, and the
official Wikimedia SHA256SUMS inventory is **still retrieved directly from
Wikimedia** and pinned before contacting the mirror. A mirror cannot supply
expected checksums or change the canonical source URLs recorded in the
manifest. Corrupt or truncated mirror bytes fail closed with no manifest
publication. Existing resumable partials may contain mixed transport bytes;
only the complete official SHA-256 digest is treated as verified. This does
not imply a mirror is a verified publisher.

Wikimedia member downloads and explicit HTTPS mirror transfers retry HTTP 429
and 503 at most twice (three total attempts). Numeric `Retry-After` values
must be at most 30 seconds; missing headers use short bounded backoff.
Unexpected HTTP status, oversized delays, malformed headers or repeated
throttling terminate without publishing a partial manifest. No retry can
replace upstream SHA-256 verification.

(Updated 2026-12-22: this retry rule is in `stage_current_content_export.py`. The older dump-status downloaders, `download_public_dump.py` and `stage_source_http.py`, have no 429/503 retry.)

The stager re-fetches and compares official SHA256SUMS metadata before any
member transfer, rejects altered member inventories, checks exact HTTPS URLs,
validates resume ranges and SHA-256, and refuses incomplete manifest publication.
Published member-relative paths and exact original URLs are retained in
modern staging manifests and in subsequent raw revision NDJSON records.
Unlike the legacy source layout, new current-content exports can contain
nested shard paths; the importer validates that the recorded URL matches
the exact SHA256SUMS project/generation and rejects forged origins. All this
is transport provenance, not an independent signed publisher identity.

It is not a snapshot importer or installed article reader; no publisher
signature or device acceptance has been established.

The repository also holds other current-content helpers that this guide does not
walk through (`discover_public_current_export.py`, `stage_public_current_shards.py`,
`stage_public_dump_export.py`, `stage_public_current_content.py`,
`import_public_current_content_cli.py`, `import_public_current_release.py`); run each
with `--help`. They stage or import raw XML only and make the same no-publisher-signature claim.

This separate read-only discovery adapter does not activate content;
member sizes and installed-snapshot integrity still require independent staged
byte verification. The HTTPS checksum inventory is not a signed publisher
manifest. Unlike the older dump-status route, the newer export can provide
SHA-256 directly. See Wikimedia documentation:
https://wikitech.wikimedia.org/wiki/MediaWiki_Content_File_Exports

## Public Wikimedia dump discovery (read-only metadata)

Use `python3 scripts/discover_public_dump.py enwiki` to enumerate the official
project index and select the newest fully terminal generation whose
`articlesmultistreamdump` job completed. This reads official HTTPS
`dumpstatus.json` metadata, rejects redirects, incomplete jobs, unsafe paths,
and malformed sizes/checksums, and prints the exact file URLs and reported
SHA-1/MD5 checksums. `--max-dates` (default 8, range 1–24) bounds index scanning; no content is
downloaded. Run offline negative tests with
`python3 -m unittest discover -s scripts -p 'test_discover_public_dump.py'`.

**Trust boundary:** legacy upstream SHA-1/MD5 values are not SHA-256 or signed
publisher authentication. Missing upstream checksums are explicitly reported.
This helper does not generate an accepted SHA-256 staging manifest or activate
snapshots. Fetch/resume, authentic digest provenance, SHA-256 recomputation,
revision joins, and real dump-import qualification remain open SRC-001/003 work.

## Bytewise verification of staged Wikimedia source files

After separately obtaining completed official-source release metadata and
authentic expected member SHA-256 digests, use a JSON manifest containing
`project`, `generation_id`, `source_url`, `completed: true`, and `files`
(entries with `name`, `bytes`, `sha256`) to verify locally staged files:

```sh
python3 scripts/verify_source_staging.py source-manifest.json /path/to/staged-files
```

For public dump manifests, `source_url` must match the exact
`https://dumps.wikimedia.org/PROJECT/GENERATION/dumpstatus.json` identity,
or the exact `/PROJECT/GENERATION/` directory when used as an HTTPS transfer
base.
Unrelated paths, query parameters and identity mismatches fail closed. This
binds reported metadata to a consistent source identity **but cannot certify
that the caller-supplied SHA-256 values came from Wikimedia**.

The verifier rejects truncated or corrupted bytes, symlinks, unsafe filenames,
case-colliding members, and incomplete publication metadata. **It does not
authenticate the manifest or discover Wikimedia releases**; those SRC-001
requirements remain open. No active snapshot is mutated by this check.

## Structured media attribution (PACK-003 / SEC-002 partial)

The shared pack builder can now collect revision-scoped media attribution
notices for every **typed** structured media block, in deterministic index
order without duplicates. Source URL, MIME type, creator, license,
attribution and A/V preview status are retained for offline display. The
article model must validate successfully; unresolved opaque HTML fallback
fails closed. This **does not** certify an offline-ready pack: later rendered
HTML/CSS, SVG/MathML, infoboxes, thumbnails, captions, external fonts and
complete required-media verification are still missing. Display layers must
escape attribution strings from untrusted content; audio/video payloads must
not be bundled by default.

**Current state (2026-12-18).** The paragraph above records the original 2026-10 scope. Since then packs carry image bytes ([PACK-003 evidence](PACK_003_OFFLINE_IMAGES_2026-11-17.md)): images are stored once by SHA-256, in `FWPACK02` image volumes, and an article pack names the volumes it needs. The builder (`crates/wiki-pack-builder/src/public_dump_pack.rs`) deliberately **leaves an image out**, with a per-article/file notice in the build report, when it has no stated licence, its bytes do not match the size/SHA-1 the wiki states (owner, 2026-12-06), it is too large to download even as a rendering (owner, 2026-12-08), or Wikimedia cannot render it and its original cannot be packed (owner, 2026-12-12). The owner accepted a closed list of five omission categories on 2026-12-18 (`no-licence`, `unverifiable`, `too-large`, `not-convertible` and `map-not-drawn`, an interactive map the builder did not draw; [owner decisions](OWNER_DECISIONS_2026-12-18.md) D1–D3). Each omission is recorded in the article as `Article.omitted_media` with its reason and shown in the reader. An article whose image volume is not installed shows an availability note, and the pack list names the missing volume (REM-014). Audio and video payloads are not packed; they stream from Wikimedia only after a user action while Work offline is off.

## CI and evidence

`.github/workflows/rust.yml` fetches the two test models, checks root Rust fmt, Clippy, unit tests, the Python script tests and fixture provenance, and the exact Git SHA. `.github/workflows/platform-shells.yml` builds the desktop frontend, Android debug APK/tests and checks Tauri native Rust dependencies on Ubuntu 24.04. A clean CI build does not mean the app has been installed or exercised on a device.

Do not mark canonical TODO tasks complete until their tests and platform acceptance have been recorded at the exact commit SHA.

Partial implementation and CI receipts for the current development session are in [IMPLEMENTATION_EVIDENCE_2026-10-09.md](IMPLEMENTATION_EVIDENCE_2026-10-09.md). The canonical TODO remains authoritative.

## Third-party notices

Both apps ship `android/app/src/main/assets/third_party_notices.txt` and show it in Settings › About › Open-source licences. After any dependency change, run `npm install` in `desktop/`, update `android/runtime-dependencies.txt` if an Android library changed (the Gradle task `checkThirdPartyNotices` names what differs), then run `python3 scripts/generate_third_party_notices.py`. `python3 scripts/check_dependency_licenses.py` checks the licences of both Cargo lockfiles.
