# ADR 0001 — Shared Rust core and platform adapters

**Status:** Accepted architectural boundary; runtime bridge pending.
**Date:** 2026-10-09
**SPEC:** §2, §5, §18
**TODO:** BOOT-001, BOOT-002, MOB-001

## Context

Desktop uses Tauri/React and Android uses Compose/WebView. Both must share normalization, provenance, pack verification and retrieval rules. Duplicating them in platform UI code risks inconsistent trust and citations.

## Decision

Keep shared domain and use-case logic in platform-independent Rust crates. Tauri and Android use thin adapters. The wiki-ffi crate builds as an rlib and a cdylib for future Android use. Cross-building a library does not prove a working UniFFI interface.

## Alternatives

Duplicated Kotlin and TypeScript domain logic was rejected because it could drift. An always-running local HTTP service was rejected as a mandatory mobile dependency.

## Implementation status (2026-12-18, REM-018.1)

The "runtime bridge pending" status above, and "future Android use" in the Decision, predate MOB-001: the runtime bridge is built and Android uses `wiki-ffi` today (note of 2026-12-20). `wiki-ffi` now exports a UniFFI 0.31 bridge (`OfflineLibrary` and the reader, chat and catalog APIs), the Kotlin bindings are committed and checked for drift in CI, and the owner closed MOB-001 on 2026-11-26. The unsafe code is confined to UniFFI's generated module (`scripts/test_ffi_unsafe_boundary.py`). BOOT-002 and other checklist items follow the canonical TODO, not this note.

## Consequences

Versioned DTOs, generated Kotlin bindings, lifecycle cancellation and physical device qualification remain MOB-001 work. BOOT-002 remains unchecked until real platform acceptance and bridge evidence are available.
