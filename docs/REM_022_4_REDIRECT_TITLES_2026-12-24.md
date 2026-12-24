# REM-022.4: redirect titles for the published science packs (2026-12-24)

Requirement: [R-022](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-022). No checklist box is ticked: the packs below are not adopted, and nothing was checked on the A54.

## Gap

The 49 official version 2 article packs hold 233,145 articles and 233,145 titles. 6,880,674 internal links (13.4%, 231,353 distinct names) name a redirect whose target article is in the library, and open nothing offline.

## Command

`wiki-pack add-redirect-titles` ([DEVELOPMENT.md](DEVELOPMENT.md)); code in `crates/wiki-pack-builder` (`convert_v2/redirect_titles.rs`, `dump_redirect_names.rs`).

- Takes signed official article packs of the signing publisher and the pinned dump's `page` and `redirect` tables. A table whose SHA-256 is not the listed one stops the run before anything is written.
- Adds every namespace-0 redirect whose chain (at most 4,096 long, as the topic resolver) ends at an article of the pack: by page ID, else by title key. Interwiki redirects and redirects from other namespaces are left out. A section redirect names the article.
- Skips a name that is the title of any article in any input, that another page already holds in an input, or that is not a valid navigation title.
- Changes only the title table of `records.bin` and the title count. Every other object, the article records, lineage and image volumes are the input's.
- Refuses custom packs, another publisher's, image volumes, part of a subject, packs of mixed snapshots, and packs that already hold a title that is neither an article's own nor its alias (so also its own output).
- Versions each subject once, from the conversion registry; a retry gives the same bytes. A subject that gains no name is not republished.

## Run

Inputs: the 49 version 2 article packs on the build card, read only. Registry: a copy of `tmp/series-v2/registry.json` (SHA-256 `ca1431bf6a8cea01b27cdfc36b2bcf48488170b9862a1d7b1ca1e615396d38c8`). 670 s on the build host, almost all of it reading the `page` table twice.

| Table | SHA-256 (matches `data/science-series/enwiki-20261101/selection-tables.tsv`) |
| --- | --- |
| `enwiki-20261101-page.sql.gz` | `c06b89b59c4d209cd305f1469b36919f1c0ab503b05131a09d1f70963b57343b` |
| `enwiki-20261101-redirect.sql.gz` | `61395840db722806c9fb9e457784100ed29f8e80e50526bfaaed24cc4134bb27` |

| Subject | Articles | Names added | `records.bin` growth, bytes |
| --- | ---: | ---: | ---: |
| biology | 69,586 | 211,440 | 7,497,943 |
| chemistry | 31,613 | 122,657 | 3,968,460 |
| cs | 6,250 | 30,746 | 1,049,250 |
| earthspace | 78,000 | 246,635 | 8,737,503 |
| maths | 29,352 | 121,103 | 4,325,057 |
| physics | 18,344 | 76,600 | 2,715,182 |
| **all** | **233,145** | **809,181** | **28,293,395** |

156,003 of the names point at a section. All 233,145 articles were found by page ID. 809,203 redirect pages were found; 22 were skipped as not navigation titles, 0 as naming an article, 0 as held by another page. No chain was longer than one redirect. 0 interwiki redirects and 0 stale rows; 23,319 redirects from other namespaces were left out.

## Verification

- All 49 outputs: publisher signature verified with pinned key `ee24d083334a607f`, every object checked, version 3; every object but `records.bin` has the input's size and SHA-256; lineage, pack ID, image volumes, article and image counts, snapshot and licence unchanged; titles 233,145 → 1,042,326.
- A second run over the same inputs and registry wrote 49 byte-identical packs and left the registry unchanged.
- `link_census` over the outputs wrote the same link list as over version 2. Of the 6,880,674 links (231,353 names) that failed, **all now resolve, each to the redirect's target page**; none remain. No article title leads elsewhere.
- Tests: `convert_v2` (names, chain, section, title-key match, shadowing, interwiki, other namespaces, stale rows, invalid names, unchanged objects, update, retry, refusals, unchanged subject) and `wiki-store` `library/tests/redirect_names.rs` (lookup, open, search order, update from a pack without names, a name held by two packs).

## Installing

On the build host, shared with other heavy work (load average 12–28), so times are rough.

- One pack into an empty library, three runs each: `cs-01` 5.6–7.8 s as version 2 and 5.7–7.5 s as version 3; `biology-01` 10.9–13.4 s and 11.4–14.6 s. No difference beyond the noise. The database grows from 20.1 to 25.6 MB (`cs-01`) and from 28.3 to 33.0 MB (`biology-01`).
- All 49 version 2 packs into one scratch library: 1,039 s, `library.sqlite` 1.29 GB. Then all 49 version 3 packs over them: 1,509 s, 1.89 GB, of which 0.32 GB is free pages left by the replaced rows (the known R-021 behaviour); the pages in use come to 1.56 GB. So the names add about 0.27 GB to the full library. Both runs used a binary built before `50e6c319`.
- Afterwards the library held 49 packs, all version 3 and ready, with 233,145 articles, 1,042,326 titles and 233,145 search entries.
- On that library, `lookup_title` and `search_bounded` for "Deoxyribonucleic acid", "Doi (identifier)", "PMID (identifier)", "Bibcode (identifier)", "List of minor planets", "Substituted ergoline" and "H2O" each opened the target article and listed it first.

