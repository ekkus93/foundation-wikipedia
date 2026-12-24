# ADR 0012 — One library database, image volumes and pack format v2

**Status:** Accepted (owner, 2026-12-11), including the four open decisions as recommended: v1 support is dropped rather than converted on the device; article packs hold about 5,000 articles (one per subject when smaller); superseded versions are removed automatically once the new one is ready; the rebuilt series is signed as official with the pinned publisher key and stays local until the owner approves a release. Not yet implemented at acceptance; built since (see *Implementation status* below).  
**Date:** 2026-12-11  
**Requirements:** ARCH-001 (scale review), PACK-001, PACK-005, TRUST-001, TRUST-003, MOBPACK-002, MOBPACK-004, STORE-002, STORE-003, UPD-001  
**Replaces when accepted:** the on-device parts of ADR 0006 (one FTS index per pack) and ADR 0007's `FWPACK01` framing for new packs; ADR 0008's detached signature file.  
**Amended by:** [ADR 0013](0013-library-ingest-path-and-schema-8.md) (2026-12-24): the ingest write path, database schema 8 and search-index merging.

**Note (2026-12-20).** The ADR is accepted and built. The headings "Decision (proposed)" and "Replaces when accepted" are the original wording and were not changed.

**Implementation status (2026-12-18, REM-018.1).** The "Not yet implemented" above was true when the ADR was accepted; the decision below has since been built. The text of the ADR is left as accepted; this note records what exists, where it differs, and what is still open. Checked against the code at this date. Acceptance of the scale and device goals is **not** claimed here: ARCH-001 stays governed by the canonical TODO.

*Built and in use:*
- `FWPACK02` envelope, embedded signature block, record table and image volumes: `crates/wiki-pack-format/src/v2/`. Volumes are capped at 1 GiB (`MAX_VOLUME_BYTES`); `convert-v2` cuts about 5,000 articles per pack by default (`DEFAULT_ARTICLES_PER_PACK`) with a stable partition and a shared-image registry.
- One `library.sqlite` (`user_version` 6) with one contentless FTS5 index, one-pass install into `packs/<digest>.wpack` and `images/<digest>.wpack`, and `locking_mode=EXCLUSIVE` with WAL: `crates/wiki-store/src/library.rs`. `OfflineLibrary` in `wiki-ffi` has no active-pack setting. The A54 comparison of WAL against a rollback journal that §2 asks for is not recorded in the evidence documents.
- Saved articles in the library (§4, with the 2026-12-18 amendment): `library/saved.rs`.
- Signed catalog format v2 (`foundation-wikipedia/catalog/v2`, `wiki_pack_format::publisher_catalog`), one entry per lineage with `kind`, `version`, `digest` and `image_volumes`.
- Evidence so far: [scale test](../ARCH_001_SCALE_TEST_2026-12-12.md) and [first A54 pass](../ARCH_001_A54_SERIES_LIBRARY_2026-12-12.md) (four subjects; chemistry and earth and space were not yet built then). Later: all six core-science series have a source pin, selections, manifests and builds ([REM-013 receipts](../REM_013_1_SCIENCE_SERIES_RECEIPTS_2026-12-20.md), `data/science-series/`).

*Differences from the text above:*
- **Signing (§5).** `wiki-pack sign-pack` and `verify-pack-signature` handle `FWPACK01` only and refuse an `FWPACK02` pack. v2 packs are signed during conversion with `wiki-pack convert-v2 --sign <secret-key-file>`; `wiki-pack catalog-entry` checks a v2 pack's embedded signature against the pinned keyring.
- **Pack states** are `staging`, `ready`, `missing`, `untrusted` and `damaged`, not only `installing`/`ready`/`superseded`. Supersession is recorded in a `replacements` table, and a pack belongs to a *family* of (project, kind, authority, lineage). Where two copies of an article tie on revision and pack version, the lower digest wins.
- **Catalog.** ADR 0009's v1 catalog is replaced by `catalog/v2`, which has no per-pack signature-file URL (the signature is inside the pack). The current client accepts only the v2 `format` value. The published test catalog of 2026-11-16 (sequence 1) is v1; the next catalog must be v2 with a higher sequence (see ADR 0009).
- **Saved articles** follow the §4 amendment, not the original text.

