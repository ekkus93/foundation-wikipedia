# ADR 0014 — An install merges the search index in bounded steps

**Status:** Accepted, implemented on 2026-12-24.  
**Date:** 2026-12-24  
**Requirements:** R-021 (REM-021.6)  
**Amends:** [ADR 0013](0013-library-ingest-path-and-schema-8.md) §2: nothing merges until a batch ends. The final merge, the FTS5 options and the index format are unchanged.

## Context

FTS5 merges a whole level inside the insert that fills it, once the level holds 16 segments (`crisismerge`), and then the next level if that filled it. With `automerge=0` and merging left to the end of a batch, the 49th pack of a batch rewrote about a gigabyte inside one article batch and held the database for 41 s on a fast host ([measurements](../REM_021_6_FULL_LIBRARY_HOST_MEASUREMENTS_2026-12-24.md)). The cost grows with the batch.

## Decision

The store, not the app, merges during an install: before the first article batch and after each one, it runs steps of FTS5's `merge` command (500 pages, each its own transaction, the database released between steps) with `usermerge=10`, at most four steps at a time, and more only while a level holds 14 segments. `automerge` stays 0 and `crisismerge` stays 16. The merge after a batch is unchanged and still joins everything.

Levels above 0 therefore stay below 16, so no insert cascades. Level 0 can still reach 16 inside a transaction, and FTS5 then merges those segments, which costs about what the transaction wrote.

## Rejected

- **Raising `crisismerge`:** only moves the cascade further out, makes it larger when it comes, and is stored in the index.
- **`automerge` on:** the same work, inside the insert's transaction, where it cannot be bounded or released.
- **Draining every due merge after each batch:** one install would pay for a whole large level.
- **Merging every K packs from the app:** an app that dies mid-batch, or does not call, leaves the index where the next install cascades.

## Consequences

- Installs write a little more and flush more often; the numbers are in the [evidence](../REM_021_6_BOUNDED_BATCH_MERGE_2026-12-24.md).
- An index left one segment short of a cascade, by an older build or a killed process, is merged in steps by the next install.
- A large level is merged over several packs; a merge left half done is finished by later steps or the final merge.
