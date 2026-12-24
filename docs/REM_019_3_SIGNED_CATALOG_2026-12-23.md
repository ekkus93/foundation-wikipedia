# REM-019.3 — Signed catalog for the version 2 packs, 2026-12-23

**Status: partly done. Nothing is published.**
- The catalog route is settled: sequence **2**, the `packs-20261101` release, the stable `catalog` release.
- The update paths are tested: transfer, an interrupted transfer and resume, no connectivity, and a failed update that keeps the installed pack. This includes a run over 6.6 GB of real official bytes.
- **The signed catalog itself is not built yet.** 49 of its 75 files are on the build card, and the card was not mounted during this session. The 14 core image volumes, which are on `/home`, are verified and their entries are ready. Building the catalog takes about 20 minutes once the card is back (see "To finish").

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

## Entries prepared (from `/home`)

`tmp/catalog-v2-2026-12-23/entries/` in the worktree holds the 14 image volumes of maths, physics, computer science and biology, from `~/foundation-wikipedia-backups/series-v2-official-2026-12-12` (read only).
- Each one verified with `catalog-entry`: publisher signature by key `ee24d083334a607f`, and every object.
- Their file SHA-256s match the backup's `SHA256SUMS`.
- Together they are **12,516,945,752 bytes**. All are at version 1: the volumes did not change in the version 2 conversion.

| Pack | Version | Bytes | File SHA-256 | Catalog digest (transcript) |
|---|---|---|---|---|
| `enwiki-images-biology-01` | 1 | 1,073,991,178 | `9aa177437be272da97a70820762d92a7b7d29b759db1367cc78bb75c1b35c6b8` | `b1a6460045a9b3c6caad2e5b2de7ea1a165cda66dcabff82cf3d8c6bb0199ca6` |
| `enwiki-images-biology-02` | 1 | 1,073,987,889 | `c6a05370cddad7d9fe9a01663163d912e4bc6477d0e41042e924a6c1a431c424` | `5be3cc8f99ebb751d06c5c040c9b9bb0be49a07443082c652f434cca3e4b7b2e` |
| `enwiki-images-biology-03` | 1 | 1,073,939,390 | `bce93374bf7cfb7654cc8c3cdfe57fe6ea7f4cc5d88090927d766961302842d6` | `37b957c953716e93bab754768c89f9b0aa925e2aaec1361cd22d3c6c2889b6e4` |
| `enwiki-images-biology-04` | 1 | 1,073,923,314 | `6863a6a936ae45ab01fa6e03fcebf14a4db38d913c15396d09c9bb1db4fee277` | `f7d68262a05223aaa0bb588f542b4cb86cd6e9a9eb71a74abb23a8d905e325cb` |
| `enwiki-images-biology-05` | 1 | 1,073,929,361 | `4ab8de839c4ad3b676720ca995806283daaab9a5995a79cfa39679ca0165b1a4` | `709e2adf87496652a1ff21b330e92bded4ce3d54b82286ace7ae7c72e0e09f67` |
| `enwiki-images-biology-06` | 1 | 540,047,600 | `273a5d02837119eddc1c839eff1766e06d085f02693eec8f0fb78f7e230e2321` | `43f0ea0de990af52bf19ba3b8c897ed8b5ac0be548117f1f2006979b7b0c2131` |
| `enwiki-images-cs-01` | 1 | 307,622,549 | `7f4cbffceb3bc079416341fb91378f0fc80f18ec7cc459cec7015740ce06f461` | `fa97263a0ef3808ef80da14a00640268a0cd0cff005789590bdf3350be0c147d` |
| `enwiki-images-maths-01` | 1 | 1,073,965,474 | `5a6de44be2360e9e5defe883f94f522da3007977c36ede4c557655b2ae834996` | `ed44b8161fa57421f7242143edc75b7ed1ab9859924a402dcd2df2eba135f1ec` |
| `enwiki-images-maths-02` | 1 | 1,073,926,177 | `28fe61adfd8fffa1441dc8775124abcf5e65b0a72f12ed32addbe2b0cd128cef` | `30f1f8ec845b296fec48eec158c1f5c7dbfa5efef1e2afde044a7aca34ebe7a1` |
| `enwiki-images-maths-03` | 1 | 1,073,868,501 | `cf985ae04dffadebeb33b8bce42428c7daea50b3d269b02ecc5408bbcaf6f0ee` | `62c14e3cc938a8d23ce02044e2408e60741b83ca406c6a1b97340eed4619ca8d` |
| `enwiki-images-maths-04` | 1 | 304,598,039 | `ae6dd79d2d5a6b5ccfb713929adef747528955d7955e027dd9548d24bf386efe` | `e32c71c87ab3e08dd2330b84b1b1beaa3d50d8675cd18de45a9f86f6fdb6bc77` |
| `enwiki-images-physics-01` | 1 | 1,073,942,328 | `f571f821b24eb03beb9417993bb07e1c73b62ce445ffeeff80e43e247fade792` | `07f24daa20324d876dc62c79c686f1c5218d19c618c6c449b70735eacae941db` |
| `enwiki-images-physics-02` | 1 | 1,073,962,951 | `2541850f7bfbdae3ce4069c24dc0ac3eca8f8ca4a8c16171229cb71ecc93eebc` | `4b1bf6ce4d3e806d04c8c5ae69ad7e5ffa56976aebc6e612719c1163626f8dc4` |
| `enwiki-images-physics-03` | 1 | 625,241,001 | `e33525f4584fc0b4d40867f88ceb66f9aaa30270ae9b5bf9a0a927bbb3e2a9b6` | `61d1b63de9e3efacf2e5b6d4a623fb162e27753a123e18eaf261b465b47df4f3` |