*Supersession in effect:* ADR 0006's per-pack index, ADR 0007's `FWPACK01` framing for installed packs and ADR 0008's detached signature file no longer apply to what the apps install. `FWPACK01` is still read and written by the v1 CLI tools (`export-custom`, `export-official`, `stage-unsigned*`, `verify-staged`, `sign-pack`), by the retained v1 modules in `wiki-store`, and internally by `build-public-dump-pack`, `build` and `job` as an intermediate that `build_output::complete` converts to `FWPACK02` and deletes (REM-002; [evidence](../REM_002_INSTALLABLE_BUILD_OUTPUT_2026-12-14.md)). Only `job create --series-input` leaves an `FWPACK01` pack, as the input to `convert-v2`.

*Still open or only partly done from §6 ("Removed when this lands"):* the v1 install, activation and `media_*` modules in `wiki-store` have not been deleted. [REM-008.5's inventory](../REM_008_5_CALLER_INVENTORY_2026-12-18.md) records which are dead and which are retained and the phases for retiring them. How an article is shown when its image volume is missing (Consequences, last bullet) is built (per-volume status, repair actions and reader notes; see the [REM-014.1 availability evidence](../REM_014_1_AVAILABILITY_STATES_2026-12-18.md) and [REM-014.4 tests](../REM_014_4_AVAILABILITY_TESTS_EVIDENCE_2026-12-20.md)); whether REM-014 is accepted is governed by the TODO.

## Context

The core-science series (maths, physics, computer science, biology, chemistry, earth and space) is about 540 packs of 500 articles each, with about 220,000 distinct images (13.6 GB). Installing it on the owner's A54, whose library is on an exFAT microSD card behind Android's FUSE layer, exposed design flaws that were invisible with the few small packs used in testing. Two reviews found them: the A54 import traces (TODO ARCH-001) and an independent read-only audit of the format and the on-device store (2026-12-11). The claims below were checked against the code.

**What is wrong today**

1. **Images are one file each.** An installed pack is unpacked; every image becomes a file named by its SHA-256 in one shared folder. With about 110,000 images, filing a pack's images took about 10 minutes, and listing the folder takes minutes. The fan-out into 256 subfolders (`919dbd4c`) is a stopgap: it bounds folder size but keeps hundreds of thousands of files, slow collection, and a library move that copies each one.
2. **There is no library-wide index.** Every read goes through the packs one by one:
   - an image read lists `snapshots/` and parses each pack's whole `media/index.json` until the hash is found (`wiki-ffi/src/android.rs:967-1003`, `wiki-store/src/pack_media.rs:423-449`);
   - a link to an article no pack has runs one catalog lookup per pack (`android.rs:1117-1140`);
   - search runs one FTS query per pack and merges the results by per-pack BM25. That ranking is **wrong**: BM25 weighs a word by its rarity within one index, so the same word scores differently in each pack.
3. **Pack identity is the pack's name.** "Already installed" means a folder with the same `pack_id` exists (`pack_install.rs:254-268`), so a rebuilt pack with new content is skipped. After an update the older version can still win lookups, which go active pack first, then ID order (`android.rs:1145-1170`).
4. **Signatures are a separate file** (ADR 0008). A pack copied from an SD card, the main channel when there is no Internet, can never carry publisher trust; the series packs are therefore unsigned custom packs.
5. **Install reads each byte four to six times.** For a stream import:
   - a spool copy, then a full re-hash;
   - a write of each object with an fsync per object (about 870 per pack);
   - a re-hash of the staged tree;
   - two or three decodes of every article;
   - a re-hash of every duplicate image already stored;
   - and the full check again on the first start after install, because the installer writes no stamp.
6. **Startup checks are tied to the library's absolute path** (`wiki-ffi/src/pack_stamp.rs`). Moving the library re-checks every pack: 4.5 minutes for 74 packs on the A54.
7. **The search index stores every article's full text** (`search_index.rs:19-21`) although nothing displays it (only `bm25` is used). That duplicates, uncompressed, text already in the zstd shard.
8. **Packs are sliced for the builder, not the reader.** The 500-article cut repeats neighbouring packs' images: across the 316 packs built so far, 305,555 image entries are 219,508 distinct images. That is 19.0 GB shipped for 13.6 GB of images (+40%). Each new dump also reshuffles every pack, because packs are cut by dump member and title order (`series.rs`).
9. **Leftovers.** Each install writes a per-object `manifest.json` (about 500 KB for a biology pack), which pack listing parses twice. Saved articles live in per-article folders that are scanned on every image miss. About 8,000 lines of an earlier media subsystem (`media_objects`, `media_ownership`, `media_gc`, `media_install`, `media_manifest_install`) are unused by the apps. The "active pack" decides which copy of an article a reader sees.

The owner's rule (2026-12-11): fix the design properly; changing the format and rebuilding every pack is acceptable.

## Decision (proposed)

### 1. Two kinds of pack, in format v2 (`FWPACK02`)

**Article packs** carry articles only. **Image volumes** carry images only. An article refers to an image by SHA-256, as it does today; it never names a volume.

**Envelope:**

1. 8-byte magic `FWPACK02`.
2. The identity transcript, version 3, with its length (as in v2). New fields:
   - `kind`: `articles` or `images`;
   - `lineage`: a stable name for the series slot, e.g. `enwiki/biology/07`, or `enwiki/images/biology/02` for a volume;
   - `version`: a `u64` that only ever increases within a lineage;
   - for an article pack, `image_volumes`: the lineages of the volumes its articles use, so a missing volume can be named.
3. A **signature block**: a count, then zero or more entries. Each entry is a key ID plus an Ed25519 signature over a fixed domain prefix and the transcript's SHA-256. An unsigned pack has zero entries. Trust is decided from the header alone, before any payload byte is read, from any medium. The `.sig` file goes away.
4. The objects, in transcript order, unchanged from v1: raw bytes, each with its SHA-256 and length in the transcript.

**A pack's identity is its transcript's SHA-256** (its *digest*). "Already installed" means "same digest". Two packs of one lineage are versions of each other; the higher version supersedes the lower.

**Article pack objects:**
- `articles.shard`: the existing zstd frames.
- A small binary **record table**: page ID, revision, frame offset, length and frame SHA-256, plus redirects and normalised titles. It replaces the shipped `catalog.sqlite`.
- No search index: the device builds one library-wide index (section 2).
- **Size:** about 5,000 articles (about 50 MB without images), or the subject's whole set if smaller.
- **Stable partition:** an article's pack is chosen from a hash of its page ID within its subject, so a later dump changes only the packs whose articles changed.

**Image volume objects:**
- the images, back to back, sorted by SHA-256;
- **at most 1 GiB per volume**, so volumes stay well under FAT32's 4 GiB file limit and copies stay bounded.

**Shared images at build time:** the builder keeps a registry of every image already published in an earlier volume, so **each image ships once across the whole library**. An image that a new build needs and that is already in a published volume is not shipped again. When enough of a volume's images are no longer referenced, the publisher reissues it as a new version holding only the live images. That compaction is done once, on the build machine, not on every phone.

### 2. One library database on the device

One SQLite database, `library.sqlite`, in the library directory, owned by the one process that opens the library (as today). It holds:

| Table | Holds |
|---|---|
| `packs` | digest, kind, lineage, version, trust (publisher key ID or custom), file name, size, state (`installing`, `ready`, `superseded`), verification record |
| `articles` | project, page ID, revision, pack, frame offset, length, frame SHA-256 |
| `titles`, `redirects` | normalised title → page ID |
| `images` | SHA-256 → volume, offset, length, media type |
| `article_fts` | **one** FTS5 index for the whole library, **contentless** (`content=''`, `contentless_delete=1`) |

**Lookups:**
- **One copy of an article wins**, by a fixed rule, not by which pack is "active": the highest revision, then the higher pack version. The active-pack setting is removed.
- **Every lookup is one indexed query,** whatever the number of packs: an article by page ID or title, a link, an image by hash, and search. Search ranks with one set of word statistics for the whole library.
- **Journal mode:** `locking_mode=EXCLUSIVE` with WAL, so no shared-memory file has to be mapped through FUSE. This gets measured on the A54 against a rollback journal before being fixed.

### 3. Installed packs are kept as they arrived

An installed pack is **the pack file itself**, renamed into place:
- article packs go to `packs/<digest>.wpack`;
- image volumes go to `images/<digest>.wpack`.

Reads seek to the offsets recorded in the database. Nothing is unpacked, so the library holds a few hundred files at about 540 packs plus their volumes.

**Install is one pass** (stream or file):
1. **Header and trust.** Read the header and decide trust from the signature block. Refuse an official-origin pack without a valid publisher signature, and a superseded or already-installed digest.
2. **Copy while verifying.** Copy the bytes into `<dir>/<digest>.wpack.part`, hashing each object as it passes and checking it against the transcript. For an image volume, collect the index rows as the images go by. For an article pack, decode each article **once** to check it, fill its rows and add its text to the FTS index. Rows are written in short transactions while the pack's row is marked *staging*; readers never see a staging pack, so the library stays readable (search, articles, images) for the whole install, which on the phone runs in the background.
3. **Publish.** On any mismatch, delete the `.part` file and the staging rows. Otherwise fsync the file once, rename it into place, fsync the directory, then run one small transaction that marks the pack *ready* and moves search entries to the copies it now wins. That transaction is the publish; opening the library discards any pack a crash left staging. A pack whose file has gone is marked *missing*: it drops out of search and reads, and another copy of each of its articles, if installed, takes over.
4. **Recovery.** On start, a `.part` file, or a file with no `ready` row, is removed. A `ready` row whose file is missing marks that pack unavailable, never silently.

The folder import's holding copy becomes the install itself: the copier writes the `.part` file, and the processor verifies and indexes it. Images that are already present can never be met at install, because each volume is installed once.

**Verification is recorded once.** The database records "verified" with the digest, the size and the path relative to the library root, so moving the library to another card keeps the record. Every read still checks its frame's or image's SHA-256, as today, so a damaged byte is caught when it is used, not only at install. A periodic background re-check of whole files is optional and owner-tunable.

**Removing a pack:**
- **Article pack:** delete its rows (a transaction) and its file.
- **Image volume:** removable only when no installed article pack lists its lineage; otherwise it is kept, and the pack list says which subjects still use it.
- **Superseded versions** are removed once the new version is `ready` (open decision 3).

### 4. Saved articles

Saved articles move into the user-state database, with their images in a small user image file indexed in the same `images` table. Per-article folders go away. This is the last step, after packs, and is migrated in place because saved articles cannot be rebuilt from packs.

**Amendment (owner, 2026-12-18, REM-008).** Saved records, article frames and images all live in the library: tables in `library.sqlite` and a content-addressed `saved-objects/` directory. They do not go in the user-state database. Saves always own their bytes and share them with other saves by content. The migration moves existing files in by rename. Bookmarks, positions, history and chats stay in user state. The design is in [REM_008_SAVED_STORE_DESIGN_2026-12-18.md](../REM_008_SAVED_STORE_DESIGN_2026-12-18.md). *(2026-12-22, owner decision 18c: saves made from an installed pack own their bytes too, copied when saved; see [saving from packs](../REM_014_SAVE_FROM_PACKS_2026-12-22.md).)*

### 5. Building and converting

- **No re-downloading.** A converter (`wiki-pack convert-v2`) reads the existing v1 series packs, whose articles and images are hash-checked, and writes the v2 article packs and image volumes: stable partition, shared-image registry, record tables. Chemistry and earth and space keep building in v1 meanwhile and convert the same way.
- **One bad article no longer fails a pack:** the builder leaves out an article it cannot render, with a notice in the build report, as it does for deleted articles.
- **Signing:** the builder signs v2 packs into the embedded block with `wiki-pack sign-pack`. *(As built: `sign-pack` refuses `FWPACK02`; v2 packs are signed during conversion with `wiki-pack convert-v2 --sign`. See Implementation status.)* Publishing a catalog or a GitHub release still needs the owner's say-so.

### 6. Removed when this lands

- `shared_media.rs` (both layouts, the migration and the collector) and the `.collection-owed` mark;
- `SharedMediaMigration` in the Android app;
- per-snapshot `manifest.json`, `media/index.json`, `catalog.sqlite` and `search.sqlite`;
- the per-pack search fan-out;
- path-keyed `pack_stamp`;
- the active pack;
- the unused `media_*` subsystem;
- `FWPACK01` install support (open decision 1).

## Alternatives considered

- **Option A, each pack keeps its own images in one file.** Simple, but +40% image space on the phone (about 5.4 GB at 316 packs). Rejected by the owner.
- **A library-wide image store compacted on the phone** (append-only segments plus SQLite, with compaction on removal). It keeps images once, but every phone would have to compact, copying hundreds of MB on a FUSE card. With separate image volumes de-duplicated when they are built, the volumes already *are* the segments, and compaction happens once on the build machine.
- **Keep per-pack FTS and correct the ranking.** This needs global word statistics merged across about 540 indexes at query time and still runs 540 queries. One index is simpler and right.
- **Ship a prebuilt search index per pack.** That cannot be merged into a single index cheaply. The device builds the library index in the same single decode that checks each article. This is measured on the A54 (acceptance below); if it is too slow, the fallback is shipping each pack's tokenised term lists, not a SQLite file.
- **Much larger article packs only (option b).** The owner chose image volumes.

## Consequences

- Install work per pack becomes one read of its bytes, one decode of its articles, one fsync and one publishing transaction (rows are written in short batches before it). Nothing per image touches the file system.
- Startup opens one database. Listing packs reads one table. A library move copies a few hundred large files and keeps every verification record.
- Updates touch only the packs that changed, and superseded versions never shadow new ones.
- Packs from an SD card can be official and trusted, with no Internet.
- Every existing pack is rebuilt (converted) and re-installed. The A54's current library is replaced by the v2 library.
- A pack whose image volume is missing still reads, with placeholders for the missing images, and the pack list names the volume to install.

## Owner decisions (accepted 2026-12-11)

1. **Drop v1 instead of converting on the device (recommended).** The app is not released and every pack is being rebuilt anyway. Supporting both formats would keep the whole old store as debt. The A54 library would be removed after the v2 library is installed and checked, not before.
2. **Article pack size:** about 5,000 articles per pack, or one pack per subject when smaller (recommended), versus another size.
3. **Remove superseded versions automatically** once the new version is ready (recommended), versus asking each time.
4. **Sign the rebuilt series as official** with the pinned publisher key, so they import from a card as trusted. They would stay local until the owner approves a release.

## Validation (acceptance)

- **Unit and integration tests:**
  - single-pass install of article packs and volumes from a stream and from a file;
  - a kill at every write step followed by recovery: no partial pack visible, no leftover file;
  - one-byte damage in each region refused at install, and at read for a stored file;
  - a superseded version never served;
  - the same digest skipped and a different digest installed;
  - an official pack without a signature refused, and with one trusted from a file;
  - library-wide search ranking against fixed expectations;
  - the converter reproducing every v1 article and image byte for byte.
- **Scale test:** a library of 100,000 synthetic images and 500 packs. Lookups, listing and start time must not grow with pack count beyond index depth.
- **On the A54, with the full core-science library:**
  - install time per article pack and per volume;
  - time to the first searchable start;
  - search, article-open and image latency;
  - pack-list time;
  - a library move between internal storage and the card.

  The owner sets budgets from these numbers, recorded in ARCH-001.
