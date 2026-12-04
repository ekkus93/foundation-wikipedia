# Third-party source

## llama-cpp-sys-2 0.1.161 (patched)

- **What:** the `llama-cpp-sys-2` crate from crates.io, version 0.1.161
  (crates.io checksum `e9bea77fde41bbc15a278891cd5edd2ba07c5260d162614b41080ba1f100b39b`),
  from <https://github.com/utilityai/llama-cpp-rs>. It builds and links
  llama.cpp (bundled in `llama.cpp/`, MIT License, Copyright the ggml authors;
  see `llama.cpp/LICENSE`). The crate itself is licensed MIT OR Apache-2.0.
- **Why it is here:** ADR 0010 (hybrid chat retrieval) embeds article
  passages on the device with llama.cpp through the safe `llama-cpp-2`
  binding. Upstream's build script turns llama.cpp's llamafile kernels off
  on Android, which made embedding 3–4 times slower on the owner's Galaxy
  A54 (241 passages: 37 s off, 11.5 s on; identical vectors).
- **Change:** one line in `build.rs` (Android section): the
  `config.define("GGML_LLAMAFILE", "OFF")` is removed and replaced by a
  comment, so llama.cpp's default (ON) applies. Every other file is byte-for-byte
  the crates.io release (apart from the second change below): compare with
  `diff -r ~/.cargo/registry/src/*/llama-cpp-sys-2-0.1.161 third_party/llama-cpp-sys-2`.
- **Second change (REL-001, macOS only):** `build.rs` also links clang's
  runtime library (`libclang_rt.osx.a`, found with `xcrun clang
  --print-resource-dir`) for `*-apple-darwin` targets. With a deployment target
  older than the SDK, as `tauri build` sets, clang compiles ggml-metal's
  `@available` checks into calls to `__isPlatformVersionAtLeast`, which only
  that library defines; without it the desktop package failed to link.
  It adds `macos_clang_runtime_dir()` and four lines in the Apple link section.
- **Used by:** `[patch.crates-io]` in the workspace `Cargo.toml` and in
  `desktop/src-tauri/Cargo.toml`.
- **Removal:** drop this directory and the `[patch]` entries once upstream
  makes `GGML_LLAMAFILE` overridable on Android or keeps it on.
