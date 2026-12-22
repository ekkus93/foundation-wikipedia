# REM-008.1 — Saved-article store, ownership and migration design (2026-12-18)

**Remediation ID / finding / original task IDs:** REM-008 / R-008 / STORE-002, UX-004, UPD-004, ARCH-001. Requirement [R-008](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-008). Depends on REM-001 (qualified).

**Status:** design recorded; implementation follows in REM-008.2–.3. This document changes no code.

## Owner decision (2026-12-18)

The owner chose to keep **everything saved inside the library**, not to split it as ADR 0012 §4 and R-008 worded it (records in the app-private user-state database, image bytes in the library). This covers saved records, article frames and images. It is recorded as an amendment to ADR 0012 §4.

Reasons:
- One SQLite transaction covers packs and saves, so ownership and reclamation never span two databases and need no cross-database crash reconciliation.
- Saves move with the library (internal storage ↔ card).
- The migration happens in place on the same filesystem, by renames, with no extra space.

Bookmarks, reading positions, history and chats stay in user state as now. They are keyed by article and revision, which the migration preserves.

## Where things are today

| What | Where | Problem |
| --- | --- | --- |
| Saved article | `<library>/saved/<project>.<page_id>/` with `article.rec` (one record frame), `saved.json` (revision, title, time, frame SHA-256, sizes) and `media/index.json` | Listing reads every folder |
| Saved image bytes | `<data>/shared-images/<aa>/<sha256>` (the v1 shared image directory, de-duplicated with old v1 packs); older libraries used a flat `<data>/media/` or the save's own `media/` folder | Outside the v2 index |
| Image lookup (`OfflineLibrary::read_image`) | v2 volumes, then **every saved folder's index** | A library-wide scan on every image miss (ADR 0012 "Leftovers") |
| Saved title search | Lists every saved folder | A scan on every search |
| Reclamation | `shared_media` leases plus an "owed collection" sweep of `media/` | A directory sweep, built for v1 packs that are no longer readable |

## Design

### Layout

- **Index:** new tables in `library.sqlite` (schema 5).
- **Bytes:** a content-addressed directory `<library>/saved-objects/<aa>/<sha256>`, holding both article frames and images. Every read re-hashes the bytes, as today. The ADR's "small user image file" is replaced by this directory:
  - bytes are reclaimed one file at a time, with no compaction of a shared file;
  - existing verified files can be moved in by rename;
  - it is the same verified-file layout the v1 store already uses.

```sql
CREATE TABLE saved (
  project TEXT NOT NULL, page_id INTEGER NOT NULL,
  revision_id INTEGER NOT NULL, title TEXT NOT NULL,
  saved_at INTEGER NOT NULL,            -- seconds since the epoch, preserved
  record_sha256 BLOB NOT NULL, record_bytes INTEGER NOT NULL,
  PRIMARY KEY (project, page_id));      -- one saved revision per article, as today
CREATE TABLE saved_objects (            -- bytes the saves own, stored once
  sha256 BLOB PRIMARY KEY, mime TEXT,   -- NULL mime: an article frame
  bytes INTEGER NOT NULL);
CREATE TABLE saved_images (             -- which save lists which image
  project TEXT NOT NULL, page_id INTEGER NOT NULL, sha256 BLOB NOT NULL,
  PRIMARY KEY (project, page_id, sha256),
  FOREIGN KEY (project, page_id) REFERENCES saved ON DELETE CASCADE);
CREATE INDEX saved_images_by_sha ON saved_images(sha256);
CREATE TABLE saved_files (              -- files written or released but not settled
  sha256 BLOB PRIMARY KEY,
  state TEXT NOT NULL CHECK (state IN ('pending','reclaim')));
```

### Ownership

*2026-12-22, owner decision 18c ([record](OWNER_DECISIONS_2026-12-18.md)): this holds for saves made from an installed pack too. They copy their images when they are saved ([saving from packs](REM_014_SAVE_FROM_PACKS_2026-12-22.md)).*

| Owner | Kind | Reclaimed when |
| --- | --- | --- |
| Pack / image volume (v2) | the pack's own file, indexed in `images` | the pack is removed or superseded |
| **Explicit save** (the "pin") | `saved_objects` rows referenced by `saved.record_sha256` or `saved_images` | no save references the object |
| Online cache (`online_cache`) | temporary, keyed by revision | at any time; never owns library bytes |

