# REM-019.3 — Signed catalog for the version 2 packs, 2026-12-23

**Status: the catalog is built, signed and verified locally. Nothing is published.**
- It is catalog **sequence 2**, listing all 75 files: 49 article packs at version 2 and 26 image volumes at version 1.
- Signed by the pinned publisher key `ee24d083334a607f`.
- The update paths are tested, including two runs of the real signed catalog through the client:
  - transfer;
  - an interrupted transfer and resume;
  - no connectivity;
  - a failed update that keeps the installed pack.

## The catalog route

**Tools** (`tools/wiki-pack/src/signing.rs`, format `foundation-wikipedia/catalog/v2` in `wiki_pack_format::publisher_catalog`):
- `catalog-entry <pack> <title> <url>`: checks the embedded publisher signature against the pinned keys and reads every object. It refuses custom packs and prints the entry, with `pack_id`, `kind`, `project`, `snapshot`, `lineage`, `version`, `title`, `url`, the exact `bytes`, the `digest` and the `image_volumes`.
  - `digest` is the pack's manifest transcript SHA-256, which is the pack's identity.
  - The SHA-256 of the file bytes is recorded separately, below.
- `catalog-build <publisher> <sequence> <YYYYMMDD> <out> <entries…>`: checks the whole catalog before writing it. It refuses a lineage listed twice, a duplicate digest, and an image volume that an article pack names but the catalog doesn't list.
- `sign-catalog <key> <catalog.json>`: writes `catalog.json.sig`, signed over the exact bytes.
- `verify-catalog <catalog.json> <catalog.json.sig>`: checks against the pinned keyring.

**What is already published** (ADR 0009; read with one unauthenticated `curl` on 2026-12-23):
- `https://github.com/ekkus93/foundation-wikipedia/releases/download/catalog/catalog.json` is the v1-format test catalog: **sequence 1**, generated `20261116`, listing only the synthetic `test-sample` pack.
- That pack is in the pre-release `packs-20261101`.
- The current client refuses the v1 format, so for it there is no catalog yet. Clients that stored sequence 1 must get a higher sequence. **The new catalog uses sequence 2.**

**URL scheme** (unchanged from ADR 0009):
- Packs: `https://github.com/ekkus93/foundation-wikipedia/releases/download/packs-20261101/<pack_id>.wpack`. Every pack's snapshot is `20261101`.
- Catalog: `…/releases/download/catalog/catalog.json` and `catalog.json.sig`. The app is pinned to these URLs in `crates/wiki-ffi/src/pack_download.rs`.
- Every file is under GitHub's 2 GiB asset limit. The largest volume is 1,073,991,178 bytes.

## The catalog

