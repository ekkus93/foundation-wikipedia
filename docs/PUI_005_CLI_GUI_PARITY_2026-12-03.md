# PUI-005 — the CLI and the desktop app build with one engine (2026-12-03)

The desktop Pack Builder and the `wiki-pack` CLI already shared the build pipeline (`wiki_pack_builder::pack_build`), the durable jobs (`build_job`) and the workspace (`workspace`). PUI-004 gave the app workspace actions the CLI did not have. This closes that gap, removes the app's own copies of the library's lookups, and proves both sides turn the same source and definition into the same verified pack. Code: `f5ee0b87`.

## Same library

**Every app action now has a CLI command.** `wiki-pack workspace <root> …`:

| Desktop Pack Builder | CLI | Library call |
|---|---|---|
| Source Data › import | `import <definition.json> <member>` | `Workspace::import_source` |
| Source Data › Verify | `verify-source <source-id>` | `Workspace::verify_source` |
| Add a definition file / wizard Save | `add-definition <file>` | `Workspace::add_definition_file` / `save_definition` |
| Import category tables | `import-tables <definition-id> <dir>` | `Workspace::import_tables` |
| Preview selection | `resolve-definition <definition.json> <tables-dir>` | `Workspace::preview` / `resolve_dump_topic_leaving_out` |
| Estimate and build… | `estimate [--json] <definition-id>` (new) | `Workspace::selected_articles` + `estimate` |
| Build this pack | `build [maps] <definition-id>` (new) | `Workspace::create_job` + `BuildJob::run` |
| Run again / Resume | `run [--takeover] [maps] <job-id>` (new) | `Workspace::job` + `BuildJob::run` |
| Cancel build | `cancel <job-id>` (new) | `BuildJob::cancel` |
| Diagnostics | `log <job-id>` (new) | `BuildJob::log_lines` |
| Export .wpack… | `export <job-id> <file.wpack>` (new) | `Workspace::export_job` |
| My Packs / lists | `list [--json]` | `Workspace::sources`, `definitions`, `jobs`, `storage` |

- **Shared lookups and runs:** both sides look definitions and jobs up through `Workspace::definition` and `Workspace::job`. The app's own copies of those lookups, with their own wording, are gone, and `job run` and `workspace build|run` share one `run_job`.
- **What differs:** the transport is curl in both, and so is the user agent. Only the app's progress reporting differs: events to the window instead of lines on stderr.
- **Maps:** the CLI takes `--natural-earth`/`--osm` map sources; the app does not offer them yet (PUI-004 "Not yet").

## Same manifest semantics

- **Byte-identical packs:** `the_cli_and_the_app_build_the_same_verified_pack` builds one definition both ways with the same replayed responses: the CLI's direct `build_pack` (`wiki-pack build`), and an imported workspace job (the app, and `wiki-pack workspace build`).
  - The packs are byte-identical.
  - `verify_container` returns equal manifests.
  - The build reports are equal.
- **Real data:** the Noble gases pack the CLI built on 2026-12-02 (`wiki-pack build`, PACK-002) and the one the app built that night (PUI-004) have the same SHA-256, `9b09d9ae74f509ced774f94056eb19a6ed71bd737f9d096c211686e6d4bbf5c9` (2,113,786 bytes). The app's pack exported by `wiki-pack workspace export` also has that SHA-256 and verifies (22 objects, 2,110,037 payload bytes).
- **Same estimate:** on the app's real workspace, `wiki-pack workspace estimate simplewiki-noble-gases` gave the numbers the app showed: 9 articles; 19 images, 2,752,388 bytes to download, a 2,113,786-byte pack installing as 2,110,037, 260,194 bytes saved by sharing images, and 6,976,211 bytes needed while building. `--json` prints the app's DTO shape, `{estimate, freeBytes}`.

## Same error states

- **Build failures:** in the parity test, a dump member with the pinned name but other bytes fails the direct build with an error. The job fails with `JobError::Build` of exactly that text, records it as its `error` (shown in My Packs and by `wiki-pack job status`), and offers no pack.
- **Workspace refusals:** `the_workspace_cli_estimates_builds_and_fails_as_the_app_does` checks that the CLI prints the library's own error text, which the app also shows.
  - Building before the source is imported.
  - Estimating an unknown definition.
  - Cancel, log or export of an unknown job.
  - Exporting a job with no finished pack.
  - It also checks: the estimate JSON equals `Workspace::estimate` field for field; a cancel from the CLI leaves the job cancelled in the workspace listing the app reads; and the log shows "cancel requested".
- **Neutral wording:** "the dump member … is not imported into this workspace yet" replaces the app-only "… under Source Data first", so it reads right in both.

## Tests

1,576 Rust workspace tests (two new), 68 desktop, 153 frontend; fixture provenance verified.

## CI

`f5ee0b87`: [Rust workspace 47063486848](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47063486848), [Platform shells 47063486414](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47063486414), [Desktop Windows and macOS 47063486553](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47063486553), [Desktop launch smoke 47063486562](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47063486562) and [Android FFI bridge 47063486506](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47063486506) (`OK (64 tests)`) passed.

## Not yet

- **Real CLI workspace build:** the CLI's `workspace build` was not run end to end against the network. It is the same `create_job` + `BuildJob::run` the app ran (PUI-004), and the direct CLI build was run for real (PACK-002) with a byte-identical result.
- **Maps in the app:** map sources are CLI-only.
