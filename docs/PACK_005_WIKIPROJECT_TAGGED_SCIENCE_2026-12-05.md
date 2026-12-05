# PACK-005 — maths and science by WikiProject tags, measured on English Wikipedia (2026-12-05)

## The owner's goal

The owner wants **every** English Wikipedia maths and science article available offline: "We might have to use this to restart civilization." The decisions of 2026-12-05:
- **Form:** a series of subject packs of at most 500 articles each, built subject by subject, starting with maths, and copied to the A54's microSD.
- **Scope:** the core sciences plus species (tree of life). Scientists' biographies and the broad Computing project are out.
- **Images:** included, at reduced size.

The category tree alone misses articles filed oddly and leaks off topic when followed deeply. This adds a second signal: the subject assignment Wikipedia's editors make themselves.

## The signal: WikiProject tags

**How the tags work:**
- A WikiProject banner on an article's talk page files that talk page in quality-class tracking categories, such as `Category:Start-Class mathematics articles`.
- So a subject's articles are the subject pages of the talk pages in its `<Class>-Class <subject> articles` categories.
- The public dump has no assessments table, but these memberships are in `categorylinks`, one of the five category tables PACK-002 already reads.

**`wiki_pack_builder::dump_projects::project_tagged_articles`** reads:
1. `linktarget`: the tracking categories;
2. `categorylinks`: the talk pages in them;
3. `page`, twice: those talk pages' titles, then the articles with the same titles;
4. `redirect` and `page` once more: articles that were moved while their talk page stayed.

**Classes:**
- **Taken:** FA, FL, A, GA, B+, B, C, Start, Stub, List, Future, Unassessed.
- **Left out:** Redirect, Disambig, NA, and the classes of non-article pages.

**Memory and safety:**
- Memory follows the tagged pages, with a cap of 3,000,000.
- A table layout that differs is refused before any row is read.
- A subject name with wiki markup characters is refused.

**`wiki-pack resolve-project-tags [--json] [--manifest <new-file>] <tables-dir> <project> <YYYYMMDD> <subject>...`** reports:
- per-subject article counts, with talk pages by class;
- the total for all subjects together, and how many subjects tag each article;
- moves followed, tagged talk pages without an article, and tagged pages that are not talk pages;
- each table's SHA-256.

It writes the page-ID manifest (`page_id<TAB>title`) to a new file and never overwrites one.

## Real data: enwiki 20261101

**The tables:**
- **Source:** downloaded from dumps.wikimedia.org to the build card. Each matched Wikimedia's published SHA-1 sums.
- **SHA-256 as read:**
  - `page` `c06b89b5…343b`;
  - `linktarget` `e12f4e10…f9e0`;
  - `categorylinks` `682a2079…33ab`;
  - `redirect` `61395840…bb27`.
- **Time:** a run over all 50 projects took 702 s on the microSD card.

| Group | Projects (articles tagged) |
|---|---|
| Maths | mathematics 28,183 · Statistics 5,588 · logic 1,839 |
| Physics | physics 24,517 |
| Computer science | Computer_science 9,283 |
| Chemistry | Chemistry 13,277 · chemicals 25,685 |
| Biology | Molecular_Biology 34,182 · Microbiology 15,820 · Biology 6,175 · Genetics 5,391 · Anatomy 5,290 · virus 3,826 · Physiology 3,447 · neuroscience 4,370 · Ecology 2,940 · Computational_Biology 1,564 · Evolutionary_biology 1,281 |
| Earth and space | Astronomy 32,938 · Astronomical_objects 17,898 · Geology 19,144 · Environment 13,271 · Weather 9,848 · WikiProject_Volcanoes 5,000 · Climate_change 4,268 · Rocks_and_minerals 2,469 · WikiProject_Earthquakes 2,354 · Oceans 2,255 · Limnology_and_Oceanography 1,222 |
| Species | plant 104,114 · Insects 100,568 · Lepidoptera 100,080 · beetle 65,874 · Gastropods 38,036 · Fishes 28,408 · Palaeontology 26,235 · amphibian_and_reptile 24,960 · bird 20,256 · Fungi 19,941 · Arthropods 15,927 · animal 15,706 · Spiders 13,796 · mammal 11,566 · Lichen_task_force 5,493 · Rodent 3,617 · Algae 3,093 · Protista 2,688 · dinosaurs 2,606 · Bivalves 2,151 · Bat 1,777 |

**Totals:**

| | Articles | Packs of 500 |
|---|---|---|
| The 29 core projects | **250,887** | about 502 |
| The 21 species projects, beyond the core | **518,279** | about 1,037 |
| All 50 | **769,166** | about 1,539 |

**What else the runs found:**
- **Overlap:** of all 769,166, 636,145 are tagged by one project, 126,108 by two, and 6,913 by three or more.
- **Core overlap:** of the core, 203,229 are tagged by one project and 47,658 by more.
- **Matching:** every tagged talk page matched an article; 37 of them only by following a moved article.
- **Not talk pages:** 272 tagged pages were not article talk pages (banners placed elsewhere), and were not taken.

**Consistency:** the core run and the 50-project run read byte-identical tables, and every core article is in the full set. The 50-project manifest (769,166 lines) has SHA-256 `bbbae69d…df36`. The manifests are on the card, not in git.

## What this does not settle yet

- **Completeness against the category tree.** The tags miss articles no project has tagged. Step 2 is to combine them with each subject's category tree, and to list well-linked articles neither signal selects, for review.
- **Off-topic tags.** For example, `Environment` (13,271) probably includes environmental politics. Each subject's selection goes to the owner for review before building.
- **Scale.** About 1,539 packs means many days of polite building through Wikimedia's API. Phones need search and opening across all installed packs before the series is usable.

## Tests

- **`dump_projects`:**
  - articles per subject from their talk pages' tracking categories;
  - a moved article followed through its redirect;
  - a talk page without an article counted;
  - a Redirect-Class tag not taken;
  - a non-talk page not taken;
  - overlap counts and the manifest;
  - the same tables giving the same result;
  - subject names trimmed and matched with their case, and empty or markup names refused.
- **CLI (`tools/wiki-pack/tests/cli.rs`):**
  - the text report, the JSON and the manifest;
  - an existing manifest never overwritten;
  - a call without subjects refused.

## CI

**`e39ce346`** (exact head), all three workflows passed:
- [Rust workspace 47509043145](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47509043145), which ran `tagged_talk_pages_give_their_articles_per_subject` and `cli_lists_wikiproject_tagged_articles_with_a_manifest`;
- [Platform shells 47509043277](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47509043277);
- [Android FFI bridge 47509043159](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47509043159), `OK (72 tests)`.
