# PACK-002 — leaving out links that come from transcluded templates (2026-12-05)

The related-articles rule ([PACK_002_RELATED_ARTICLES_2026-12-04.md](PACK_002_RELATED_ARTICLES_2026-12-04.md)) ranks pages the topic's articles link to, using the public dump's `pagelinks`. Its known gap: **navigation boxes** count like text. For `Category:Noble gases` the periodic-table box links every element from every element article, so *Dysprosium*, *Bohrium* and *Hassium* came out as "related" (7 of 9 articles each).

This adds an opt-in rule field that leaves such links out. It is off by default; definitions and results without it are unchanged.

## What was built

**Rule:** `categories.related.skip_template_links` (boolean, default false, omitted from the JSON when false, so existing definitions serialise and hash exactly as before).

**How a link is judged a template link.** MediaWiki's `pagelinks` already records a template's links as links of every article that transcludes it. So a link A -> B from a topic article A is left out when:
1. A transcludes a template T (`templatelinks`: `tl_from` = A, `tl_target_id` names T in `linktarget`, namespace 10), and
2. T's own page links to B (`pagelinks` rows with `pl_from_namespace` = 10 and `pl_from` = T's page ID).

Nested templates need no extra work: `templatelinks` of A already lists every template A transcludes, however deep.

**Passes and memory** (bounded by the topic, as before). With the option the reads are:
- `pagelinks` pass 1 (topic articles' targets, as before);
- `templatelinks`: only rows from the topic's articles (namespace 0), capped at 1,000,000 rows (`TooLarge` beyond);
- `linktarget`: also keeps the namespace-10 titles of those templates;
- `page` pass 3: also finds those templates' page IDs;
- one new `pagelinks` pass (pass 3): keeps only rows from those templates' pages, and only for targets the topic's articles link to;
- the rest as before (redirects, `page_props`, wiki-wide count pass).

So `pagelinks` is read three times with the option (twice without), and `templatelinks` once.

**Pins and layout.** With the option, `categories.tables` must also pin `templatelinks` by SHA-256 (and must not without it): `table_names()` adds it, validation requires it, `resolve` refuses a file that is not the pinned one, and `import` / the workspace's table import copy it through `table_names()` like `pagelinks`. The 2025+ layout is `tl_from`, `tl_from_namespace`, `tl_target_id` (checked against the real simplewiki 2026-11-01 dump); any other layout is refused before a row is read. Without the option the file is not opened.

**Wiki-wide counts** (used for ordering and `--hub-limit`) still count every link, including template ones, and a target whose topic links were all template links is still counted, so a left-out link never makes a page look more specific.

**CLI:** `wiki-pack resolve-dump-topic --related <min> <max> [--hub-limit <n>] [--skip-template-links] ...`. `--skip-template-links` without `--related` is refused. The text report adds "N links from templates the articles transclude left out (templatelinks SHA-256 ...)"; `--json` adds `template_links_left_out` and `templatelinks_sha256`.

Files: `crates/wiki-pack-builder/src/dump_related.rs`, `dump_categories.rs`, `pack_build.rs`, `tools/wiki-pack/src/resolve_topic.rs`, `tools/wiki-pack/tests/cli.rs`.

## Real data (simplewiki, 2026-11-01)

`simplewiki-20261101-templatelinks.sql.gz` (45 MB) was downloaded from dumps.wikimedia.org and matched the published SHA-1 (`8b99638626cced0330a2f2806a6c321b5ddfae70`). `Category:Noble gases`, depth 0, `--related 2 15 --hub-limit 2000`, release build, about 57 s without and 50 s with the flag (file caches warm).

**Without** (as before): Nitrogen 9 (486 wiki-wide), Periodic table 8 (291), Helium 8 (337), then Dysprosium, Bohrium, Hassium, Roentgenium, Europium, Praseodymium, Holmium, Meitnerium, Darmstadtium, Hafnium, Fermium, Berkelium (7 each, about 172 wiki-wide): twelve of the fifteen are navbox elements.

**With `--skip-template-links`** (1,478 links left out):
- List of elements 5 (32), Air 4 (279);
- Nobel Prize in Chemistry 3 (314), Chemical element 3 (380), Chemistry 3 (614), Greek language 3 (1403);
- John William Strutt, 3rd Baron Rayleigh 2 (5), Octet rule 2 (9), Gas discharge lamp 2 (9), Diatomic molecules 2 (10), Neon lamp 2 (18), Welding 2 (45), Half-life 2 (150), Pressure 2 (247), Atmosphere 2 (302).

All the element pages are gone and what is left is topical (rayleigh, lamps, welding, the octet rule).

## Limits

- **Text links that are also in the box are lost.** `pagelinks` cannot tell a link in the article text from the same link in a transcluded template, so such a link is left out too. That is why *Nitrogen*, *Helium* and *Periodic table* (genuinely related, and linked in the text) are gone from the list above. The option trades recall for precision; it is not a precise "text only" mode (that would need the wikitext).
- **A template's page links are over-approximate:** links in its `<noinclude>` documentation, or ones a template shows only for some parameters, are treated as links of the box (a rare over-drop). A template that links conditionally and was transcluded without that link is the opposite case (under-drop, rare).
- Matching is by link target ID: a box linking through a redirect and a text link straight to the article are different targets, so only the redirect's is dropped.
- The extra `pagelinks` pass costs time on a large wiki (enwiki not run; its `pagelinks` is tens of GB, read three times).
- Only simplewiki was run. Real-data results were not turned into a pack, so the signed-pack path was not exercised. The desktop wizard can set the option ([PUI_002_RELATED_RULE_2026-12-05.md](PUI_002_RELATED_RULE_2026-12-05.md)), but a build with it was not run there.

## Tests

`dump_related` (tiny synthetic SQL tables; no network):
- a navbox-only link (Earth, Mars) is dropped and the left-out count is 5;
- a link in a transcluded template and from another article through a redirect (Sun) keeps only the article that does not transclude the template;
- a link not in the template (Moon) and a template used only outside the topic change nothing;
- the wiki-wide count stays 3 for Sun;
- without the flag the result equals the old one and `templatelinks` is not read (no digest, a missing or bad-layout file is fine);
- a `templatelinks` layout that differs is refused before reading rows (`Sql("templatelinks", _)`), a missing file is an error only with the flag;
- `CategoryTopic::resolve` with the flag adds the same pages, reports the left-out count and refuses a `templatelinks` file that is not the pinned one.

`pack_build`: the flag needs the `templatelinks` pin (and a pin without the flag, or a malformed digest, is refused); the canonical JSON omits the field when false and has it when true.

`wiki-pack` CLI: `--skip-template-links` without `--related` is refused; with `--related` and no `templatelinks` file it fails naming the table; with the file the report has the left-out line.

**Locally:** `cargo fmt --all -- --check`, `cargo clippy -p wiki-pack-builder -p wiki-pack --all-targets --locked -- -D warnings` and `cargo test -p wiki-pack-builder -p wiki-pack --locked` (366 tests) passed.

## CI

**`63cc2bae`** (exact head, containing `9415c268`, `2520e109` and `b5c6a3a8`), all five workflows passed:
- [Rust workspace 47505616342](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616342), including the new tests;
- [Platform shells 47505616435](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616435);
- [Android FFI bridge 47505616287](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616287), `OK (72 tests)`;
- [Desktop Windows and macOS 47505616480](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616480);
- [Desktop launch smoke 47505616311](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47505616311).