Location: `tmp/catalog-v2-2026-12-23/` in the main checkout (moved there from the subagent's worktree on 2026-12-23) (git ignores it; it is not committed, so that it stays unpublished):
- `catalog.json`;
- `catalog.json.sig`;
- the 75 entries in `entries/`;
- the file checksums in `files.sha256`;
- `verify.txt`.

| | |
|---|---|
| Format | `foundation-wikipedia/catalog/v2` |
| Publisher, sequence, generated | `foundation-wikipedia`, **2**, `20261223` |
| Entries | 75: 49 article packs (version 2), 26 image volumes (version 1; unchanged by the version 2 conversion) |
| Total bytes | **28,415,830,926**: article packs 3,475,974,541, image volumes 24,939,856,385 |
| `catalog.json` | 65,652 bytes, SHA-256 `be1a0083e425f17986fdb44f3e21329292b3b87c191532a5e1df60224acb53dc` |
| `catalog.json.sig` | 285 bytes, SHA-256 `1e557ebf78c69f1ccf8f23ba5d13bd3149ea1143fc1e64cc188d714425a3f8a8`, key `ee24d083334a607f` |
| `verify-catalog` (pinned keys) | `Verified catalog: foundation-wikipedia sequence 2 (75 packs, key ee24d083334a607f)` |

**How it was made.** Everything was read only: nothing on the card, in the backup or in the registry was changed.
- `make_entries.sh` runs `wiki-pack catalog-entry` on each file and records its file SHA-256. Its inputs:
  - `<card>/series-v2-signed` (chemistry);
  - `<card>/series-v2-earthspace`;
  - `<card>/series-v2-core-2026-12-23`;
  - for the 14 core image volumes, `~/foundation-wikipedia-backups/series-v2-official-2026-12-12`.
- Each file's signature verified against the pinned key, and every object verified.
- All 75 file SHA-256s match the checksum files beside the packs: `series-v2-chemistry.sha256`, `series-v2-earthspace.sha256`, `series-v2-core.sha256` and the backup's `SHA256SUMS`.
- The 49 article-pack checksums also match `REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23.md`.
- Then these commands, with `wiki-pack` built in release mode from `7dbff017`:

```
wiki-pack catalog-build foundation-wikipedia 2 20261223 catalog.json entries/*.json
wiki-pack sign-catalog ~/.config/foundation-wikipedia/publisher-signing.key catalog.json
wiki-pack verify-catalog catalog.json catalog.json.sig
```

The key was passed only to `wiki-pack`. It was never printed or copied.

**Titles:** "Biology, part 3" for article packs and "Biology images, volume 2" for image volumes. The subject names are Biology, Chemistry, Computer science, Earth and space, Mathematics and Physics.

**Image volumes needed per article pack** (the last column below):
- chemistry needs 16 volumes (14.3 GB for one pack's first download);
- earth and space needs all 26 (24.9 GB);
- computer science needs 8 (6.6 GB).

So the first article pack of a subject downloads many gigabytes of volumes. The app shows this total (`download_bytes`) before it starts, but the owner may want to know it before publishing.

Columns: pack, kind, version, exact bytes, file SHA-256, catalog digest (the manifest transcript SHA-256, which is the pack's identity), and the number of image volumes named.

| Pack | Kind | Version | Bytes | File SHA-256 | Catalog digest | Volumes |
|---|---|---|---|---|---|---|
| `enwiki-biology-01` | articles | 2 | 72,696,702 | `3c3ab788a04c028411184607565eac4b640b63043e2a8a8a9405e2c2a5594286` | `cbacdd56c708c11e6a8ec7d2b8b71b8372aa97890dca7dbb670834563c9f8a07` | 14 |
| `enwiki-biology-02` | articles | 2 | 72,124,975 | `1332d1f3bca0f6ac521757e412854cda73a503e6e683125530849b0f61a941dd` | `9e3eedccbf556709a20bcff6fbd5f0f58aba19ee8f19eab8b7222eb0192c861b` | 14 |
| `enwiki-biology-03` | articles | 2 | 73,447,666 | `dd17570f26bde64449a0fc119a82b05d483be85937f774c1bc56a3dc384cac4b` | `3c3c727ded5b62ebc3bff8eb3387919cd5b26afffa104aa1e95ab0cae650cd66` | 14 |
| `enwiki-biology-04` | articles | 2 | 73,278,527 | `4940bd86c2962f7b3621390613dbbd3a0c1f45e8019cf08a76c79464c9df3579` | `c43b57ffde65b48f88edd7528c44347556f2ca2cec46312ccaf73ba65416f408` | 14 |
| `enwiki-biology-05` | articles | 2 | 74,984,346 | `07501645045fb443eb66680c33826248b1367e8615eb5bda664d4be6ea252941` | `402e71c9ce14026d476d6158b0fc9625bd5ad644ae9c9d048398f9d50e2b34fa` | 14 |
| `enwiki-biology-06` | articles | 2 | 76,147,410 | `ba77bfb309d573978994ee4b5d783f5e48c3b6368d8d77027f44e66b51f0d7d7` | `3fbab36cc88f06b74e64ef5704c48978d2640226c4c2f3ca12983e4d10467022` | 14 |
| `enwiki-biology-07` | articles | 2 | 74,944,802 | `251b053c82de6d6c7b884dd27f868156d95c2542deff0c80b641dfdd76fd4933` | `0f1b29c7b220eaaf77c023766c594616426d9746ca5ba724637d895b65507247` | 14 |
| `enwiki-biology-08` | articles | 2 | 72,008,279 | `e2a2c53b999c9d80cabb424ab907910587e0c3037b5db44b15f7b31a0de90d42` | `98ce665c9166916986b8c65e9f0c52573da1378116d6c688120ce8357a0bc091` | 14 |
| `enwiki-biology-09` | articles | 2 | 75,280,780 | `85fc609afc3aef7a6557f3340b9c70f06001f1b2d4360739f0e662b56a7b8cb5` | `645f2feaf227c392c4d8aae2537ee0c6566a3b83eeb4a3f09cf6b56ce2832cfa` | 14 |
| `enwiki-biology-10` | articles | 2 | 70,185,029 | `b00aedab28add8d5c5366bc6f589235cb27ec697551b5fe47d76d2762a9182c7` | `f93d6d797898d727485637dda53ceebbeb4dda882f2946e07f41b9c8af5f2ac3` | 14 |
| `enwiki-biology-11` | articles | 2 | 73,941,097 | `8f36f0e85ac225dfc2b46786095d64a56bf9f511a4ebec069eaed0d4a9fd3595` | `3aa299fbb2288c0632ba9df23aaf6d2c98131a301a296a6656e6381ef5e586da` | 14 |
| `enwiki-biology-12` | articles | 2 | 75,813,638 | `7b642e114cf9a96e86213a8d0b8db67284b4769a06a7b87472754328c77f6658` | `72e835d60e038045b5e5e56f4376edd684aaac44159f741234553c1e3d24726c` | 14 |
| `enwiki-biology-13` | articles | 2 | 73,955,796 | `a7fff87c17e49f05c0017a5cb045a4ae3aa50c00dd11ec21fa516601f1729d66` | `24582be4929c8c22bff738e8e4b8e2c6bd6bba106dc7b3633665df96cf110ea1` | 14 |
| `enwiki-biology-14` | articles | 2 | 73,162,999 | `2c0cfe1d6306f68b0ff897aae785472271bab82d973ee3a91e2900aed1eca079` | `5627500c62d1dbcdea45e0dfe0452c37e4f848dc0c08eeca67b4eaaea8292913` | 14 |
| `enwiki-chemistry-01` | articles | 2 | 65,224,802 | `21f39bc23e33b475ec809f3626aad262b49809cc6ab89a5f75240ae3fc42e2b8` | `36c1ae34a96cb005f915f396805031c00448fdfbc220cf125156dc5c8cb9f9e2` | 16 |
| `enwiki-chemistry-02` | articles | 2 | 64,844,975 | `ed81a5fc768b2ee721f7658f9abfa2c380b3fea65bd8a57c353679e068b4085d` | `624382e1d5fe56062b50598f8dbab49b9ed5aaa10b5540703620cf89535b7fb3` | 16 |
| `enwiki-chemistry-03` | articles | 2 | 67,183,322 | `cc6c2e03dfb886e0adebcbc1b5a17cdfeec2e34848140deeb7244e9588d9aa75` | `0e541b719d54d78cf9eeeea418197ee9d5af158ae010724b034d06cc0e02ddf7` | 16 |
| `enwiki-chemistry-04` | articles | 2 | 66,525,874 | `f0c7390fa97db99a8de8ae547a588e5c079e9bf14d3a17c4233011fe99d53e3b` | `58c25a233cc4292e62cf803db6bc7b024c88523c038c9cfc4ec8508757b7cd0d` | 16 |
| `enwiki-chemistry-05` | articles | 2 | 65,954,301 | `7f2aff458e9e9c43a9fe88d80e43e34fd998537f6113a977ba24a573ac4768c1` | `f7a1f57307663f68dabec8548ecfbb60fad022f0787a54faf961760e0262cc59` | 16 |
| `enwiki-chemistry-06` | articles | 2 | 66,656,641 | `4836f9a0d93af6583c844092a73bac947bc0b482148779977e60fee60f9ee764` | `31db6dbfff3c0ae1381b3d26a4e97562b182a7131c68d307ff672ec6d5373275` | 16 |
| `enwiki-chemistry-07` | articles | 2 | 68,213,913 | `3c97a91e1b0b0d4fb2f3cc005d746d277445c7de7e0bc0f7d3a877531b1bf9f5` | `de8812cd1f67c02deec01247ca6feea5dc67a3fe2710470d9dc4c1497ffbb6cf` | 16 |
| `enwiki-cs-01` | articles | 2 | 45,670,417 | `5e2ad3e809046b0b3ddd41b69a1cea1ad8e8ad683f37d8166bfc786e32c7facc` | `1ee8e0fc1c7d0600737c269356966be4d69655baf321da68a3cd7e9da97055a0` | 8 |
| `enwiki-cs-02` | articles | 2 | 48,515,988 | `efb8af7ea5bb1eb1c0bb2fbedfa2eca5453c17fb0ead765fee1b04042b557047` | `fe270cc0147613a80e8002d6856de2841795641635b8518937f43d3a773ef2ee` | 8 |
| `enwiki-earthspace-01` | articles | 2 | 79,136,016 | `b0ff8664345cc007491013b02edb3fe489efa8c8cd439c888d9f564756671681` | `13db4880186a58162dd4cada241faef684d3941549523ff42c456acc28377aef` | 26 |
| `enwiki-earthspace-02` | articles | 2 | 72,397,157 | `c81f6c8daa18a21cb2aff5fda2e2d139a3977a2fb6f1996f57b024f1227b42e8` | `caba625d37b2290c3c6ec1846ff6b33c5a0e3f5df631e5785915ece6c706586b` | 26 |
| `enwiki-earthspace-03` | articles | 2 | 79,383,708 | `9cfdf61887ab2b403bf048a95568f5d4e09361bafeff38d0dbc50766e54c9c47` | `f66448a91627fe54c88acebe251dff35b29b6c98bdb1cecfaef82c4bd5732295` | 26 |
| `enwiki-earthspace-04` | articles | 2 | 76,723,496 | `5f122409b9c11131132da7572bee73effe4fa6b656fc17ec8d08283392597cfe` | `7a6c6ddd846aeb90d2d86188bc28378a23333494513cbf9298ea150e844c6f87` | 26 |
| `enwiki-earthspace-05` | articles | 2 | 75,165,083 | `ee9a565a9066c67c566718c92f7d3b74a22a2a97943c2be40f6f37dc047bea52` | `b40fe51141f1ced1398ff40fb2275514a57e1c52d26dc4d68ab581b52ea78ca1` | 26 |
| `enwiki-earthspace-06` | articles | 2 | 77,559,125 | `fcb700da0b9ece9fb037df819f779f13a172ed367d6fd21393c7a301ceeecb7c` | `829a7e0d4c2039bd5bcb4f2284680f779a3a161dc2bbc8311e53926c13fffbc6` | 26 |
| `enwiki-earthspace-07` | articles | 2 | 78,122,846 | `bb74df72d9068692a49b73a9da3d762d66f09bfb491ffadec51fccf41006e8ae` | `a2ba231aab4046a8859181ab2d2cb57f309dc2a97a3cd753ca49f200e1e4a2b6` | 26 |
| `enwiki-earthspace-08` | articles | 2 | 73,799,555 | `e0e0267ed312c9abcd71f21aaade765b2612fdcee1b53cd302ea6690195cb4b8` | `45c8f76ed4d89e13e6da855961112b1b1c59fd370930e5e667e50bee962820da` | 26 |
| `enwiki-earthspace-09` | articles | 2 | 79,159,047 | `1b458658ba93835d2eda21c8282b23e48787132e0e618ad5f0f0e16855624ee9` | `6d63190ae72f70b197b04aabefc788870dd7f619728c9e8af82d03507af2cdde` | 26 |
| `enwiki-earthspace-10` | articles | 2 | 77,264,365 | `db9a5b8e599bae668170340f4f8930ee745df185c5b300d9468cd22c1dc051a9` | `1777c229832625adbf6f2e980051e81ce00031de66f46156e5341fe3cc004eee` | 26 |
| `enwiki-earthspace-11` | articles | 2 | 78,357,873 | `c4c590ab45accf85b13882c0b1465695bca05e7646e29671543b059d23012973` | `13ec011dda5b58266727f35dcf5f054459e9dc865b960ddfd2fdcad6b42cfb01` | 26 |
| `enwiki-earthspace-12` | articles | 2 | 74,918,301 | `f2828f0ff2a9402d66b663612e1c2c70e53971cda5cffd058ecbcf66d2a61bc0` | `b5b3ed1fa1f5cc209dfac993a43c1153e2839a49d84a0b57b560b63234e09065` | 26 |
| `enwiki-earthspace-13` | articles | 2 | 78,916,738 | `f91c8960491cc38fd99bde4b21c5ca300b226452e6dc6b557674349b3f1bc33c` | `c213a8deedf05fd89a79939be26e7674f2aba2a8c652251b8b878d71351820cc` | 26 |
| `enwiki-earthspace-14` | articles | 2 | 79,549,156 | `13f69247dfdc21a93d6767766270d3a6754770a8f09e0c0c2bcf454bf3bf8f10` | `6c007b1ff952938117dc1819e67d1cd0e7371e23745b4c89b698a87e834cf86a` | 26 |
| `enwiki-earthspace-15` | articles | 2 | 73,305,160 | `80d1325ab4b0084fff1f2853a6d78c2fccd493b2797ba2848435861f44b28134` | `4b2c53c043684fbca2dd2aa83666742aad372ab14948801fe42fb4520ab5f350` | 26 |
| `enwiki-earthspace-16` | articles | 2 | 76,750,109 | `8f8bfdcdce1d4bb7382007be574f0271dfd37ea33497192cd643ca3610a3edde` | `71b21cbf3bddd5c18bda1505d2cd7655fc2c78ab4a5ff8044c221da510983ad2` | 26 |
| `enwiki-images-biology-01` | images | 1 | 1,073,991,178 | `9aa177437be272da97a70820762d92a7b7d29b759db1367cc78bb75c1b35c6b8` | `b1a6460045a9b3c6caad2e5b2de7ea1a165cda66dcabff82cf3d8c6bb0199ca6` | 0 |
| `enwiki-images-biology-02` | images | 1 | 1,073,987,889 | `c6a05370cddad7d9fe9a01663163d912e4bc6477d0e41042e924a6c1a431c424` | `5be3cc8f99ebb751d06c5c040c9b9bb0be49a07443082c652f434cca3e4b7b2e` | 0 |
| `enwiki-images-biology-03` | images | 1 | 1,073,939,390 | `bce93374bf7cfb7654cc8c3cdfe57fe6ea7f4cc5d88090927d766961302842d6` | `37b957c953716e93bab754768c89f9b0aa925e2aaec1361cd22d3c6c2889b6e4` | 0 |
| `enwiki-images-biology-04` | images | 1 | 1,073,923,314 | `6863a6a936ae45ab01fa6e03fcebf14a4db38d913c15396d09c9bb1db4fee277` | `f7d68262a05223aaa0bb588f542b4cb86cd6e9a9eb71a74abb23a8d905e325cb` | 0 |
| `enwiki-images-biology-05` | images | 1 | 1,073,929,361 | `4ab8de839c4ad3b676720ca995806283daaab9a5995a79cfa39679ca0165b1a4` | `709e2adf87496652a1ff21b330e92bded4ce3d54b82286ace7ae7c72e0e09f67` | 0 |
| `enwiki-images-biology-06` | images | 1 | 540,047,600 | `273a5d02837119eddc1c839eff1766e06d085f02693eec8f0fb78f7e230e2321` | `43f0ea0de990af52bf19ba3b8c897ed8b5ac0be548117f1f2006979b7b0c2131` | 0 |
| `enwiki-images-chemistry-01` | images | 1 | 1,074,196,198 | `31a064c351b33c1d5c33c2598efc5b5ef46faa19b33a739e510a93016862e692` | `1af93e4dbbebb58cd07866d601ab45122a21806943ec72fe32fea55b9abc42d6` | 0 |
| `enwiki-images-chemistry-02` | images | 1 | 757,043,140 | `ee8784396f6fed2bc0f8e4d54afb1e7589d3c63f82c37792c234dd50a11f2788` | `7d9286fab7f62cf52ccedac332b86b63560ec281929c8230704ab508d005aa64` | 0 |
| `enwiki-images-cs-01` | images | 1 | 307,622,549 | `7f4cbffceb3bc079416341fb91378f0fc80f18ec7cc459cec7015740ce06f461` | `fa97263a0ef3808ef80da14a00640268a0cd0cff005789590bdf3350be0c147d` | 0 |
| `enwiki-images-earthspace-01` | images | 1 | 1,073,968,451 | `57f4922518e910318a9155840695502e819eb26e15ab8dbf73ff49fdce3804d8` | `6e7014d81c11177f0128dcee6d98e7c0dad11da2ca676f394e26b7a9ddcae41d` | 0 |
| `enwiki-images-earthspace-02` | images | 1 | 1,073,987,319 | `1daad5f3a990a2158abdfa7340d7104cf7300cd9b83f6f145e7120fa1d724500` | `6b9691f1303f8d6361d24f48cae320630118337979b078a65a707f7e9b535b65` | 0 |
| `enwiki-images-earthspace-03` | images | 1 | 1,073,965,627 | `f76f5bf72842ca82262d4d0a7d0794db1fd25c1c179f2c520746a85ba99738ba` | `e572cb2808f8733c912766786fc65918049a3a9e0d2fea01470a7591ebb27f70` | 0 |
| `enwiki-images-earthspace-04` | images | 1 | 1,073,981,810 | `c04d52a921bce9c310ba671de1b0afe5baae784ddc5f0b5b3a07775cd1b85e18` | `23fb5e9826ec5def945b6138828ed4e1110c8bbb48f024052cdda4ddcc5da1b7` | 0 |
| `enwiki-images-earthspace-05` | images | 1 | 1,073,963,925 | `c50bf8f124018c61275bd3142255abaec6c7741a4dfbd246ab2cc97a561a3b45` | `0b3290fe5027acb908db89ebe29acf9e2a081c528b89fcab67ba5d57616f90b7` | 0 |
| `enwiki-images-earthspace-06` | images | 1 | 1,073,447,268 | `15b2bd9de814842d4ec79a353b216316324b23c1e809cef8d1d9336ff04c05f8` | `f54da79e49939f5c5b6ca69a348f8ba7dd0677b5956586ad2e6583141bba0f5b` | 0 |
| `enwiki-images-earthspace-07` | images | 1 | 1,073,772,260 | `4598ea19005ba81d2b4b481e764106263f33422bb82c2d085d118ab0c9fdb292` | `ef81be8986689152c9a783b7aece8d6bcd778c7f15fddb8a87090c8bb7570af2` | 0 |
| `enwiki-images-earthspace-08` | images | 1 | 1,073,930,631 | `11a931e23005ef23eaeaf6e55b4016e311925c0cd0d42b305c584e3853fddf52` | `9c288abaffd566bfe15bba6c9e4ef5cc9cb5e0e19656815ecbf41bbd98378730` | 0 |
| `enwiki-images-earthspace-09` | images | 1 | 1,073,909,446 | `3d3322e773a9cc3f06c5992a24ade566bb23eaf907388bf00072ecdb12aa255b` | `0b993e4aa8497156d6238a9505e2331c52004315029dda09b03bfd85d9431bf1` | 0 |
| `enwiki-images-earthspace-10` | images | 1 | 926,744,558 | `0d54d8cd5a53e09d1188a978485fdeed02d8e42a5fee1d721f29ea31233cbe48` | `68574bc2fba034ccf3f0cdf0b93adb1558b2e6b027dd4c4fab5ad2ea91bcec3c` | 0 |
| `enwiki-images-maths-01` | images | 1 | 1,073,965,474 | `5a6de44be2360e9e5defe883f94f522da3007977c36ede4c557655b2ae834996` | `ed44b8161fa57421f7242143edc75b7ed1ab9859924a402dcd2df2eba135f1ec` | 0 |
| `enwiki-images-maths-02` | images | 1 | 1,073,926,177 | `28fe61adfd8fffa1441dc8775124abcf5e65b0a72f12ed32addbe2b0cd128cef` | `30f1f8ec845b296fec48eec158c1f5c7dbfa5efef1e2afde044a7aca34ebe7a1` | 0 |
| `enwiki-images-maths-03` | images | 1 | 1,073,868,501 | `cf985ae04dffadebeb33b8bce42428c7daea50b3d269b02ecc5408bbcaf6f0ee` | `62c14e3cc938a8d23ce02044e2408e60741b83ca406c6a1b97340eed4619ca8d` | 0 |
| `enwiki-images-maths-04` | images | 1 | 304,598,039 | `ae6dd79d2d5a6b5ccfb713929adef747528955d7955e027dd9548d24bf386efe` | `e32c71c87ab3e08dd2330b84b1b1beaa3d50d8675cd18de45a9f86f6fdb6bc77` | 0 |
| `enwiki-images-physics-01` | images | 1 | 1,073,942,328 | `f571f821b24eb03beb9417993bb07e1c73b62ce445ffeeff80e43e247fade792` | `07f24daa20324d876dc62c79c686f1c5218d19c618c6c449b70735eacae941db` | 0 |
| `enwiki-images-physics-02` | images | 1 | 1,073,962,951 | `2541850f7bfbdae3ce4069c24dc0ac3eca8f8ca4a8c16171229cb71ecc93eebc` | `4b1bf6ce4d3e806d04c8c5ae69ad7e5ffa56976aebc6e612719c1163626f8dc4` | 0 |
| `enwiki-images-physics-03` | images | 1 | 625,241,001 | `e33525f4584fc0b4d40867f88ceb66f9aaa30270ae9b5bf9a0a927bbb3e2a9b6` | `61d1b63de9e3efacf2e5b6d4a623fb162e27753a123e18eaf261b465b47df4f3` | 0 |
| `enwiki-maths-01` | articles | 2 | 60,976,363 | `e6f1cba3e8d56d71c7e06d9ca33c6a85ee2985df620b5e5b8a26f745a648fee8` | `037ce4e2bec06fbfce8b350fcdcded91cc3f7b72afe4fea8ab5ab737398d5bb6` | 4 |
| `enwiki-maths-02` | articles | 2 | 63,671,150 | `d6423b186b3a555774bed17bf41ada5562131e3f125cc5939e494ce741ee72cb` | `7337b1b7aca6eb6e1e6368944511f82ccba17929965cdd16be0f7a65d794d1d2` | 4 |
| `enwiki-maths-03` | articles | 2 | 64,944,873 | `eaca17169d1616101b402ec938508febe22815371c3136dca9b153bc3795c31d` | `0802d6619d003c0e71ae454a37bbe300384ccf7460d40b6342ec409c6c9750c0` | 4 |
| `enwiki-maths-04` | articles | 2 | 64,903,355 | `208001daa18fae447ccbbfbeabd7330641f0b6a7b87c535c213c9d8e86e86c2f` | `deedc1bfc365e9c44589de59a23be269d5ef577162a50c9d51fc352b660a684b` | 4 |
| `enwiki-maths-05` | articles | 2 | 63,911,533 | `203f08e2df1496a6c2b3a9f317d6ab0936e9be0bc9ed93f6e74862d7d2a32dcc` | `f8a6d2051bfe2f9751b415f9ae297b66e2b79494475546fa05bed39d7fc06bba` | 4 |
| `enwiki-maths-06` | articles | 2 | 62,288,888 | `25e3a48b55701351cfd48ada08a52ecb2777b5abb256549f80520926f1389535` | `d94a3965b9bcf55c1aaa805f92005197e6c66652f0bc6cd6c6f18cdb9e8451f7` | 4 |
| `enwiki-physics-01` | articles | 2 | 68,498,925 | `34d8974a4d79cca47a959e4a3346efa601dbcacda11e1a396e43263b52011603` | `d666432ee69c5fd8f124731879ee50ba2dc29446165f9300c87c6a498e204eb1` | 7 |
| `enwiki-physics-02` | articles | 2 | 67,431,074 | `6e43579eab4a95fb145307c25da30dca213e3014273c59a78eae3c2d7d0b29e3` | `4ea64533d2b35c8db28fa40423dd8711f02275918abcd49a54c2e5c111d96fad` | 7 |
| `enwiki-physics-03` | articles | 2 | 68,880,525 | `9bdc90d3231140e24e7df1a0515b8a3bb8282592d16ee4077de115daf1e44b5a` | `8350eda71bcf9273d2c63e20ba9b684a14813223c68f5421141a046088960f37` | 7 |
| `enwiki-physics-04` | articles | 2 | 69,197,841 | `4982129a17f9a0d485fe3cb94b28398fee9db3f7e180defbfc1f8faa08564fd7` | `addc4cd488418b8c4515d8e4ad127323a37b9eb55ca7ab55120ff52cd0b3ffe0` | 7 |

## Update paths, as tested

Every test goes through the code both apps use: `crates/wiki-ffi` `official_packs` (`refresh_catalog`, `plan`, `download_and_install`, `available_updates`) over the real rustls download client (`pack_download`). The test stand-in is a local TLS server, with a test CA, for `github.com` and the asset hosts. It answers with the same single 302 redirect and `Range` behaviour that ADR 0009 observed on GitHub. The real release host was never contacted.

| Path | Already covered | Added here |
|---|---|---|
| Transfer | `a_catalog_pack_and_its_images_download_and_install_as_verified_publisher`: volumes first, then the pack; Verified publisher; nothing left in holding | Real bytes: the real catalog, and a rehearsal (below) |
| Interrupted transfer and resume | `pack_download` tests: a truncated response keeps the partial file, `Range` resume, a server that ignores `Range`, a wrong range refused. `a_declined_install_…_an_interrupted_one_resumes` uses a pre-written partial file | A real dropped connection half way through an **update**. The partial file is kept, and the retry sends `Range: bytes=<half>-` and installs v2 |
| No connectivity | Only an untrusted certificate (`an_untrusted_certificate_is_a_transport_error`) | Connection refused, as in airplane mode. On first use nothing is stored. Later the stored catalog (sequence 2) and the installed v1 stay, no update is offered from the old catalog, and a download retry keeps the partial file. The app reports this as `LibraryError::Network` |
| Failed update keeps installed packs | `custom_packs_are_never_updated_and_a_failed_update_keeps_the_old_version` (corrupt v2), `a_substituted_tampered_or_custom_pack_never_installs`, rollback and tampered catalogs refused | Interrupted and offline updates keep v1 and keep it searchable. Real-bytes corrupt transfer |

**New tests** (`crates/wiki-ffi/src/official_packs/tests.rs`):
- `no_connectivity_or_an_interrupted_update_keeps_the_installed_pack_and_the_download_resumes` runs in CI. It passed on its first run, so no defect was found: the code already behaved as required, and this test pins that behaviour.
- `the_real_signed_catalog_downloads_resumes_and_updates_through_the_client` is opt-in (`#[ignore]`) and is driven by environment variables:
  - `FOUNDATION_REAL_CATALOG_DIR`, `FOUNDATION_REAL_PACK_DIRS` and `FOUNDATION_REAL_PACK_ID`;
  - optional `FOUNDATION_REAL_OLD_PACK_DIR`;
  - optional `FOUNDATION_REHEARSAL_CATALOG_KEY`.
- The opt-in test checks:
  - the catalog verifies with the pinned keys and is accepted over sequence 1;
  - every URL is `…/releases/download/…/<pack_id>.wpack`;
  - each file's size matches the catalog;
  - then it runs, in order: a corrupted transfer (refused, nothing of the pack installed), a transfer cut off half way, an offline retry, and a resumed install. The resumed install must give exactly the catalog digest, labelled Verified publisher, with every image volume present.
- The fake host gained a `cut` option, which drops the next asset response after N body bytes.

**The real signed catalog through the client** (opt-in test, pinned keys only, `7dbff017` code):
- `enwiki-cs-01`, run as an update:
  - Setup: the 12 December version 1 `enwiki-cs-01` and its 8 image volumes (cs 1, maths 1–4, physics 1–3) were installed first from the backup, by reading the files (they were not moved).
  - The catalog was fetched from the stand-in and verified (sequence 2, 75 entries, accepted over sequence 1), and it offered `enwiki-cs-01` version 2 as an update.
  - The plan fetched only the 45,670,417-byte article pack, because the volumes were current.
  - A corrupted transfer was refused, and version 1 stayed.
  - A transfer cut off half way, then a retry with no connectivity: both kept the partial file, and version 1 stayed.
  - Back online, the download resumed with `Range` and installed version 2 with the catalog digest, labelled Verified publisher. Version 1 was retired, and all 8 volumes were present.
  - Passed in 87 s.
  - Command: `FOUNDATION_REAL_CATALOG_DIR=<worktree>/tmp/catalog-v2-2026-12-23 FOUNDATION_REAL_PACK_DIRS=<card>/series-v2-core-2026-12-23:<backup> FOUNDATION_REAL_OLD_PACK_DIR=<backup> cargo test --release -p wiki-ffi --lib -- --ignored the_real_signed_catalog --nocapture`
- A fresh chemistry download was not run through this test. Its first download is 14.3 GB, and the stand-in holds the files in memory. A fresh transfer with real volumes was covered by the rehearsal below (6.6 GB).

**Rehearsal on real bytes** (run earlier, while the card was briefly unmounted):
- A catalog of the 40 official files on `/home` (14 volumes, plus the 12 December version 1 article packs), built with the real `catalog-entry`.
- It was signed with a **throwaway key** (`7fe13c874ba1ee53`, deleted with the rehearsal folder after the run) and sequence 2.
- `verify-catalog` against the pinned keys refuses it ("unrecognized publisher key"), so no client can accept it.
- The packs inside it are still verified against the pinned publisher key.
- Result: `enwiki-cs-01` downloaded with all 8 image volumes it names (cs, maths 1–4, physics 1–3). That is 6.6 GB through the client:
  - the corrupt transfer was refused;
  - the cut-off and offline attempts kept the partial file;
  - the resumed install was Verified publisher with 8 volumes present;
  - the test passed in 96 s.

**Checks:**
- `cargo fmt --all -- --check` passed.
- `cargo clippy --release -p wiki-ffi --all-targets --locked -- -D warnings` passed.
- `cargo test --release -p wiki-ffi --lib --locked` passed: 70 passed, 3 ignored.

## Commits and CI

- `7dbff01768371bcb5990d2a511fa0c246b47ac03`, `test(rem-019): cover offline and interrupted official pack updates` (the tests and the first version of this doc). CI on this exact head:
  - Desktop Windows and macOS 51521758526: passed;
  - Platform shells 51521741038: passed;
  - Android Rust ABI qualification 51521741145: passed;
  - Rust workspace 51521741086: passed;
  - Android FFI bridge 51521741180: passed;
  - Pack inputs on Windows and macOS 51521741079: passed.
  - All six workflows passed.
- This doc commit is documentation only.

## What the owner must decide or do

1. **Authorise publication.** Nothing has been uploaded, tagged or changed on GitHub. Publication means, in order:
   1. upload the 75 `.wpack` files (28,415,830,926 bytes) from the locations above to the existing pre-release `packs-20261101` of `ekkus93/foundation-wikipedia`, under the names `<pack_id>.wpack` that the catalog's URLs give;
   2. check each uploaded asset's size and SHA-256 against the table;
   3. only then, replace `catalog.json` and `catalog.json.sig` on the `catalog` release with the sequence 2 pair. That release now holds the v1 test catalog, sequence 1.

   Packs go first, so the catalog never names a missing file. The stable URLs `…/releases/download/catalog/catalog.json` and `.sig` are unchanged, and they are pinned in the app.
2. **Asset naming.** Version 2 packs keep their pack IDs (`enwiki-cs-01.wpack`). A later version 3 under the same `packs-20261101` tag would have to replace the asset in place. Options:
   - accept in-place replacement;
   - or use a tag per publication (for example `packs-20261101-r2`). This needs a rebuilt and re-signed catalog, but no code change, because the URLs come from the catalog.
3. **Release type.** Decide whether `packs-20261101` and `catalog` stay pre-releases. Also decide whether the `test-sample` assets stay in `packs-20261101`; the new catalog no longer lists them.
4. **Download sizes.** The first download of a subject pulls 6.6–24.9 GB of image volumes (see above). Decide whether that is acceptable for v0.1.
5. **Key custody.** The catalog was signed with the key on this workstation (REM-019.4 custody gate).
6. **After publication** (REM-019.5): verify discovery, download and update from the published bytes on desktop and the A54.
