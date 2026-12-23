# REM-019.3 — Chemistry series converted again with the image-volume map, 2026-12-23

**Why:** the official chemistry packs (`series-v2-signed`, converted 12 December) predate the image-to-volume map (`a10deefa`, 18 December), so articles say some images are "in an image volume this pack does not name" (`REM_019_1_RELEASE_CANDIDATES_2026-12-20.md`).

**Input:** the 72 chemistry v1 job packs still on the build card (`enwiki-20261101/jobs/enwiki-chemistry-01..72/pack.wpack`); no dump download was needed.

## Defect found and fixed (`2475ed69`)

The first attempt published the new packs as version 1 again, with different bytes, and `wiki-pack library-install` refused them over the installed packs ("a newer version (1) of this pack is installed"). Two causes:

1. The official registry (`tmp/series-v2/registry.json`, 14 December) predates REM-007.2, so it recorded no version for any subject and the converter treated chemistry as a first publication.
2. The content hash that decides the version covered articles and images but not the image-volume map, so a map-only change could never raise the version.

Fix: a format-1 registry now records each subject it published as version 1 (no content hash) when loaded, and the content hash includes each used image's volume. Regression test `a_registry_from_before_versioning_still_versions_the_next_conversion_above_it` failed before the fix (version 1) and passes after; all 13 converter tests, 373 tests in `wiki-pack-builder` and `wiki-pack`, and `build_output_install` (7) pass; fmt and clippy clean.

## Result

Command (registry copied, so the official one is untouched until publication):

`wiki-pack convert-v2 --sign <publisher key> --registry tmp/series-v2-gen2-registry <card>/series-v2-chemistry-2026-12-23 --subject chemistry <72 v1 packs>`

- 7 article packs at **version 2**, 31,613 articles; duplicate pages 0, redirects dropped 0, titles dropped 0; images reused 61,045, missing 0. No new image volume: every image is already in a published volume.
- Article text (`articles.shard`) is byte-identical to the 12 December packs; each pack adds `image-volumes.bin`.
- Every pack: integrity verified, publisher signature VERIFIED (`foundation-wikipedia`, key `ee24d083334a607f`).
- Registry copy after the run: format 2, versions chemistry 2, biology/cs/earthspace/maths/physics 1.
- Upgrade in a scratch library: the 12 December set (7 article packs + 2 image volumes) installed, then the 7 new packs installed as updates. Only version 2 article packs remain; `image_volume_of` holds 70,090 rows (empty before).

SHA-256 (`series-v2-chemistry.sha256` beside the packs):

```
21f39bc23e33b475ec809f3626aad262b49809cc6ab89a5f75240ae3fc42e2b8  enwiki-chemistry-01.wpack
ed81a5fc768b2ee721f7658f9abfa2c380b3fea65bd8a57c353679e068b4085d  enwiki-chemistry-02.wpack
cc6c2e03dfb886e0adebcbc1b5a17cdfeec2e34848140deeb7244e9588d9aa75  enwiki-chemistry-03.wpack
f0c7390fa97db99a8de8ae547a588e5c079e9bf14d3a17c4233011fe99d53e3b  enwiki-chemistry-04.wpack
7f2aff458e9e9c43a9fe88d80e43e34fd998537f6113a977ba24a573ac4768c1  enwiki-chemistry-05.wpack
4836f9a0d93af6583c844092a73bac947bc0b482148779977e60fee60f9ee764  enwiki-chemistry-06.wpack
3c97a91e1b0b0d4fb2f3cc005d746d277445c7de7e0bc0f7d3a877531b1bf9f5  enwiki-chemistry-07.wpack
```

## Still open

- The old signed set and the official registry are unchanged; replacing them, and installing on the A54, wait for the owner.
- Earth and space (14 December) and the four subjects converted on 12 December have the same missing map. Earth and space can be converted from its v1 jobs on the card; maths, physics, computer science and biology have no v1 packs left on the card.
