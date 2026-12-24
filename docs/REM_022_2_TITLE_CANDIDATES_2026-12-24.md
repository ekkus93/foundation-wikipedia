# REM-022.2: which title matches are considered, and their order

Date: 2026-12-24. Requirement: [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022).
Follows the [first ordering fix](REM_022_2_TITLE_RANKING_2026-12-24.md) and the
[full-library check](REM_022_3_FULL_LIBRARY_SEARCH_2026-12-24.md). Host work
only: nothing was run on the phone, and no checklist box is ticked.

## Defects

- Titles beginning with the query were read in byte order and the scan stopped
  after `limit` of them (not after 400, as the first note said).
- On version 3 packs the same scan skipped an article whose redirect name sorts
  just before its title ("Vector (math)" before "Vector (mathematics and
  physics)", which was not among 100 results for "vector").
- "CELL" and "RING" are redirects (to a processor and a protein domain); typed
  "cell" or "ring", they were taken as naming the query.
- Any disambiguated title, then any title beginning with the query, outranked
  every other title holding the word.

## Candidates and their bound

The prefix range scan is gone. A title beginning with "query " holds the
query's words, so it is among the full-text title matches. In
`library/title_search.rs`:

- the article each of four spellings of the query names, by title or redirect;
- every title match's length record (as before), but at most
  `TITLE_CANDIDATES` = **100** article rows: all matches when there are no more,
  otherwise titles with as many words as the query first, then by
  `min(body words, 8,191) / title words`.

The set does not depend on the result limit, so the list for limit 20 is the
start of the list for limit 100. A redirect name that only begins with the
query does not make its article a title match; an article is listed once.

What the bound can leave out: an article with many names but a short text, or a
disambiguated title with many words, on a word with more than 100 title
matches. Against ranking every match (computed outside the library), the first
20 differ by one title for 11 of the 59 queries, by three for "Matrix" and by
six for "the"; for "in", "list" and "of" (not in the set) by 8 to 20. Beyond
place 20 the differences are larger (31 of the 100 for "theory", more for
"the"): places past 20 are the best of the candidates, not of all matches.

## Order

Titles that are the query (exact, redirect, same words) come first, as before.
All other title matches are ranked together by

    (min(body words, 8,191) + 1) × √(names) × form ÷ title words

