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
- Maths, physics, computer science and biology (converted 12 December) have the same missing map, and no v1 packs left on the card.

## Earth and space, same day

Same command and registry copy, `--subject earthspace` with the 165 v1 job packs `jobs/enwiki-earthspace-001..165/pack.wpack`, into `<card>/series-v2-earthspace-2026-12-23` (10 min 51 s, reading from the card).

- 16 article packs at **version 2**, 78,000 articles (the 14 December set also holds 78,000); duplicate pages 0, redirects dropped 0, titles dropped 0; images reused 175,010, missing 0; no new image volume.
- Every pack: integrity verified, publisher signature VERIFIED (key `ee24d083334a607f`).
- Registry copy: versions chemistry 2, earthspace 2, biology/cs/maths/physics 1.
- Upgrade in a scratch library (article packs only; the 10 GB of image volumes left out): the 16 article packs of 14 December installed, then the 16 new ones installed as updates; only version 2 remains, and `image_volume_of` holds 245,597 rows.

SHA-256 (`series-v2-earthspace.sha256` beside the packs):

```
b0ff8664345cc007491013b02edb3fe489efa8c8cd439c888d9f564756671681  enwiki-earthspace-01.wpack
c81f6c8daa18a21cb2aff5fda2e2d139a3977a2fb6f1996f57b024f1227b42e8  enwiki-earthspace-02.wpack
9cfdf61887ab2b403bf048a95568f5d4e09361bafeff38d0dbc50766e54c9c47  enwiki-earthspace-03.wpack
5f122409b9c11131132da7572bee73effe4fa6b656fc17ec8d08283392597cfe  enwiki-earthspace-04.wpack
ee9a565a9066c67c566718c92f7d3b74a22a2a97943c2be40f6f37dc047bea52  enwiki-earthspace-05.wpack
fcb700da0b9ece9fb037df819f779f13a172ed367d6fd21393c7a301ceeecb7c  enwiki-earthspace-06.wpack
bb74df72d9068692a49b73a9da3d762d66f09bfb491ffadec51fccf41006e8ae  enwiki-earthspace-07.wpack
e0e0267ed312c9abcd71f21aaade765b2612fdcee1b53cd302ea6690195cb4b8  enwiki-earthspace-08.wpack
1b458658ba93835d2eda21c8282b23e48787132e0e618ad5f0f0e16855624ee9  enwiki-earthspace-09.wpack
db9a5b8e599bae668170340f4f8930ee745df185c5b300d9468cd22c1dc051a9  enwiki-earthspace-10.wpack
c4c590ab45accf85b13882c0b1465695bca05e7646e29671543b059d23012973  enwiki-earthspace-11.wpack
f2828f0ff2a9402d66b663612e1c2c70e53971cda5cffd058ecbcf66d2a61bc0  enwiki-earthspace-12.wpack
f91c8960491cc38fd99bde4b21c5ca300b226452e6dc6b557674349b3f1bc33c  enwiki-earthspace-13.wpack
13f69247dfdc21a93d6767766270d3a6754770a8f09e0c0c2bcf454bf3bf8f10  enwiki-earthspace-14.wpack
80d1325ab4b0084fff1f2853a6d78c2fccd493b2797ba2848435861f44b28134  enwiki-earthspace-15.wpack
8f8bfdcdce1d4bb7382007be574f0271dfd37ea33497192cd643ca3610a3edde  enwiki-earthspace-16.wpack
```

## CI

- Converter fix `2475ed6956f5100ef677e8be022096aaac586034`: Rust workspace 51399182458, Android FFI bridge 51399182805, Platform shells 51399181948 and Desktop Windows and macOS 51399179410 passed. Pack inputs on Windows and macOS (51399181694) failed on both systems in an unrelated test: `a_failed_on_device_model_never_falls_back_to_a_hosted_provider` (REM-015.5, `6678fda3`) needs `models/test-stories260K.gguf`, which that workflow did not download. Fixed in the workflow at `6b0c5bf9`.
- Workflow fix `6b0c5bf99f0ad09cc2286e0d3b6b9b95a9c704c5`: Pack inputs on Windows and macOS 51403691455 (both systems, including the converter tests), Rust workspace 51403691651 and Platform shells 51403691982 passed.

## Swapped in on the build card (owner's OK, 2026-12-23)

- `series-v2-signed`: the 7 chemistry article packs are now the version 2 packs; the two chemistry image volumes are unchanged. `series-v2-chemistry.sha256` lists all nine and verifies.
- `series-v2-earthspace`: the 16 article packs are now the version 2 packs; the ten image volumes are unchanged and still match the earlier `SHA256SUMS`. `SHA256SUMS` and `series-v2-earthspace.sha256` now list the new set and verify.
- The new packs were checked against the conversion's checksums after the move; only then were the old article packs deleted.
- Official registry: `tmp/series-v2/registry.json` and the copy in `series-v2-earthspace` are now the format 2 registry (chemistry 2, earthspace 2, others 1). The 14 December registry is kept as `tmp/series-v2/registry.2026-12-14.json`.
- Build card: 8.4 GB free. Not yet installed on the A54.
