# PACK-005 — the maths selection: WikiProject tags plus mostly-tagged categories (2026-12-05)

This is step 2 of the owner's complete maths and science series ([step 1](PACK_005_WIKIPROJECT_TAGGED_SCIENCE_2026-12-05.md)). The aim is to find maths articles that no WikiProject tagged, without the off-topic articles a deep category tree brings in.

## The category tree alone drifts

The maths tags (WikiProjects Mathematics, Statistics and Logic) cover **33,852** articles. `resolve-dump-topic` followed `Category:Mathematics`, `Category:Statistics` and `Category:Logic` on enwiki 20261101 to each depth, using the same tables as step 1.

| Depth | Tree articles | Of them tagged | Tagged articles the tree misses | Untagged additions tagged by another science project |
|---|---|---|---|---|
| 2 | 16,086 | 9,904 | 23,948 | 23% |
| 3 | 49,146 | 24,343 | 9,509 | 26% |
| 4 | 84,735 | 30,094 | 3,758 | 24% |
| 5 | 171,221 | 32,434 | 1,418 | 16% |
| 6 | over 200,000; stopped at the limit given | | | |

Random untagged additions show the drift:
- **Depth 2:** *Die Hard with a Vengeance* and *Blaze and the Monster Machines*.
- **Depth 4:** *Life of Jesus* and *Bogdanci Municipality*.
- **Depth 5:** *Amiga 2000*, *MV Bob Hope*, *Battle of Mokra (1445)* and *KFC Index*.

The tags are the better base. The tree is only useful where it is mostly on topic.

## The rule: untagged members of mostly tagged categories

`wiki_pack_builder::dump_projects::mostly_tagged_category_members` takes a list of categories and a tagged set. It reads `linktarget`, `categorylinks` and `page`, and counts each category's direct articles (not redirects, files or subcategories) and how many of them are tagged.

An untagged article is added when one of its categories meets both thresholds:
- **Share:** at least `min_share_percent` of the category's articles are tagged. The default is 50%.
- **Count:** at least `min_tagged` of them are tagged. The default is 3, so a category of one or two articles decides nothing.

Each added article records the category with the highest tagged share that admitted it. The untagged articles of the other categories are listed as left out.

`wiki-pack add-mostly-tagged [--json] [--share <percent>] [--min-tagged <n>] [--manifest <new-file>] <tagged.tsv> <categories.txt> <tables-dir> <project> <YYYYMMDD>`:
- writes the combined manifest to a new file and never overwrites one;
- refuses a malformed manifest (or a page listed twice) and a share outside 1–100.

### On enwiki 20261101

The categories are the trees' non-hidden categories at depth 4 and depth 5.

| | Depth 4 | Depth 5 |
|---|---|---|
| Categories at least 50% tagged | 1,660 of 4,584 | 2,022 of 9,798 |
| Untagged articles added | 9,031 | 10,516 |
| Untagged articles left out | 44,878 | 126,684 |
| Maths total | 42,883 | 44,368 |
| Time on the microSD card | 430 s | 431 s |

**Random samples:**
- **Added:** *Akra–Bazzi method* (Recurrence relations), *Geodesic metric space* (Metric spaces), *Stable polynomial* (Polynomials), *Poincaré recurrence theorem* (Ergodic theory), *Newton–Krylov method* (Quasi-Newton methods), *Feature scaling* (Statistical data transformation). The one oddity seen was *Fib (poetry)* (Fibonacci numbers).
- **Left out:** *Mr. Brown Can Moo! Can You?*, *Great Pyramid of Giza*, *Zorba the Greek (film)*, *List of storms named Tony*. The few science articles among them (*Ebullioscopic constant*, *Crab (cipher)*) belong to the chemistry and computer science subjects.

Depth 5 adds about 1,500 more articles than depth 4, with additions of the same quality, so the selection uses depth 5.

## Biographies

The owner's scope leaves out scientists' biographies. On the same tables, WikiProject Biography tags 2,185,010 articles:

| Selection | Articles | Of them biographies | Without biographies |
|---|---|---|---|
| Maths tags | 33,852 | 9,831 | 24,021 |
| Maths, depth 5 with the rule | 44,368 | 15,000 | **29,368** |
| The 29 core projects | 250,887 | 40,821 | 210,066 |
| All 50 projects | 769,166 | 50,115 | 719,051 |

**The maths selection for review: 29,368 articles, about 59 packs of 500.**
- **Tagged articles:** 24,021.
- **Added by the rule:** 5,347, from 1,020 categories. The largest groups are Dynamical systems 79, Formal languages 76, Mathematical physics 58, Optimization algorithms and methods 52, NP-complete problems 51, Mathematics awards 48 and Statistics stubs 47.

The manifest's SHA-256 is `2566aa0a…4431`. It is on the build card, not in git, together with the tag, tree and share results.

## Not settled yet

- **Owner review:** the owner reviews the added articles, grouped by admitting category. On 2026-12-05 the owner confirmed that biographies stay out, so maths is 29,368 articles.
- **Reproducibility:** the selection becomes reproducible from a definition (tags, roots, depth, share rule and biography exclusion, with table pins) before building.
- **Next steps:** splitting into packs, reduced images, cross-pack search and the bulk import on Android.

## Tests

- **`dump_projects`:**
  - an untagged article of a two-thirds tagged category is added;
  - redirects and subcategories are not counted;
  - a category with too few tagged articles decides nothing;
  - the untagged articles of an unaccepted category are left out;
  - a category missing from the dump is counted;
  - invalid rules are refused.
- **CLI:**
  - the report, the combined manifest and the JSON lists;
  - the default `--min-tagged 3`;
  - a malformed manifest and a share of 300 are refused.

## CI

**`c181193e`** (exact head), all three workflows passed:
- [Rust workspace 47527016228](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47527016228), which ran `untagged_articles_of_mostly_tagged_categories_are_added` and `cli_adds_untagged_articles_of_mostly_tagged_categories`;
- [Platform shells 47527016291](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47527016291);
- [Android FFI bridge 47527016227](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47527016227), `OK (72 tests)`.
