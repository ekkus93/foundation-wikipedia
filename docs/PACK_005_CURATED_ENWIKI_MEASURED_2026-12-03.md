# PACK-005 — the curated seeds measured on English Wikipedia (2026-12-03)

This follows [the Simple English measurement](PACK_005_CURATED_SIMPLE_ENGLISH_2026-12-02.md), which left the enwiki seeds unmeasured because the tables are 7.1 GB and disk space was short.

The owner approved downloading them for this measurement and deleting them afterwards. No code changed.

## How

- **Tables:** the five category tables of the enwiki 2026-11-01 dump, all reported "done" in its `dumpstatus.json`: `page` 2.43 GB, `linktarget` 1.45 GB, `categorylinks` 2.57 GB, `redirect` 0.19 GB and `page_props` 0.49 GB. Each matched the SHA-1 that file lists. Their SHA-256s are recorded in the resolver output (e.g. `page` `c06b89b5…`).
- **Resolution:** the release `wiki-pack resolve-dump-topic --json`, the same resolver as PACK-002 and the desktop builder. Each seed was resolved with its own rules from `wiki_pack_builder::curated`: one root, depth 2, page limit 50,000.
- **Cost:** one run read all five tables in three passes, in **19 minutes** with **1.5 GB** peak memory. Physics and Computer Science ran side by side in 19 minutes.
- **Cleanup:** afterwards the 7.1 GB of tables were deleted.

## Coverage and fan-out (enwiki 2026-11-01)

| Seed | Articles at depth 2 | Categories reached (0 / 1 / 2) | Articles in the root | Memberships at depth 1 / 2 | Page-ID manifest SHA-256 |
|---|---|---|---|---|---|
| Category:Mathematics | **12,575** | 1 / 26 / 231 | 7 | 1,372 / 13,722 | `48061081476b2f8b…` |
| Category:Physics | **7,805** | 1 / 15 / 151 | 26 | 725 / 8,677 | `a84a7e037673dcb8…` |
| Category:Computer science | **14,545** | 1 / 23 / 268 | 19 | 1,606 / 15,124 | `b106b92c2407364c…` |

- **"Memberships"** count an article once for each category it sits in at that depth. Distinct articles at depth 1 alone were not resolved separately, since each run costs 19 minutes.
- **Overlap:** the three selections together hold **33,226** distinct articles. Mathematics and Physics share 536, Mathematics and Computer Science 1,124, Physics and Computer Science 66, and all three 27.
- **Other counts:**
  - Hidden categories skipped: 2, 1 and 1.
  - Disambiguation pages selected: 5, 2 and 3.
  - Redirects resolved to their targets: 382, 119 and 402.

### What the depth-2 seeds pull in

The roots themselves hold almost nothing (7, 26 and 19 articles). The bulk comes from depth 2, and much of it is people, stubs and companies rather than topic articles:

- **Mathematics:** the largest category is *Fellows of the American Mathematical Society* (1,302 people). It also takes in stub categories (mathematical analysis 390, cryptography 331, statistics 322, topology 288) and *Mathematics-related lists* (226). Its depth-1 categories include *Pseudomathematics*, *Mathematics and culture* and *Mathematics occupations*.
- **Physics:** *Physicist stubs* (363) is the largest; then *Quantum mechanics* (338), *Condensed matter physics* (318), *Nuclear physics* (256) and *Thermodynamics* (250). *Physics education* (65) and *History of physics* (117) are at depth 1.
- **Computer science:** *Computer hardware stubs* (653), *Computer hardware companies* (539), *Computer network stubs* (520), *Computer science stubs* (438, depth 1), *Programming language topic stubs* (408), *Cryptography stubs* (331) and *Internet stubs* (331). *Computer science awards* (94) and *Computer scientists* (79) are at depth 1.
- **Resolver warnings:** depth 2 is where it warns ("Depth limit reached …") for 257, 166 and 291 categories respectively. Any of these seeds at depth 2 is 15–30 times the builder's 500-article pack cap.

## What this means for the curated topics

- **The enwiki seeds as written are a starting point, not a pack.** At depth 2 they are far larger than one pack. They are also heavy with biographies and stubs, which a reader looking for a subject overview would not choose.
- **Same approach as Simple English:** the simplewiki definitions use several hand-picked roots at depth 0 (PACK-005, 2026-12-02), and that is the way to make English packs too. Examples are *Fields of mathematics* and *Mathematical concepts* rather than *Mathematics* at depth 2, leaving out *Fellows of the AMS*, the stub categories and *Computer hardware companies*.
- **Not done:** that choice of roots for English packs is left for when an English pack is built. It needs no code: `categories.exclude_categories` and page-ID exclusions already express it (PUI-003).

## Reproducibility

- **Recorded for reruns:** the resolver output records the SHA-256 of every table and the page-ID manifest digest above. Rerunning the same command on the same tables reproduces the digest. The resolver is deterministic, and the Simple English run re-resolved byte for byte (`curated_definitions_resolve_to_their_committed_page_ids`).
- **Not committed:** the enwiki manifests (12,575, 7,805 and 14,545 lines) are not committed, because no pack is defined from them.

## Code and CI

The release binary was built from the code of `83abd8ee`; the resolver (`dump_categories`, `resolve_topic`) is unchanged since PACK-002. `83abd8ee` passed [Rust workspace 47176567073](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176567073) and [Platform shells 47176566939](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47176566939).
