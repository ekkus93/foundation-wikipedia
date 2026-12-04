# PACK-002 — a bounded related-articles option from public dump data (2026-12-04)

PACK-002's second sub-box asks for cycle, administrative-category and runaway-recursion detection, plus "a bounded related-article option".
- **Detection** was already done on the public dump's category graph ([PACK_002_PUBLIC_DUMP_CATEGORIES_2026-12-02.md](PACK_002_PUBLIC_DUMP_CATEGORIES_2026-12-02.md)):
  - cycles are traversed once;
  - hidden categories are administrative and never expanded;
  - depth, category, membership and edge budgets stop runaway recursion, with warnings.
- **What was missing:** the related-article option from public data. The earlier note said it "would need the very large `pagelinks` table". It now uses that table.

## Why ranked, not followed

The resolver already had an option that follows links a set number of hops (`expand_related_links`), with its own limits. From a category topic, one hop takes in every year, country and identifier the articles link to, and it fails at the page cap.

So the new option ranks instead:
- The articles the topic links to are ranked by **how many of the topic's articles link to them**.
- Those linked from at least `min_links` of them are added, most linked first, at most `max_pages` of them (≤ 500).

**Hubs:** an identifier such as *International Standard Book Number* is linked from almost every article through citation templates. Each candidate's links from articles across the whole wiki are therefore counted too:
- Between candidates the topic links equally often, the one with fewer links wiki-wide comes first; it is the more specific to the topic.
- `max_wiki_links`, when set, leaves out candidates linked more often than that wiki-wide.

Remaining ties go to the lower page ID. The same tables and rule always add the same pages.

## What was built

**`dump_related.rs`** (`wiki-pack-builder`):
- **Links:** read from the same dump generation's `pagelinks` table, in the 2025 layout `pl_from`, `pl_from_namespace`, `pl_target_id`. Any other layout is refused before a row is read.
- **Resolution:** through `linktarget`, `page` and `redirect`.
  - A link to a redirect counts for its target.
  - Red links, broken and double redirects, and links into other namespaces are dropped.
  - Only links from articles (namespace 0) count.
- **Never added:**
  - disambiguation pages (`page_props`);
  - the topic's own articles;
  - pages the definition excludes by ID.
- **Memory:** follows the topic's own links. `pagelinks` is streamed twice: once for the topic's links, once to count the candidates' links wiki-wide.
- **Checks:** the five category tables must have the same SHA-256 as in the topic's own resolve, so a table changed in between is refused.

**Definitions:**
- **The rule:** `categories.related` is `{ "min_links", "max_pages", "max_wiki_links"? }`. Unknown fields are refused.
- **The pin:** with a rule, `categories.tables` must also pin `pagelinks` by SHA-256. Without one, it must not.
- **Unchanged:** definitions without a rule serialise and hash exactly as before.

**One resolve for every caller:** `CategoryTopic::resolve` resolves the categories, checks every pinned table and applies the rule. It is used by:
- `wiki-pack build` and durable jobs;
- the desktop workspace's preview;
- `wiki-pack resolve-definition`.

They cannot disagree about the page-ID manifest, which now includes the added pages.

**Import:** `wiki-pack import` and the workspace's table import copy `pagelinks` with the five tables, checked against the pin, all or nothing.

**`wiki-pack resolve-dump-topic --related <min-links> <max-pages> [--hub-limit <n>]`** previews it. The text and `--json` reports list every added article with both counts.

## Real data (simplewiki, 2026-11-01)

The six tables (188 MB) were downloaded from dumps.wikimedia.org and matched the published SHA-1 sums. `pagelinks` is 84 MB compressed, 487 MB of SQL.

**Category:Noble gases**, depth 0, with `--related 2 15`, about 29 s:
- *Nitrogen* (linked from 9 of the 9 articles, 486 times wiki-wide), *Periodic table* (8; 291), *Helium* (8; 337).
- **A hub:** *International Standard Book Number* (8; **24,150**). With `--hub-limit 2000` it is left out.
- **Navigation boxes:** then come elements such as *Dysprosium*, *Bohrium* and *Hassium* (7 each, about 172 wiki-wide). The periodic-table navigation box links every element from every element article. `pagelinks` records links from templates like any other, so this rule cannot tell them apart. The report makes them visible for the reviewer.

**Category:Physics**, depth 0, `--related 10 20 --hub-limit 2000`:
- 148 articles plus 20 related ones: *Atom* (25; 576), *Electron* (24), *Energy* (22), *Light*, *Quantum mechanics*, *Photon*, *Gravity*, *General relativity*, *Particle physics*, *Proton*, and others.
- The `--json` output was byte-identical for the root spelled `Category:Physics` and `Physics`.

**A real pack:** `simplewiki-noble-gases-related` is the noble-gases definition plus `{"min_links": 8, "max_pages": 2, "max_wiki_links": 2000}`.
- **Import:** `wiki-pack import` copied the 488 MB member and **6** tables, each SHA-256 checked.
- **Resolve:** `resolve-definition` gave the 9 category articles plus *Nitrogen* and *Periodic table*. Manifest SHA-256: `36eda949…88b8`.
- **Build:** `wiki-pack build` gave 11 articles and 32 images, a 4.5 MB pack, in 4 minutes. Its `topic_manifest_sha256` equals the resolver's.
- **Verify and install:** `wiki-pack verify` checked the envelope (35 objects). The opt-in `real_pack_install` test installed it and served all 32 images (18 JPEG, 5 PNG, 9 SVG).

## Tests

**`dump_related`:**
- ranking, ties broken by wiki-wide links;
- a redirect counted for its target;
- red links, broken redirects, other namespaces, disambiguations, the topic's own articles and categories left out;
- the page cap, the threshold, exclusions and the hub limit;
- out-of-range rules refused;
- the same result twice;
- a table changed since the topic's resolve refused;
- an old `pagelinks` layout refused;
- `CategoryTopic::resolve` with a rule adds the pages to the manifest, refuses a `pagelinks` file that is not the pinned one, and does not read `pagelinks` without a rule.

**`pack_build`:**
- a rule needs the `pagelinks` pin and in-range limits;
- a `pagelinks` pin without a rule is refused;
- an unknown field in the rule is refused;
- the canonical JSON.

**CLI:** `resolve-dump-topic --related` adds the article both topic articles link to and does not count a talk page's link. `--hub-limit` leaves it out, and `--hub-limit` without `--related` is refused.

**Locally:** `wiki-pack-builder` and `wiki-pack`: fmt, clippy (`-D warnings`) and 46 test suites passed.

## CI

**`cf1f7c6b`** (exact head), all three workflows passed:
- [Rust workspace 47440796528](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47440796528);
- [Platform shells 47440796498](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47440796498);
- [Android FFI bridge 47440796529](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47440796529), `OK (72 tests)`.

## Not yet

- **Navigation-box links:** not told apart from links in the article text (that would need `templatelinks` or the wikitext).
- **Desktop:** the Pack Builder cannot yet edit category rules, related rules included (PUI-002/003). Definitions with a rule build and preview through the workspace.
- **Scale:** enwiki was not run. Its `pagelinks` is tens of GB, read twice.
