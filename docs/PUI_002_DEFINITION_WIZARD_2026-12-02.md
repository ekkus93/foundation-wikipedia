# PUI-002 — the Create Pack wizard (2026-12-02)

Create Pack in the desktop Pack Builder (PUI-001) now makes and edits pack definitions instead of only adding definition files. This builds on PACK-002 (definitions that choose by category from the dump's tables) and PACK-005 (the curated Simple English definitions). Code: `c385e4b0`.

## What was built

- **Topic tiles:** Mathematics, Physics and Computer Science are offered as tiles ("Simple English · 495 / 447 / 470 articles", with their categories). They are the committed `tools/wiki-pack/definitions/simplewiki-*` definitions, built into the app (`wiki_pack_builder::curated::simple_english_tiles`). A tile, Start a blank definition (same dump and tables, no categories) or Edit on a saved definition opens the wizard.
- **Wizard, Basics:** name, definition ID (read-only when editing) and pack ID.
- **Wizard, Content:**
  - Categories as removable chips, with Add a category (typed names normalise to `Category:Title`).
  - Subcategory levels to follow (0–10) and Most articles (1–500, one pack's limit).
  - Articles to add and to leave out (one title per line) and page IDs to add and to leave out.
  - Recursion warnings while editing:
    - one level: "can bring in loosely related categories";
    - two or more: "can multiply the articles many times over and reach unrelated topics (on Simple English, Physics at 2 levels reaches Calendars and Time zones)";
    - several categories with subcategories: these overlap.
- **Wizard, Advanced:** wiki, language, dump date, dump file and the two checksums, whether to choose by category, and the five table SHA-256s.
- **Saving:** problems are named before saving, mirroring the native checks, and the native side checks the definition again (`PackDefinition::parse`). Saving under an existing ID replaces that definition; a new definition cannot take another's ID.
- **Import category tables… (per definition):** copies the five `.sql.gz` files from a chosen folder into the workspace beside the dump member, each checked against its pinned SHA-256, all or nothing (`Workspace::import_tables`). `tables.json` records sizes, so the list can say "Category tables imported" without re-hashing. The CLI has the same action: `wiki-pack workspace <root> import-tables <definition-id> <tables-dir>`.
- **Preview selection:** resolves the saved definition against its imported tables, before anything is downloaded.
  - It shows the article count, categories (largest first, hidden ones marked skipped), redirects, disambiguation pages, the resolver's warnings and every selected title.
  - Depth-limit warnings are folded into one line.
  - The preview counts up to 50,000 articles, so a selection over the definition's limit is reported with its size ("This selects 1952 articles, more than the 500 this definition allows, so a build would stop…") instead of failing.
  - Resolver errors are in plain words.
  - A preview is cleared when its definition is saved again.

## Seen in the running app

Desktop dev build on a virtual display, with a separate data folder (the real app data was not touched), and the real simplewiki 2026-11-01 tables.

1. Create Pack showed the three tiles. The Physics tile opened the wizard with its name, IDs and Category:Physics at depth 1.
2. I added Optics, set depth 2, which showed both recursion warnings, left out "Calendar" and added page ID 50759. Saving showed "Saved definition simplewiki-physics."
   - The file held exactly those rules: two roots, depth 2, limit 500, `exclude: ["Calendar"]`, `include_page_ids: [50759]`, five table digests.
3. Category tables were imported (112 MB, every SHA-256 checked) through the CLI command above, because the GTK folder dialog does not take synthetic key presses on the virtual display.
   - The list then showed "Category tables imported" and Preview selection.
4. The first preview reported "resolving the topic: TooManyPages". That led to the counting and wording changes above. The second preview showed "This selects 1952 articles, more than the 500 this definition allows…", 94 categories, 3 redirects resolved, 4 disambiguation pages, and the grouped depth-limit warning ("…in 51 categories: Alternative energy, Astrophysics, Atoms, Biophysics, Birth, Birthdays, Blind people, Blind sports and 43 more.").
5. Edit reopened the definition with every rule: Physics and Optics, depth 2, limit 500, "Calendar", 50759. I removed Optics and set depth 1; saved, the file held one root and depth 1 with the exclusion and page ID kept.
   - The preview then gave 447 articles from 17 categories, the same as the committed Physics manifest.
   - A stale preview of the old rules was still shown after the save; it is now cleared.

## Tests

- `packDefinitionDraft` (frontend, 9 tests):
  - each committed definition, the science sample included, reads into a draft and writes back byte-identical (same fields, same order, so the same SHA-256);
  - edits to categories, depth, limit, titles and page IDs survive save and reopen;
  - each refusal is named;
  - recursion warnings by depth;
  - category, title and page-ID input parsing;
  - a blank definition from a tile;
  - strict reading of tiles and previews;
  - the over-limit sentence;
  - folded depth-limit warnings.
- Workspace (Rust):
  - `a_saved_category_definition_reopens_and_edits_without_losing_rules`;
  - `category_tables_import_checked_and_the_definition_previews` (a wrong table digest keeps nothing; importing again copies nothing; the preview's pages and the hidden-category warning; counting past a limit of 1; a replaced table is noticed).
- Curated: `every_curated_topic_has_a_simple_english_tile`.
- Totals: 1,570 Rust workspace tests, 67 desktop, 146 frontend.

## CI

`c385e4b0`: [Rust workspace 46928352477](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928352477), [Platform shells 46928352488](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928352488), [Desktop Windows and macOS 46928352355](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928352355), [Desktop launch smoke 46928352391](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928352391) and [Android FFI bridge 46928352554](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46928352554) (`OK (64 tests)`) passed.

## Not yet

- **Folder dialog:** importing tables through the folder dialog was not completed on the virtual display (see above); the same library call was used through the CLI.
- **Preview scope:** the preview counts categories and page IDs. Titles added or left out apply at build time and are not yet reflected in its count (PUI-003, selection review).
- **Build and estimate:** starting a build, its estimate and progress from the wizard are PUI-004.
- **Downloads:** downloading dumps and tables is still done outside the app.
