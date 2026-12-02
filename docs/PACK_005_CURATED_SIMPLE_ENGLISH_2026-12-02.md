# PACK-005 — curated topics as Simple English definitions with their page IDs (2026-12-02)

The three curated seeds (Mathematics, Physics, Computer Science; `wiki_pack_builder::curated`) had only been resolved against synthetic graphs. With topics now resolvable from the public dump's category tables (PACK-002, `bb7ca9b5`), they were measured on real data. The owner chose Simple English first (2026-12-02): enwiki's five tables are 7.1 GB and disk space is short, so the enwiki seeds remain unmeasured. Code: `c836d69b`.

## Coverage and fan-out (simplewiki 2026-11-01)

Each seed's own root at increasing depth:

| Seed root | Depth 0 | Depth 1 | Depth 2 |
|---|---|---|---|
| Category:Mathematics | 193 | 514 (26 categories, 1 hidden) | 1,689 (91) |
| Category:Physics | 148 | 447 (17, 1 hidden) | 1,662 (72) |
| Category:Computer science | 193 | 1,029 (26) | 2,395 (130) |

- **Why the seeds' depth 2 can't be one pack:** it is far beyond the builder's 500-article pack cap.
- **Off-topic subcategories at depth 1:** these are what a reviewer would cut.
  - Mathematics brings in two mathematics-education TV series categories, Mathematical societies and competitions.
  - Computer Science brings in Software (225 articles, mostly individual products) and Robots.
  - Physics at depth 2 reaches Calendars, Birthdays and Time zones through Time.

## The definitions

Kept in `tools/wiki-pack/definitions/` as editable pack definitions (PACK-002 `categories`), with the five tables pinned by SHA-256. Each sits beside `simplewiki-<id>.pages.tsv`, the page-ID manifest it resolves to (`page_id<TAB>title`, ascending). The manifest SHA-256 is the digest of that file, the same value `resolve-dump-topic` and a build report.

| Definition | Rules | Articles | Manifest SHA-256 |
|---|---|---|---|
| `simplewiki-physics` | Category:Physics, depth 1 | 447 | `6ce163e8…` |
| `simplewiki-mathematics` | 9 roots, depth 0: Mathematics, Functions and mappings, Numbers, Equations, Fields of mathematics, Mathematical constants, Geometry, Algebra, Calculus | 495 | `04871a0b…` |
| `simplewiki-computer-science` | 10 roots, depth 0: Computer science, Theoretical computer science, Computer programming, Data structures, Artificial intelligence, Databases, Computer architecture, Computer graphics, Numerical analysis, Algorithms | 470 | `9b1cf76e…` |

Roots were chosen to keep each topic under 500 articles, leaving out the off-topic subcategories above. Statistics (101), Cryptography (108) and Computer security (45) were also left out for size; adding them back makes the pack too big.

`wiki-pack resolve-definition [--json | --manifest] <definition.json> <tables-dir>` resolves a definition and refuses tables whose SHA-256 differs from the pinned one. `--manifest` prints exactly the committed file.

## Tests

- `curated_definitions`: every curated seed has `simplewiki-<id>.json`, which parses, chooses by category and starts from the seed's own roots, and a manifest that is well formed, ascending, unique and within the page limit.
- Opt-in `curated_definitions_resolve_to_their_committed_page_ids` (`FOUNDATION_SIMPLEWIKI_TABLES=<dir>`): re-resolved all three from the real tables and matched the committed manifests byte for byte. It took 6.7 minutes in a debug build.
- CLI, on synthetic tables: `resolve-definition --manifest` gives the expected pages; a definition pinning a different `page` digest is refused.
- 1,566 Rust workspace tests.

## CI

- `c836d69b`: [Rust workspace 46895822468](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46895822468) and [Platform shells 46895822718](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46895822718) passed. These are the workflows the change's paths trigger; the Android and desktop workflows were not triggered.

## Not yet

- **enwiki:** the original enwiki seeds (depth 2, 50,000-page limit) are not measured on enwiki tables.
- **Desktop:** the desktop builder does not list these definitions as topic tiles (PUI-002).
- **Real packs:** none of the three was built into a pack. That is 450–500 articles each through the public API with their images, roughly an hour or more per pack; Noble gases (9 articles) was built for PACK-002.
- **Fixture snapshots in CI:** "independent fixture snapshots" are the real tables (opt-in) and the synthetic tables in CI. No reduced real-data table fixture is committed, because fixtures need per-row Wikimedia provenance.
