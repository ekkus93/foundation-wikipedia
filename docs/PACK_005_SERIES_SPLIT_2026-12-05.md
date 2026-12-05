# PACK-005: splitting a subject into a series of packs, and the maths series (2026-12-05)

This is step 3 of the owner's complete maths and science series:
- [Step 1](PACK_005_WIKIPROJECT_TAGGED_SCIENCE_2026-12-05.md) chose articles by their WikiProject tags.
- [Step 2](PACK_005_MATHS_SELECTION_2026-12-05.md) produced the maths selection: 29,368 articles, without biographies, as the owner confirmed.

One pack holds at most 500 articles, so the selection becomes a series of pack definitions.

## One dump member per pack

enwiki's current-content dump for 2026-11-01 (`other/mediawiki_content_current/enwiki/2026-11-01/xml/bzip2/`) is **19 members**:
- each holds a range of page IDs, such as `enwiki-2026-11-01-p10p1108870.xml.bz2`;
- each is 2.2–2.8 GB compressed.

A build streams and checksums its whole member. So **each pack of a series takes its articles from one member only**:
- a build reads one member of about 2.5 GB, not the whole wiki;
- within a member, the articles are in title order and shared evenly between as few packs as the limit allows.

The cost is a few more packs than a straight split (69 rather than 59). Packs are also not alphabetical across the series, but the apps will search across installed packs.

The definitions name their articles in `include` rather than as a category topic. A build then reads no category tables, and the selection is the manifest itself.

## The code

`wiki_pack_builder::series`:
- **`SeriesSource::from_inventory`** reads the page-range members of one project and generation from the generation's `SHA256SUMS`, and pins the inventory's own SHA-256. It ignores other files, and refuses malformed lines and overlapping ranges.
- **`split_series`** splits a page-ID manifest into packs of at most `pack_size`:
  - each pack is from one member, with its articles in title order and in even shares;
  - packs are named `<prefix>-NN` and `<name> N of M`;
  - each definition is checked with `PackDefinition::validate`;
  - page IDs that no member holds are returned separately.

**`wiki-pack split-series [--pack-size <n>] <manifest.tsv> <SHA256SUMS> <project> <language> <YYYY-MM-DD> <id-prefix> <name> <new-dir>`** writes into a new directory, refusing an existing one:
- one definition per pack;
- `series.json`, which gives the manifest's and inventory's SHA-256, each pack's definition SHA-256, member, article count and first and last title, and the articles left out.

## The maths series

**Inputs:**
- The step 2 manifest, SHA-256 `2566aa0a…4431`.
- The content dump's `SHA256SUMS`, SHA-256 `7175bc0a…2175`, fetched from dumps.wikimedia.org.

**The result:** `enwiki-maths-01` to `enwiki-maths-69`, named "Mathematics 1 of 69" and so on, holding **29,363 articles** from all 19 members.
- **Pack sizes:** 262 to 500. Four packs have 200–299 articles, 10 have 300–399, 49 have 400–499 and 6 have 500.
- **Examples:**
  - pack 1 runs from *\*-algebra* to *Bayesian network*;
  - pack 69 runs from *(n, m)-category* to *−2*.
- **Left out:** five articles were created after the content dump's last page (84,667,105), because the category tables are a little newer than the content dump. They are *The Enjoyment of Mathematics*, *CSSR algorithm*, *Inwon Kim*, *Mariya Soskova* and *Thorp shuffle*. A later dump will hold them.
- **Location:** the definitions and `series.json` (SHA-256 `549845b2…e3d2`) are on the build card, not in git.

## Not yet

- **Members:** download each member when its packs are built, checking it against the pinned SHA-256.
- **Building:** reduced images, then a trial build of one maths pack.
- **Apps:** cross-pack search, and bulk import on Android.

## Tests

- **`series`:**
  - members come in page order, whatever the inventory's order;
  - a page in a gap, before the first range or after the last is in no member;
  - overlapping ranges, malformed lines and another project's members are refused;
  - seven articles in one member at three a pack give packs of 3, 2 and 2 in title order;
  - each pack is pinned to its member's SHA-256 and the inventory's;
  - the same input gives the same series;
  - pack sizes 0 and 501 and an invalid prefix are refused.
- **CLI:**
  - `series.json` and the definitions;
  - the articles in no member;
  - an existing output directory is refused.

## CI

**`22c618ca`** (exact head), all three workflows passed:
- [Rust workspace 47532417820](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47532417820), which ran `each_pack_comes_from_one_member_with_even_title_ordered_shares` and `cli_splits_a_manifest_into_a_series_of_definitions_one_member_each`;
- [Platform shells 47532417828](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47532417828);
- [Android FFI bridge 47532417880](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47532417880), `OK (72 tests)`.