where names counts the article's title, aliases and redirects, and form is 8
for "query (…)" (whose words are counted as the query's), 2 for a title
beginning with the query, 1 otherwise. A redirect found only by putting the
query in capitals, which the reader did not type, ranks as "query (…)".

The names are counted from `titles_by_pack` (`(pack, page_id)`, covering),
which the [version 8 schema](REM_021_4_SCHEMA_COMPACTION_2026-12-24.md) added.
No schema, pack format or UniFFI change. Wikidata item numbers were considered
and cannot be used: these packs hold none.

### Choice

Each scheme was computed outside the library over every title match of the
version 3 library, with the classes and the capitals rule applied unless noted.
"First" counts the 52 title queries with an expected article. "Judged" grades
places 2 to 10 of water, gravity, cell, theory, group, vector, graph, atom, sun
and DNA (2 a central subject, 1 related, 0 beside the point; at most 180).
**The grades are one judgement, made by the author of the change after seeing
the lists,** and the constants were chosen against the same queries: read the
figures as a comparison, not a measure.

| Scheme | First | Judged |
|---|---|---|
| Previous order, every match considered | 48 | 109 |
| Previous classes, length within each | 51 | 113 |
| Names alone, form 2/2 | 45 | 126 |
| Length alone, form 8/2 | 51 | 102 |
| Length capped, form 8/2 | 51 | 120 |
| Length capped, form 8/2, ÷ title words | 51 | 134 |
| Length uncapped, form 8/2, ÷ title words | 51 | 124 |
| **Length capped × √names, form 8/2, ÷ title words** | **52** | **143** |

With the form weight for "query (…)" at 2 to 4 instead of 8 (length uncapped,
no division, before the capitals rule), 42 to 46 came first: a short "(mathematics)" article loses to a
long article that merely holds the word. Length is needed because names alone
puts it first for only 45; names are needed for "Mercury (element)" (62 names,
"Mercury (planet)" 30) and lift the judged places. The bound of 100 scored 142,
against 143 at 500.

### Places 1 to 10 now

| Query | First ten |
|---|---|
| Water | Water; Water (data page); Water pollution; Water purification; Water scarcity; Water resources; Water politics; Water vapor; Water footprint; Reclaimed water |
| Gravity | Gravity; Gravity assist; Gravity of Earth; Quantum gravity; GRAVITY (Very Large Telescope); Loop quantum gravity; Gravity of Mars; Massive gravity; Anti-gravity; Artificial gravity |
| Cell | Cell (biology); Cell (processor); Cell membrane; Cell signaling; Cell culture; Cell nucleus; Cell cycle; Solar cell; T cell; Stem cell |
| Theory | Theory; Theory of forms; Chaos theory; Game theory; String theory; Attachment theory; Set theory; Gauge theory; Systems theory; Knot theory |
| Group | Group (mathematics); Group action; Norse group; Alibaba Group; Lie group; Group selection; Group testing; Group cohomology; Orthogonal group; Group theory |
| Vector | Vector (mathematics and physics); Vector space; Vector (molecular biology); Euclidean vector; Vector bundle; Disease vector; Vector graphics; Vector field; Four-vector; Vector calculus |
| Graph | Graph (discrete mathematics); Graph coloring; Graph theory; Glossary of graph theory; Line graph; Graph neural network; Graph homomorphism; Graph minor; Graph drawing; Bond graph |
| Atom | Atom; Atom (measure theory); Atom probe; Atom (order theory); Hydrogen atom; Rydberg atom; Helium atom; Atom (Krauss book); Hydrogen-like atom; Atom (programming language) |
| Sun | Sun; Sun in fiction; Sun dog; Sun path; Sun (heraldry); Miracle of the Sun; National Sun Yat-sen University; Faint young Sun paradox; Sun-synchronous orbit; Formula Sun Grand Prix |
| DNA | DNA; DNA repair; DNA sequencing; DNA profiling; DNA polymerase; DNA replication; DNA barcoding; DNA microarray; DNA database; DNA methylation |

Of the titles the check reported missing: "Group theory" is now 11th, "Cell
division" 14th, "Cell wall" 16th. "Theory of relativity" is 29th: it is
considered, but it is a short article (3,228 words) with a three-word title.

## The 59 queries, version 3 library, limit 20

Through `OfflineLibrary::search` (`search_probe rank`). "Before" is the previous
code on the same library. The list for 20 was not the start of the list for 100
for 28 queries before, and for none now.

| Query | Expected | Before | Now |
|---|---|---|---|
| DNA | DNA | 1 | 1 |
| Water | Water | 1 | 1 |
| Gravity | Gravity | 1 | 1 |
| Evolution | Evolution | 1 | 1 |
| Cell | Cell (biology) | 2 | 1 |
| Electron | Electron | 1 | 1 |
| Theory | Theory | 1 | 1 |
| Photosynthesis | Photosynthesis | 1 | 1 |
| Calculus | Calculus | 1 | 1 |
| Energy | Energy | 1 | 1 |
| Light | Light | 1 | 1 |
| Atom | Atom | 1 | 1 |
| Protein | Protein | 1 | 1 |
| Earth | Earth | 1 | 1 |
| Sun | Sun | 1 | 1 |
| Moon | Moon | 1 | 1 |
| Carbon | Carbon | 1 | 1 |
| Oxygen | Oxygen | 1 | 1 |
| Enzyme | Enzyme | 1 | 1 |
| Virus | Virus | 1 | 1 |
| Bacteria | Bacteria | 1 | 1 |
| Mathematics | Mathematics | 1 | 1 |
| Physics | Physics | 1 | 1 |
| Chemistry | Chemistry | 1 | 1 |
| Biology | Biology | 1 | 1 |
| Algorithm | Algorithm | 1 | 1 |
| Matrix | Matrix (mathematics) | 1 | 1 |
| Vector | Vector (mathematics and physics) | - | 1 |
| Group | Group (mathematics) | 1 | 1 |
| Field | Field (mathematics) | 1 | 1 |
| Ring | Ring (mathematics) | 2 | 1 |
| Set | Set (mathematics) | 1 | 1 |
| Function | Function (mathematics) | 1 | 1 |
| Graph | Graph (discrete mathematics) | 2 | 1 |
| Python | Python (programming language) | 1 | 1 |
| speed of light | Speed of light | 1 | 1 |
| general relativity | General relativity | 1 | 1 |
| periodic table | Periodic table | 1 | 1 |
| natural selection | Natural selection | 1 | 1 |
| black hole | Black hole | 1 | 1 |
| plate tectonics | Plate tectonics | 1 | 1 |
| Pythagorean theorem | Pythagorean theorem | 1 | 1 |
| Turing machine | Turing machine | 1 | 1 |
| citric acid cycle | Citric acid cycle | 1 | 1 |
| Python programming language | Python (programming language) | 1 | 1 |
| dna | DNA | 1 | 1 |
| general_relativity | General relativity | 1 | 1 |
| schrodinger equation | Schrödinger equation | 1 | 1 |
| mobius strip | Möbius strip | 1 | 1 |
| poincare conjecture | Poincaré conjecture | 1 | 1 |
| quantum | – | – | – |
| Mercury | Mercury (element) | 2 | 1 |
| Cell (disambiguation) | – | – | – |
| powerhouse of the cell | Mitochondria | 1 | 1 |
| why is the sky blue | Diffuse sky radiation | 1 | 1 |
| c | – | – | – |
| e | E (mathematical constant) | - | 1 |
| the | – | – | – |
| qzxvbnq | – | – | – |

`-` is "not among the 20". The expected article is first for 54 of 54 (48
before). "powerhouse of the cell" and "why is the sky blue" are first because
version 3 holds them as redirect names; body ranking was not changed.

## Cost

One process per query, limit 20; the database dropped from the page cache with
`posix_fadvise` before each; MB is what the first search read (`rchar` of
`/proc/self/io`). Host under a load average of 10 to 30: compare bytes, not
times. "Warm" runs the apps' `warm_search_index` first.

| Query | Read, before | Read, now | Warm, before | Warm, now |
|---|---|---|---|---|
| DNA | 2.1 MB, 30 ms | 2.5 MB, 35 ms | 1.3 MB, 22 ms | 1.7 MB, 32 ms |
| water | 2.9 MB, 42 ms | 3.5 MB, 41 ms | 1.6 MB, 26 ms | 2.2 MB, 35 ms |
| theory | 2.9 MB, 40 ms | 3.2 MB, 38 ms | 1.5 MB, 25 ms | 1.9 MB, 32 ms |
| cell | 2.7 MB, 32 ms | 3.4 MB, 40 ms | 1.3 MB, 21 ms | 2.0 MB, 32 ms |
| photosynthesis | 2.8 MB, 20 ms | 2.8 MB, 22 ms | 0.4 MB, 13 ms | 0.5 MB, 14 ms |
| speed of light | 4.5 MB, 62 ms | 4.6 MB, 65 ms | 1.0 MB, 54 ms | 1.1 MB, 56 ms |
| why is the sky blue | 4.6 MB, 52 ms | 4.6 MB, 53 ms | 1.1 MB, 45 ms | 1.1 MB, 43 ms |
| powerhouse of the cell | 4.8 MB, 48 ms | 4.8 MB, 49 ms | 1.3 MB, 42 ms | 1.3 MB, 44 ms |
| quantum field theory zzzq | 4.8 MB, 236 ms | 4.8 MB, 240 ms | 1.3 MB, 282 ms | 1.3 MB, 230 ms |
| the | 21.3 MB, 106 ms | 21.1 MB, 94 ms | 18.1 MB, 93 ms | 18.0 MB, 88 ms |
| group | 3.5 MB, 34 ms | 4.1 MB, 40 ms | 1.3 MB, 21 ms | 2.0 MB, 34 ms |
| of | 15.0 MB, 74 ms | 16.3 MB, 91 ms | 11.5 MB, 64 ms | 12.8 MB, 90 ms |

A common single word now reads **0.3 to 0.7 MB more cold (up to 0.8 MB warm),
and "of" about 1.2 MB more**: up to 100 article rows and name counts where 20 to
40 rows were read. That is the price of considering titles by rank instead of by
alphabet; repeat searches take 3 to 6 ms as before. Multi-word and body queries
are unchanged. At a bound of 500 the same words read 2 to 4 MB more, for no
measurable gain in the order. Every statement remains an index search
(`every_title_statement_searches_an_index`).

## Version 3 install, by-product

Linux host, release build, `install_timing <root> none` over the 49 version 3
article packs into an empty library (version 6 schema, the code before
REM-021.4), load average 25 to 40: **894 s** (version 2 took 669 s under a
lighter load, so the two are not comparable). 233,145 articles, 1,042,326
titles. The database was 2.61 GB, 1.08 GB of it free pages (1.53 GB in use).
Migrated to version 8 it is **1.20 GB**.

## Tests

`library/tests/title_ranking.rs`: the two ignored failures, now run; the same
list at every limit; one listing for an article with several matching names; an
article whose redirect sorts beside its title; the capitals redirect; the order
on a small copy of the real cases; the bound. One earlier test
(`titles_beginning_with_the_query_come_before_shorter_incidental_ones`) stated
the rule that is gone and now compares articles of equal length.

## Remaining

- Check in the app on the A54: the query set, "vector", "cell", "mercury", and
  cold search time for a common word on the card.
- A saved article that the pack hits do not list is still placed before the
  first hit of a lower class (`wiki-ffi`). Below the first three classes the
  order is no longer by class, so such a save can appear higher than its
  weight would put it, and differently at different limits.
- A query naming an article only by a redirect that begins with it ("theory
  of e…") finds it as before only when the whole name is typed.