- **Saves always own their bytes.** A save never depends on an image volume staying installed. Removing, superseding or losing a pack or volume therefore cannot damage a save, and the R-008 step "materialise a protected copy before the volume goes" is never needed: the copy exists from the moment of saving.
  - Saves share content with volumes in a different way: the save flow takes an image's bytes from a ready volume instead of downloading them, so saving an article whose images a pack has works offline.
  - Saves share with each other by content: an image two saves list is stored once.
  - Cost: an image that is both saved and in an installed volume is stored twice. Saving is mostly for articles no installed pack has, so this is small, and it buys independence from pack lifecycles (see the owner's offline-first rule).
- **Lookup is indexed.** `Library::image(sha)` checks ready volumes, then `saved_objects`. `Library::saved_article(key)` and the saved part of search are single indexed queries (`LIMIT` bounded). No path walks saved folders.
- **Reading order is unchanged:** an installed pack's copy of an article wins over the saved copy (with the pack's licence); otherwise the saved copy opens under CC BY-SA 4.0.

### Writes, crashes and reclamation, with no scans

- **Save:**
  1. Under the library writer lock, record each new object `pending` and commit.
  2. Write and sync each file into `saved-objects/`.
  3. In one transaction: insert `saved_objects`, the `saved` row (replacing an older revision) and `saved_images`; mark objects no save references any more as `reclaim`; delete the `pending` rows.
  4. Delete the `reclaim` files and their rows.
- **Remove a save:**
  1. In one transaction: delete the row (its `saved_images` cascade), delete now-unreferenced `saved_objects` and mark them `reclaim`.
  2. Delete those files, then the rows.
- **Open:** settle `saved_files`, a bounded list of what a crash interrupted:
  - a `pending` object that is not in `saved_objects` has its file deleted;
  - a `reclaim` object that something references again is kept, and the rest are deleted.

### Migration (in place, bounded, restartable, dual-reading)

The old layout is recognised by `saved/<project>.<page_id>/saved.json`. Migration runs in batches (default 64 articles), each under the writer lock. For each article:

1. Read `saved.json`. Re-hash the frame and check its identity (page and revision). Check that each listed image is present at its old place, or already moved, with the size the old index records. Images are not re-hashed here: nothing is deleted that is not stored, and every read re-hashes, as before. Old saves that fail verification are not migrated and not deleted: they stay in the old layout, are reported as damaged, and stay removable.
2. **One transaction:** insert `saved`, `saved_objects` and `saved_images` with the original revision, title, `saved_at` and frame bytes. The frame bytes carry the article's credits and media notices unchanged, and user-state anchors are keyed by article and revision, so all of these survive. Commit.
3. Rename each file into `saved-objects/`: the frame from `saved/<key>/article.rec`, each image from wherever it is (the save's own copy, `shared-images/` or the flat `media/`). If another save already moved the same image, the old copy is deleted instead. This is a same-filesystem rename, so it needs no space and cannot be half-done. Sync the directories.
4. Remove the old folder. An image another unmoved save also lists is found through the library's index first, so moving it is safe.

**Dual reading.** Until the old layout is empty, reading an indexed object looks in `saved-objects/<sha>` and then at its old path. A crash between steps 2 and 3 therefore leaves every save readable, and a rerun finishes the renames idempotently. Old saves not yet migrated are read through the existing `saved_articles` reader. The new index is consulted first, so an object another save already migrated is found there.

**Failure handling:**
- Disk full: renames need no space, and the database growth is a few rows per article.
- Card removal or I/O error: the batch transaction rolls back or the rename does not happen. Both are covered by dual reading and rerun.
- Cancel: stops between batches.

`OfflineLibrary` runs the migration when the library opens, with a 5-second budget, so both apps get it without new UI. Anything left moves on a later open and stays readable meanwhile. It loses nothing, so no prompt is needed.

### Library moves and reopen

`saved-objects/` and the index live under the library root, with relative paths, so a library move copies and verifies them with everything else. A move during migration copies both layouts, and dual reading still applies.

### Retirement (REM-008.5), after migration is qualified

Inventory callers, then retire:
- the old per-folder writer and the per-miss scans in `OfflineLibrary`;
- `shared_media`'s owed-collection sweep, once only migration reads `media/`;
- the unused v1 media subsystem (`media_objects`, `media_ownership`, `media_gc`, `media_install`, `media_manifest_install`; about 8,000 lines per ADR 0012);
- the remaining per-pack catalog/stamp/active-pack paths.

The old-layout reader stays as the migration source. The legacy conversion utilities (`wiki-pack convert-v2`) stay.

## Qualification plan (REM-008.4)

- Mixed old/new library: some saves migrated, some not. All read identically: frame digest, images, credits, `saved_at`, and user-state anchors.
- A kill at each migration step (after commit, mid-renames, before folder removal), then reopen and rerun.
- Disk full during migration and during a save; an unreadable or removed storage during a batch.
- Overlapping removals in both orders: a save and a pack holding the same image; two saves sharing an image. In each case the survivor's bytes stay readable and the last owner's removal reclaims them.
- After migration: a library move, then reopen offline.
- Indexed lookup at scale: image miss and saved-title search with 10,000 saves, measured, with no directory walk (checked by query plan).
