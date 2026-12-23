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
- Maths, physics, computer science and biology: see "Maths, physics, computer science and biology" below.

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

## Maths, physics, computer science and biology, same day

Converted on 12 December with no map, and their v1 inputs are gone, so the map was added to the published v2 packs instead (owner's choice). New command `wiki-pack add-image-map` (`1c3b1a6e`): it copies each official article pack's `articles.shard` and `records.bin` unchanged, builds the map from the images its own article records list and the volume the registry gives for each, and signs the result as the subject's next version. It refuses unsigned or other publishers' packs, packs that already have a map, and a subject given only in part; a retry reproduces the same bytes. Test `the_image_volume_map_is_added_to_published_packs_as_their_next_version` (and it fails with the map left out); 374 tests in `wiki-pack-builder` and `wiki-pack` pass.

Input: the 26 article packs in `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` (its `SHA256SUMS` verifies). Registry: a copy of the official one. Output: `<card>/series-v2-core-2026-12-23` (2 min 10 s).

- 26 article packs at **version 2**, 123,532 articles; images mapped 238,926, images in no published volume 0. Registry copy: every subject at version 2.
- Every pack: publisher signature VERIFIED (key `ee24d083334a607f`); article shard, record table, counts and needed volumes identical to the 12 December pack; `image-volumes.bin` added.
- Upgrade in a scratch library (article packs only): the 26 packs of 12 December, then the 26 new ones, installed; only version 2 remains, and `image_volume_of` holds 238,926 rows.

SHA-256 (`series-v2-core.sha256` beside the packs):

```
3c3ab788a04c028411184607565eac4b640b63043e2a8a8a9405e2c2a5594286  enwiki-biology-01.wpack
1332d1f3bca0f6ac521757e412854cda73a503e6e683125530849b0f61a941dd  enwiki-biology-02.wpack
dd17570f26bde64449a0fc119a82b05d483be85937f774c1bc56a3dc384cac4b  enwiki-biology-03.wpack
4940bd86c2962f7b3621390613dbbd3a0c1f45e8019cf08a76c79464c9df3579  enwiki-biology-04.wpack
07501645045fb443eb66680c33826248b1367e8615eb5bda664d4be6ea252941  enwiki-biology-05.wpack
ba77bfb309d573978994ee4b5d783f5e48c3b6368d8d77027f44e66b51f0d7d7  enwiki-biology-06.wpack
251b053c82de6d6c7b884dd27f868156d95c2542deff0c80b641dfdd76fd4933  enwiki-biology-07.wpack
e2a2c53b999c9d80cabb424ab907910587e0c3037b5db44b15f7b31a0de90d42  enwiki-biology-08.wpack
85fc609afc3aef7a6557f3340b9c70f06001f1b2d4360739f0e662b56a7b8cb5  enwiki-biology-09.wpack
b00aedab28add8d5c5366bc6f589235cb27ec697551b5fe47d76d2762a9182c7  enwiki-biology-10.wpack
8f36f0e85ac225dfc2b46786095d64a56bf9f511a4ebec069eaed0d4a9fd3595  enwiki-biology-11.wpack
7b642e114cf9a96e86213a8d0b8db67284b4769a06a7b87472754328c77f6658  enwiki-biology-12.wpack
a7fff87c17e49f05c0017a5cb045a4ae3aa50c00dd11ec21fa516601f1729d66  enwiki-biology-13.wpack
2c0cfe1d6306f68b0ff897aae785472271bab82d973ee3a91e2900aed1eca079  enwiki-biology-14.wpack
5e2ad3e809046b0b3ddd41b69a1cea1ad8e8ad683f37d8166bfc786e32c7facc  enwiki-cs-01.wpack
efb8af7ea5bb1eb1c0bb2fbedfa2eca5453c17fb0ead765fee1b04042b557047  enwiki-cs-02.wpack
e6f1cba3e8d56d71c7e06d9ca33c6a85ee2985df620b5e5b8a26f745a648fee8  enwiki-maths-01.wpack
d6423b186b3a555774bed17bf41ada5562131e3f125cc5939e494ce741ee72cb  enwiki-maths-02.wpack
eaca17169d1616101b402ec938508febe22815371c3136dca9b153bc3795c31d  enwiki-maths-03.wpack
208001daa18fae447ccbbfbeabd7330641f0b6a7b87c535c213c9d8e86e86c2f  enwiki-maths-04.wpack
203f08e2df1496a6c2b3a9f317d6ab0936e9be0bc9ed93f6e74862d7d2a32dcc  enwiki-maths-05.wpack
25e3a48b55701351cfd48ada08a52ecb2777b5abb256549f80520926f1389535  enwiki-maths-06.wpack
34d8974a4d79cca47a959e4a3346efa601dbcacda11e1a396e43263b52011603  enwiki-physics-01.wpack
6e43579eab4a95fb145307c25da30dca213e3014273c59a78eae3c2d7d0b29e3  enwiki-physics-02.wpack
9bdc90d3231140e24e7df1a0515b8a3bb8282592d16ee4077de115daf1e44b5a  enwiki-physics-03.wpack
4982129a17f9a0d485fe3cb94b28398fee9db3f7e180defbfc1f8faa08564fd7  enwiki-physics-04.wpack
```

## Official home and registry (owner's OK, 2026-12-23)

- The official article packs for maths, physics, computer science and biology are now `<card>/series-v2-core-2026-12-23` (26 packs, version 2; `series-v2-core.sha256` verifies). Their 14 image volumes are unchanged and stay only in `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` (12.5 GB; the card has 6.7 GB free).
- That backup is left untouched as the 12 December set, which is what the A54 holds until the updates are installed.
- Official registry: `tmp/series-v2/registry.json` is now the registry with every subject at version 2, copied beside the packs in `series-v2-core-2026-12-23` and `series-v2-earthspace`. The previous one is kept as `tmp/series-v2/registry.before-map-2026-12-23.json`.

Where each official set now lives:

| Subjects | Article packs (version 2) | Image volumes |
|---|---|---|
| chemistry | `<card>/series-v2-signed` | same folder |
| earth and space | `<card>/series-v2-earthspace` | same folder |
| maths, physics, computer science, biology | `<card>/series-v2-core-2026-12-23` | `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` |
- CI on `add-image-map` `1c3b1a6e261aadf52b6871e0e23708620f2959a4`: all passed. Rust workspace 51413313346, Pack inputs on Windows and macOS 51413313287, Android FFI bridge 51413313427, Platform shells 51413313301, Desktop Windows and macOS 51413312612.