## Outputs

Not published or uploaded. The official packs, registry, card and catalogs are unchanged. Moved on 2026-12-24 from the build worktree to `tmp/series-v3-redirects-2026-12-24/` in the main checkout (checksums re-verified there):

- `packs/`: the 49 packs, 3,504,267,936 bytes (version 2: 3,475,974,541).
- `series-v3-redirects.sha256`: their SHA-256s (the list is below).
- `registry-redirects/registry.json`: the registry that records version 3.
- `tmp/add-redirects.txt`: the run's report, with each pack's digest and counts.

```
53b8298951fe7becfbb88ecc56592aaf078775c41e33bf057d1bad8fb21a54f3  enwiki-biology-01.wpack
139f0fa7cd4b6de80d7dcf39a1b299a4859a94a6d0722e1000e8c24d9c03c603  enwiki-biology-02.wpack
dcdf8a187db1c3fb4fc648490d584cd417935cbe3b1a2e1b34cf9ab55cb623cd  enwiki-biology-03.wpack
c3ddfa8477b5fa4d65c8fe3795d3539997c699ed64b1320dea6d154b11763e11  enwiki-biology-04.wpack
2e69ad235f1d0af577595008fcbfaa97f13c97b59ec7e4155f81b1c3f5be19b8  enwiki-biology-05.wpack
c6a4d44a2eb855c4bf4352d035661ef6388f8fc86d6913f63a2bf2f948770687  enwiki-biology-06.wpack
6d4d480232927e9dfb0a379f12d6835d0897d11251313beec1c8fbb307390569  enwiki-biology-07.wpack
fbf76bfeeeca407cf9a0dc375e164e4e804db39b0cefa7f2844262906508a720  enwiki-biology-08.wpack
bb3f73d2ba966ead67906c7474f48db52059ca8c0a3ae3104fcf10bcdb8a4b45  enwiki-biology-09.wpack
b86e18dd845e89a7e8a83f0df4935ab96ea2dada818acd5b2995a81378de29af  enwiki-biology-10.wpack
cbea02b4ca54835f95241fa074983dd5435701ef94c95f3d257f70aa8e224191  enwiki-biology-11.wpack
fa26a3d8cfede56c3abfff9ede564a34ee00f05c4c64e99fdd44d69aaa504efc  enwiki-biology-12.wpack
b0b6d258839077dcc0c6e811194a22a6fc232a8fe2a88b0ba126465ee0731b6b  enwiki-biology-13.wpack
035dd3ae7442897fb7039bcbcc0a389db4edfd4570674a26ed0406c0ff23cb65  enwiki-biology-14.wpack
7a2579f6e6130df247801fa381d55f6b1f7efd16755d6e4b0be6c42c8909f7cf  enwiki-chemistry-01.wpack
acae666280d816fbcd78ca743e41caa3c1920ead81399074bed0952a68c5147a  enwiki-chemistry-02.wpack
e8817917fd5526c420895c3bdfa8fceaf2004ed1e6aacb40d41f516c0619e742  enwiki-chemistry-03.wpack
2d3117979afb4205f34d4bd3f1693d7ab7915beacc43c742b7a7dc27f6ee5550  enwiki-chemistry-04.wpack
e3769a43e2611f029b1807433afefedd709d3d928afcae16c0b9b7e389268fc6  enwiki-chemistry-05.wpack
8d64e4a0c3041a420e0d89efb860349d1739cbdae212989c5de8271be332e58f  enwiki-chemistry-06.wpack
a97e68130fe2451bf479775a869e43c0fc83c3d02c41b2c9223bdb2601c96115  enwiki-chemistry-07.wpack
977f75f0f616cd73a76dafc39d8ac492cb89d642cf046a5af80b390516012ca2  enwiki-cs-01.wpack
6ac6465f6a0e04037a8998892d36512b141f102ff04f359ae2fc83972a4ecdd1  enwiki-cs-02.wpack
6558993bff6810d4aa24fc53b5f7efd5e678880334a53aae4a98bef2f7f5240c  enwiki-earthspace-01.wpack
143b4fc02859426794148c8c67ebf434e5a382ecab17a47adf8965255f1f9942  enwiki-earthspace-02.wpack
5c279a0baa8cbf13e5edb56e876eb4ec33d6137cd6d68b758d575f687b01c5df  enwiki-earthspace-03.wpack
f50957e239a8daa7f4a8e5bbb3530657faa36e761396b2b428195ea84314a881  enwiki-earthspace-04.wpack
35d69fc9b9b8d2ceef670863b4248a9afbfcebc4a7ce4f16077690cfb3c96eb8  enwiki-earthspace-05.wpack
4970fc4e6036be0db8c893a18169cf8b7373b4b32e4941e69b645039fdb3d7cc  enwiki-earthspace-06.wpack
8e3cfb1cf4d52d123ff8c06fe0817d8f946defe2c70149d3c58a3f70c55f8323  enwiki-earthspace-07.wpack
aab770fb7869a584de784218074062d0dc8248ab10952922a228dd65e4feb045  enwiki-earthspace-08.wpack
5dd4f305f27a757103ff7bcfcf06d57869dab69706c4353fa7113e9e53ea4929  enwiki-earthspace-09.wpack
7f7ad0cfbad9dba51d9e425db19b1b7ddee3b80e493bfd63c750b0665312167f  enwiki-earthspace-10.wpack
9bb2defe844eabcdb147beaceffae53295fc07b738678a2ec8ab4266d2b14e32  enwiki-earthspace-11.wpack
3de2932949aeb3566a0781193f4727d989b9b64bda1ec3a2ff244f748163eb4d  enwiki-earthspace-12.wpack
0be6fa0b99778d90e293f2637c8988fc7a5ff1d6814feb6a9192d27000901515  enwiki-earthspace-13.wpack
d49a2c6324ec5c2f723a4b394cf14562a1d660f85ab3d1deefa5515ebf5af965  enwiki-earthspace-14.wpack
bb6068ea365d29a6ea186ed2b06f2e54545109c693b3fc88eea2d57aea04eab9  enwiki-earthspace-15.wpack
e3572a6e40487ec8ce734d18a899f7c5af7012ad8c105eaca6f8609717fb0a59  enwiki-earthspace-16.wpack
5810e6354c87fecc33031d34f55480713fb05aafe26d229d9e9f3883f88cd206  enwiki-maths-01.wpack
cb89dd60bc72bc65ba0e3782eb1d0ef9224d702ec586c61cd639a3a0fe9ec3dc  enwiki-maths-02.wpack
1f169c97186ef2e26d893a1a6dbf3142550bec5ea50dd75e3e5701bf0e319a5e  enwiki-maths-03.wpack
fbdb6b4726cee5b24f1d2bdff75a4e00f8d71a43d1d79b64a71bb9b6a21dc124  enwiki-maths-04.wpack
0795433e7e2881b9e5698d35c161d4aa43759b15398e4d04d947358bf92b9e00  enwiki-maths-05.wpack
443a3d4c69975b1b260be2041a1b616c20b0b8fdb0fb1ae0030d8f32736cc6e3  enwiki-maths-06.wpack
166549f7682f3f243380392c6d0f10c0d96eba531caa0076cdfdece0ad04d322  enwiki-physics-01.wpack
9483f42d820a9a3470da5fae05d2fcb443762b767e25d5f2fe5cce27ee820727  enwiki-physics-02.wpack
a5486e5f37c3c7f65dd73274eda42a4d11a0b4b65501ce0064fdf1700df1a060  enwiki-physics-03.wpack
7e3950222ce3c7a61c5bf60070d2cbbc6a32da7d0255fc07755e8a0baa8949a9  enwiki-physics-04.wpack
```

