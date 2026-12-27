# Foundation Library

The app was called Foundation Wikipedia until 2026-11-26. It is not made by or affiliated with the Wikimedia Foundation; Wikipedia is a trademark of the Wikimedia Foundation. The repository keeps the old name for now, because the apps look for official packs at its address.

An offline-first reader for Wikipedia content, with optional grounded AI, offline topic packs and a shared Rust core.

**Status:** Implementation in progress. The desktop and Android apps are **development previews**: they read installed offline packs, and both apps can also read live Wikipedia pages when Work offline is off. AI chat is optional and sends nothing until you review a request and choose Send. Release qualification remains open; see the TODO documents and the owner decisions, including the v0.1 scope.

- [Authoritative product/technical specification](docs/WIKIPEDIA_AI_READER_SPEC.md)
- [Canonical implementation checklist](docs/WIKIPEDIA_AI_READER_TODO.md)
- [Remediation checklist](docs/WIKIPEDIA_AI_READER_REMEDIATION_TODO.md)
- [Owner decisions, including the v0.1 scope](docs/OWNER_DECISIONS_2026-12-18.md)
- [Clean build instructions](docs/DEVELOPMENT.md)

## Architecture

- Shared Rust workspace: eleven platform-independent crates plus the `wiki-pack` CLI (`tools/wiki-pack`, two binaries: `wiki-pack` and `wiki-related-preview`; use `cargo run -p wiki-pack --bin wiki-pack -- --help`).
- Packs are `FWPACK02` files (article packs and image volumes) installed whole into one library database, `library.sqlite` (schema 6), which also holds saved articles ([ADR 0012](docs/adr/0012-library-store-and-pack-format-v2.md)). Official packs carry their publisher signature inside the file.
- Desktop: Tauri 2 Rust adapter with React/TypeScript/Vite UI.
- Android: Kotlin/Jetpack Compose app that reads installed offline packs (and live pages, when Work offline is off) in a restricted WebView.
- Rust UniFFI bindings (`wiki-ffi`) connect the shared core to Android.

## Quick checks

These are the main checks; the full CI order (Python script tests, fixture provenance, `:app:lintDebug`) is in `docs/DEVELOPMENT.md`.

```sh
# Shared Rust core (root Rust 1.85.1; cmake and a C++ compiler are needed for llama.cpp)
python3 scripts/fetch_embedding_model.py   # once: models/all-minilm.gguf
python3 scripts/fetch_test_chat_model.py   # once: models/test-stories260K.gguf
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# Desktop UI (Node 22)
cd desktop
npm install
npm run build
npm run tauri dev

# Android app (JDK 17, SDK 37.1, Gradle 9.5.0; needs models/all-minilm.gguf)
cd ../android
gradle :app:assembleDebug :app:testDebugUnitTest
```

Tauri's native Rust adapter separately targets Rust **1.90.0**. See `docs/DEVELOPMENT.md` for Linux native dependencies.

Development integrates directly on `master` under Ralph Bridge. Only TODO items with committed qualification evidence are complete.

## Licence

The project's own code is under the [Apache License 2.0](LICENSE). Wikipedia text is under CC BY-SA 4.0 and each picture has its own licence; packs carry the credits. Both apps list the open-source software they use in Settings › About.
