# PUI-001 — Pack Builder library and Source Data screens (2026-12-02)

Code: `f34f4ba1` (feature), `6706d4bb` (file-name case fix). PUI-001 remains unchecked (it depends on PACK-006, which depends on PACK-004).

## What was built

- **Shared workspace** (`wiki_pack_builder::workspace`): `<root>/sources/<project>-<generation>/` (the dump member and `source.json`: pinned SHA-256s, size, import and last-verified times), `<root>/definitions/<id>.json`, and `<root>/jobs/` (PACK-006 build jobs). Importing copies and hashes in one pass and publishes only a match with the definition's pinned SHA-256; a different member for an imported generation is refused; a damaged definition or job is listed with its problem, never skipped. The desktop uses `<app data>/pack-builder`.
- **CLI parity**: `wiki-pack workspace <root> list [--json] | import | add-definition | verify-source` reads and writes the same folder.
- **Desktop**: Pack Builder is a top-level area (a top-bar button, not part of Settings) with the five destinations of spec §17:
  - *Installed*: the installed packs (trust labels, licence and credits, activate, remove) and saved articles.
  - *Official Packs*: the verified catalog (refreshed only on request; it contacts the release host), each pack labelled Verified publisher with its snapshot, download size, space needed against free space, and download/resume/cancel/install through the shared verified installer. The desktop had no official-pack client before.
  - *My Packs*: build jobs with state (queued, running with article progress, interrupted, cancelled, failed with the error, built with measured articles, images and pack size); "Inspect and install…" opens the same review as an imported file, which labels it Custom — integrity verified.
  - *Create Pack*: saved definitions (name, edition, dump, article count, whether the source is imported, or why a file is invalid); add a definition file.
  - *Source Data*: imported dumps (member, size, imported and last-verified dates, missing/changed warning), Verify (re-hash), and import of the dump file a waiting definition pins, with progress.
  - Storage line on My Packs and Source Data: bytes used by sources and builds, free space on the disk (Unix), and the workspace folder.

## Tests

- `workspace` unit tests: import, list, verify, damage found by verification and by size; mismatching and conflicting imports leave nothing; invalid definitions and damaged jobs listed with their problem; a created job listed as queued with no pack.
- CLI: `the_workspace_lists_what_was_imported_and_saved`.
- Desktop: `packBuilderData.test.mjs` (strict parsing, statuses, official-pack space, destination order, and a guard that no two source files differ only in case); native tests for official error messages and free space.

## Seen in the running app (Xvfb, throwaway `XDG_DATA_HOME`)

A workspace with the real `simplewiki-science-sample` definition, the 488 MB `simplewiki-2026-11-01-p1p1289025.xml.bz2` imported through the CLI, and the PACK-006 `science-1` build. Installed showed no packs and the saved-articles list; Source Data showed "simplewiki · 2026-11-01 … 488 MB, Imported 2026-12-02 · SHA-256 last checked 2026-12-02", and Verify reported "simplewiki-2026-11-01 matches its SHA-256."; My Packs showed "Built: 10 articles, 91 images, 19 MB pack." and Inspect and install opened the review ("Custom — integrity verified", 10 articles, 17.7 MB); Create Pack showed the definition with "Source imported."; Official Packs showed the not-yet-checked state (the catalog was not fetched). The user's real app data was not touched.

## CI

- `f34f4ba1`: Rust workspace, Android FFI bridge (`OK (63 tests)`), Desktop launch smoke and Platform shells passed; Desktop Windows and macOS failed: `PackBuilder.tsx` and `packBuilder.ts` are one file on case-insensitive filesystems.
- `6706d4bb` (data module renamed `packBuilderData.ts`, plus the case guard): all four workflows it ran passed: [Desktop Windows and macOS 46837761603](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46837761603), [Desktop launch smoke 46837761710](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46837761710), [Rust workspace 46837761612](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46837761612), [Platform shells 46837761601](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46837761601).

## Not yet

- Starting a build from the app (PUI-002 wizard and PUI-004 progress); builds are started with `wiki-pack job`.
- Telling the user a newer dump generation exists (needs a network check of the dump index); downloading dumps from the app.
- Free space on Windows and macOS; the Official Packs download not exercised in the app here (it is the tested shared installer).