## For the owner to decide

1. Whether to adopt the version 3 packs. That means keeping them with the official packs, replacing the official registry with the copy above (otherwise a later build could give version 3 to different content), and, to distribute them, a new catalog sequence and approval to publish.
2. When to update the A54. All 49 article packs (3.5 GB) have to be copied and installed again, and each install re-indexes the pack. Image volumes do not change. The library grows by about 0.3 GB, plus free pages left by the update. Time on the phone is not measured; it depends on the R-021 work.

## Limits

- Not checked in the app or on a phone.
- `convert-v2` from the version 1 inputs does not add these names; run this command on its output.
- `lookup_title` prefers the pack with the higher version. A redirect name in these packs would therefore win over the same title in a lower-versioned pack that was not part of the run, such as a custom pack with its own article of that name: a link would open the redirect's target. Search still lists the exact title first. Not changed here.

## Adopted as official (2026-12-24)

The owner chose to use version 3. The 49 packs were copied to the build card as `series-v3-2026-12-24/` with a `SHA256SUMS` and the registry beside them, and every file passed its checksum there. The official registry `tmp/series-v2/registry.json` was replaced by the registry from this run (SHA-256 begins `59958a215b37e55d`); the version 2 registry is kept as `registry.before-redirects-2026-12-24.json`. The version 2 article packs stay on the card for now. Image volumes are unchanged. Nothing was published; the A54 still holds versions 1 and 2.
