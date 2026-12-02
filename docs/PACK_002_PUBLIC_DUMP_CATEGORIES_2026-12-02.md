# PACK-002 — topics resolved from public dump category tables (2026-12-02)

Until now the topic resolver (`wiki_pack_builder::selection`) only had a category graph from the paid Enterprise source (SRC-002, owner hold). The owner decided pack builds use the free public dumps (PACK-004), so the graph now comes from the same dump generation's SQL tables. Code: `12a657f8` (SQL reader, resolver, CLI), `69c6f3c8` (desktop lock), `bb7ca9b5` (definitions, import, build).

## What was built

- **SQL table reader** (`dump_sql.rs`): streams one gzipped `mysqldump`/MariaDB table a row at a time. It accepts only that shape (comments, `SET`/`DROP`/`LOCK`, one `CREATE TABLE`, `INSERT … VALUES`). The table's column names must be exactly the expected ones (Wikimedia changed `categorylinks` in 2025), so a changed layout fails instead of being read with the wrong meaning. Strings, rows, lines and the decompressed size are bounded. Unknown escapes, other tables' rows, `DELETE`/`UPDATE` and truncation are refused. The digest it reports is of the compressed file.
- **Category graph from the dump** (`dump_categories.rs`): reads `page`, `linktarget`, `categorylinks`, `redirect` and `page_props`. `categorylinks` is read once per depth level and only the reachable categories are kept, so memory follows the topic, not the wiki.
  - Hidden categories (`hiddencat`, used for maintenance and tracking) are administrative and never expanded.
  - Only namespace-0 members count as articles.
  - Member redirects resolve to their target. A redirect to a missing page, another namespace or another redirect is left out and listed.
  - Disambiguation pages (`disambiguation` property) are flagged.
  - Traversal, cycles, limits and warnings are the shared `resolve_with_redirects`.
  - The output is a sorted page-ID manifest (`page_id<TAB>title`) and its SHA-256.
- **`wiki-pack resolve-dump-topic`**: shows counts, categories reached (largest first), hidden categories skipped, disambiguations, redirects, warnings and the manifest SHA-256 before anything is fetched. `--json` lists every category and page.
- **Definitions** (`PackDefinition.categories`, optional): roots, depth (≤ 10), page limit (≤ 500, the builder's cap), page IDs to include or exclude, and the SHA-256 of each of the five tables.
  - Definitions without it serialise and hash exactly as before: the science sample still hashes `97fe3de8…`.
  - `wiki-pack import` copies the five tables with the member, each checked against the definition, all or nothing.
  - `wiki-pack build` and durable jobs resolve the categories first; any table not matching its pinned SHA-256 stops the build before any request.
  - The report records `topic_pages` and `topic_manifest_sha256`.

## Real data (simplewiki, 2026-11-01)

The five tables (111.9 MB) were downloaded from dumps.wikimedia.org and matched the SHA-1 sums the dump publishes (this generation publishes SHA-1 and MD5 sums for SQL tables, not SHA-256).

| Root | Depth | Articles | Categories |
|---|---|---|---|
| Category:Physics | 0 | 148 | 1 |
| Category:Physics | 1 | 447 | 17 |
| Category:Physics | 2 | 1,662 | 72 (1 hidden skipped) |
| Category:Mathematics | 2 | 1,689 | 91 (1 hidden) |
| Category:Computer science | 2 | 2,395 | 130 |

A depth-2 resolve reads all five tables, with three `categorylinks` passes, in about 14 s.

- **Determinism:** two runs gave byte-identical JSON. `physics` and `Category:Physics` gave the same manifest (`133dba91…` at depth 2).
- **Leaks the preview makes visible:** Physics at depth 2 reaches Calendars, Birthdays and Time zones through Time. Depth 1 keeps to physics topics.
- **A real pack from a category:**
  - The `simplewiki-noble-gases` definition (root Category:Noble gases, depth 0) was imported with the 487 MB content member and the tables.
  - It built 9 articles (Argon … Oganesson, William Ramsay) and 19 images into a 2.1 MB pack that verifies.
  - The build's manifest SHA-256 (`f52ab470…`) equals the standalone resolver's.
  - The opt-in `real_pack_install` test installed it and served all 19 images (12 JPEG, 4 PNG, 3 SVG).

## Tests

- `dump_sql`: both row layouts, binary strings, NULLs and reals, a changed schema refused before any row, foreign tables, malformed rows, oversized values and lines, a caller stopping, and gzip with a truncated stream.
- `dump_categories`: subcategories, a cycle, a hidden category, a template member, a file member, a good redirect, a broken redirect, a disambiguation page, depth 0, include, exclude and limits, a missing root, a changed table, the same manifest whatever the root order or spelling, and title normalisation.
- `pack_build`: a definition without categories is unchanged; category rules are validated (roots, depth, limits, page IDs, exactly five table digests, no unknown fields).
- End to end (replayed Wikipedia): a category definition builds the member and its redirect as one article; a wrong table digest stops the build with no request made and no output.
- CLI: `resolve-dump-topic` text and JSON, identical twice, missing root; `import` needs the tables, refuses a wrong one leaving nothing, and imports all six.
- Workspace: 1,565 Rust tests; desktop 67; frontend 137.

## CI

- `bb7ca9b5` (head, includes everything): [Rust workspace 46883924890](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46883924890), [Platform shells 46883924760](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46883924760), [Desktop Windows and macOS 46883924736](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46883924736), [Desktop launch smoke 46883924807](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46883924807) and [Android FFI bridge 46883924947](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46883924947) (`OK (64 tests)`) passed.
- `12a657f8`: Rust workspace, Android FFI bridge, Android Rust ABI and record codec passed; [Platform shells 46881787465](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46881787465) failed because the desktop app's `Cargo.lock` lacked `flate2`, fixed in `69c6f3c8` (CI ran on `bb7ca9b5`, pushed together).

## Not yet

- **Related-article option:** no bounded related-article expansion from public data (it would need the very large `pagelinks` table).
- **Unusual-inclusion warnings:** these remain the resolver's fan-out, depth, redirect, disambiguation and hidden-category warnings, plus the category list. There is no semantic "off-topic" detector.
- **Desktop:** the Pack Builder cannot yet import tables or edit category rules (PUI-002/003). The desktop workspace import copies only the member.
- **Pack size:** one pack still holds at most 500 articles, so broad roots need depth 0 to 1 or exclusions.
- **Scale:** enwiki-scale tables were not run (each `categorylinks` pass would read several GB).
