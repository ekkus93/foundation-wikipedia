# PUI-002 — the related-articles rule in the definition wizard (2026-12-05)

PACK-002's related-articles rule ([PACK_002_RELATED_ARTICLES_2026-12-04.md](PACK_002_RELATED_ARTICLES_2026-12-04.md)) and its navigation-box option ([PACK_002_TEMPLATE_LINKS_2026-12-05.md](PACK_002_TEMPLATE_LINKS_2026-12-05.md)) could only be set by editing definition files. The desktop Pack Builder's wizard now edits both, and its review lists what the rule adds.

## What changed

**Content step** (category definitions only): a "Related articles" fieldset, off by default.
- **Add related articles** turns the rule on. It then asks for:
  - the minimum number of topic articles that must link to an article;
  - at most how many articles to add (≤ 500);
  - an optional hub limit (links wiki-wide);
  - the SHA-256 of the dump's `pagelinks.sql.gz`.
- **Leave out links from navigation boxes** asks for the SHA-256 of `templatelinks.sql.gz`. A note says that genuinely related articles can be dropped too.
- The checks match the builder's (`RelatedLinks::valid()` and the table pins), worded plainly.
- **Turning the rule off** removes it and its pins. The definition then saves byte for byte as before; a test checks this against the committed physics definition.
- **Importing:** the existing "Import category tables…" copies and checks the extra tables with the five. Their digests are typed in, as the five are when a definition is not started from a tile; they are not taken from imported Source Data.

**Review before building:**
- The summary adds "+ N related".
- A "Related articles added" list shows each article, "linked from X topic articles, Y wiki-wide".
- An article the definition leaves out by title is dropped from that list as well as from the selection.

**Code:**
- `desktop/src/packDefinitionDraft.ts`, `desktop/src/PackBuilder.tsx`;
- `desktop/src-tauri/src/pack_builder.rs`: the preview returns the related pages;
- `crates/wiki-pack-builder/src/workspace.rs`: title exclusions applied to the related list.

## How it was made

Two Sonnet subagents worked in separate git worktrees:
- the wizard work (`188575c3`);
- the navigation-box option (`b1300e24`).

Both were cherry-picked onto `master` and checked together. Combining them exposed a gap: the desktop read a saved rule without `skip_template_links`, then saved it back without it while keeping the `templatelinks` pin. The builder refuses that pin-without-option combination. The draft now carries the option, writes it in the native field order, and pins `templatelinks` only while it is on.

## Tests

- **Desktop** (`desktop/scripts/packDefinitionDraft.test.mjs`):
  - the rule round trip in native field order;
  - absent when off;
  - validation messages and strict reading;
  - preview parsing with both counts;
  - the navigation-box option: round trip, the `templatelinks` pin required and dropped when off, and a non-boolean value refused.
- **Rust** (`workspace.rs`): `a_related_rule_pins_pagelinks_imports_it_and_its_pages_are_previewed`. It covers:
  - import refused without the `pagelinks` pin;
  - six tables imported;
  - the related page listed with both counts and included in the total;
  - a title exclusion applied.

## Not verified

- **Not seen in the running app.** The UI was typechecked, linted and unit-tested, but no one has opened the wizard and clicked through it.
- **The Tauri preview command has no unit test** (it needs an app handle). Its data comes from the tested workspace preview.
- **Pre-existing clippy findings:** `cargo clippy` on the Tauri crate reports six lint errors in code this change did not touch (`lib.rs`, `pack_chat.rs`, `local_ai_profiles.rs`). CI does not run clippy on that crate.

## CI

**`63cc2bae`** (exact head, containing `9415c268`, `2520e109` and `b5c6a3a8`), all five workflows passed:
- [Rust workspace 47505616342](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616342), including the new tests;
- [Platform shells 47505616435](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616435);
- [Android FFI bridge 47505616287](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616287), `OK (72 tests)`;
- [Desktop Windows and macOS 47505616480](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616480);
- [Desktop launch smoke 47505616311](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616311).