**Still needed from the card:**
- the 49 version 2 article packs (7 chemistry, 16 earth and space, 26 core);
- the 12 chemistry and earth-and-space image volumes.

Their file SHA-256s are in `REM_019_3_CHEMISTRY_RECONVERSION_2026-12-23.md` and in the checksum files beside them.

Titles used: "Biology, part 3" for article packs and "Biology images, volume 2" for image volumes. The subject names are Biology, Chemistry, Computer science, Earth and space, Mathematics and Physics.

## To finish (needs the card mounted)

Run from the worktree, with the release `wiki-pack`:

```
C=/media/phil/0dad78de-d9ed-4b64-bd44-927e67378311/foundation-wikipedia
tmp/catalog-v2-2026-12-23/make_entries.sh \
  $C/series-v2-signed/*.wpack $C/series-v2-earthspace/*.wpack $C/series-v2-core-2026-12-23/*.wpack
# check: 75 entries; files.sha256 agrees with the checksum files beside the packs
cd tmp/catalog-v2-2026-12-23
wiki-pack catalog-build foundation-wikipedia 2 <YYYYMMDD> catalog.json entries/*.json
wiki-pack sign-catalog ~/.config/foundation-wikipedia/publisher-signing.key catalog.json
wiki-pack verify-catalog catalog.json catalog.json.sig      # pinned keys
```

Then run the opt-in client test below against the real catalog. Use `FOUNDATION_REAL_OLD_PACK_DIR` pointing at the 12 December backup, so the run is a real version 1 → version 2 update of `enwiki-cs-01`.

## Update paths, as tested

Every test goes through the code both apps use: `crates/wiki-ffi` `official_packs` (`refresh_catalog`, `plan`, `download_and_install`, `available_updates`) over the real rustls download client (`pack_download`). The test stand-in is a local TLS server, with a test CA, for `github.com` and the asset hosts. It answers with the same single 302 redirect and `Range` behaviour that ADR 0009 observed on GitHub. The real release host was never contacted.

| Path | Already covered | Added here |
|---|---|---|
| Transfer | `a_catalog_pack_and_its_images_download_and_install_as_verified_publisher`: volumes first, then the pack; Verified publisher; nothing left in holding | Real bytes (rehearsal below) |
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

**Rehearsal on real bytes** (the card was missing):
- A catalog of the 40 official files on `/home` (14 volumes, plus the 12 December version 1 article packs), built with the real `catalog-entry`.
- It was signed with a **throwaway key** (`7fe13c874ba1ee53`, kept only in the worktree's `tmp/rehearsal`) and sequence 2.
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

## What the owner must decide or do

1. **Mount the build card**, so the 61 remaining files can be entered and the sequence 2 catalog signed and verified (about 20 minutes).
2. **Authorise publication.** Nothing has been uploaded. Publication means:
   - uploading the 75 `.wpack` files (the 12.5 GB of core volumes, the 12 chemistry and earth-and-space volumes, about 10 GB or more, which are measured when their entries are made, and the 3.2 GB of article packs) to the existing pre-release `packs-20261101`;
   - then replacing `catalog.json` and `catalog.json.sig` on the `catalog` release with the sequence 2 pair.
   - Packs go first, so the catalog never names a missing file.
   - The upload needs a working `gh` login: the token on this computer is invalid.
3. **Asset naming.** Version 2 packs keep their pack IDs (`enwiki-cs-01.wpack`). A later version 3 under the same `packs-20261101` tag would have to replace the asset in place. Options:
   - accept in-place replacement;
   - or use a tag per publication (for example `packs-20261101-r2`). This needs no code change, because the URLs come from the catalog.
4. **Release type.** Decide whether `packs-20261101` and `catalog` stay pre-releases.
5. **After publication** (REM-019.5): verify discovery, download and update from the published bytes on desktop and the A54.
