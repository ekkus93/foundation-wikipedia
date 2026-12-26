# Architecture decision records

Each ADR documents a decision, its alternatives, consequences, validation evidence, and related requirements. Proposed choices must not be recorded as implemented. An accepted ADR is not rewritten: later changes are dated "Amendment" or "Implementation status" notes inside it.

## Where things stand (2026-12-18)

| ADR | Topic | Current state |
| --- | --- | --- |
| 0001 (shared boundary) | Shared Rust core, thin adapters | Bridge built (MOB-001); note added |
| 0001 (canonical record codec) | Article record encoding | Accepted, in use |
| 0004, 0005 (both) | Enterprise normalization, public-dump fallback/import | Partial or provisional, as their own status lines say |
| 0006 | SQLite FTS5 search | Engine in use; per-pack index superseded by ADR 0012 |
| 0007 | `.wpack` framing | `FWPACK01` superseded for installs by `FWPACK02` (ADR 0012) |
| 0008 | Publisher signatures | Key and policy in use; detached file superseded for v2 |
| 0009 | Pack hosting and catalog | Hosting unchanged; catalog format now v2 |
| 0010 | Semantic/hybrid retrieval | Accepted, in use |
| 0011 | On-device chat model | Accepted, in use |
| 0012 | Library database, image volumes, `FWPACK02` | Built; see its implementation-status note for differences and open items |
| 0013 | Library ingest path and schema 8 | Built 2026-12-24; search index location and the write budget remain owner decisions |
| 0014 | Bounded index merging during a batch of installs | Built 2026-12-24; amends 0013 §2; not measured on the phone |
| 0015 | Read connections beside the one writer | Built 2026-12-26; amends 0012 §2 and 0013 §2; not measured on a device |
