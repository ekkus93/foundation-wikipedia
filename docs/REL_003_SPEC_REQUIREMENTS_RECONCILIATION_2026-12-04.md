# REL-003 — every spec requirement against its evidence (2026-12-04)

REL-003 asks to "reconcile every SPEC MUST to implementation/test evidence and mark TODO only when true".

**What counts as a requirement:**
- The spec (`docs/WIKIPEDIA_AI_READER_SPEC.md`) has three capitalised **MUST**s.
- It states many more requirements in lower case ("must", "never", "required", "offline means").
- All 28 normative lines are reconciled here.

**How each is judged:**
- **Met:** the TODO sub-boxes that implement it are ticked on exact-head CI evidence (documents linked from the TODO). Parent boxes the owner has not ticked yet are named, because ticking them is the owner's.
- **Partly met:** some of it is qualified; the open part is named.
- **Open:** its implementing items are not qualified.

This document ticks nothing in the TODO except REL-003's own reconciliation box.

## The requirements

| Spec line | Requirement | Status | Evidence (TODO items) |
|---|---|---|---|
| 10 | A Wikipedia reader first: reading, navigation, search, bookmarks and offline content stay useful with AI off or unavailable | **Met** | DUI-001, MOB-002, UX-003, MOB-004, STATE-002; QA-003 reads, searches and navigates offline with no AI involved |
| 19 | An offline article includes its text, figures, images, diagrams, tables, maths, captions and attribution | **Met** | PACK-003 (ticked); SEC-002 (ticked); QA-003's matrix checks tables, MathML and served images on real articles; REL-002 read *Moon* with its image in airplane mode |
| 23 | Data and app updates are independent and never destroy the last working content | **Partly met** | Met: UPD-004 (an app update keeps the packs, verified on the A54) and UPD-002 (a failed update leaves the earlier version active). **Open: STORE-003**, crash and disk-full fault injection during activation (owner-held). |
| 37 | The Rust core MUST NOT depend on Tauri, React, Kotlin, Android, Swift or browser UI; GUI and CLI pack creation MUST share one library | **Met** | BOOT-001 rule (the library crates import no Tauri or Android API); PUI-005 (CLI and GUI engine parity, sub-boxes ticked); MOB-001 (UniFFI adapters only) |
| 60 | Stable versioned DTOs and coarse async calls; UIs never touch pack shards or bypass integrity policy | **Met** | MOD-003, MOB-001, STORE-001; installs and reads go through `OfflineLibrary` (QA-003) |
| 66 | Optional or deferred features must not become undocumented v0.1 blockers | **Met** | The deferred list is FUT-001 to FUT-007, outside v0.1 |
| 76 | Join official feeds by project, page ID and exact revision, never by title alone | **Met** | SRC-001, MOD-002; SRC-002's join sub-boxes are ticked (the parent waits for Enterprise access) |
| 86 | A paid subscription MUST NOT be required to build from authoritative Wikimedia data | **Met** | SRC-003, the qualified public-dump route. REL-001 built a pack in the packaged desktop app from a public dump file whose SHA-256 matched Wikimedia's `SHA256SUMS`. |
| 90 | The source manager lists completed snapshots with project, date, format and size; imports local files; resumes; respects rate limits; verifies upstream hashes; detects duplicates, deletions, moves, redirects and namespaces | **Partly met** | Met: SRC-001 and SRC-003 (completed-dump discovery, hash verification, resumable fetch, duplicate and deletion handling in the decoders); PUI-001 Source Data imports a local file and checks its SHA-256 (REL-001). **Open:** the desktop app does not list or download snapshots itself (the CLI and browser do, and the screen says so); SRC-005's fixture suite for duplicate, deleted, redirect and category-cycle cases (depends on SRC-002). |
| 92 | Imports go to staging; interruptions never change the active snapshot; provenance records real URLs and checksums | **Partly met** | Met: SRC-003 staging, PACK-001 and UPD-002 (atomic activation); QA-003's cut-off install leaves the active pack readable; the manifest provenance (PACK-001). **Open: STORE-003** fault injection. |
| 96 | Cache keys include page and revision; online and offline revisions are labelled; offline mode makes no hidden requests | **Met** | SRC-004; the readers label "live from Wikipedia" and "offline copy" (REL-002); QA-003 passed in a namespace with no network; SEC-003's traffic audit |
| 129 | Articles keep structure, references, infoboxes, maths and tables, with sanitised HTML; disambiguation pages are readable; redirects are separate records; text direction and Unicode preserved | **Met, with one deviation** | MOD-001, PACK-003, QA-003 (Mercury, Russian and Japanese articles, maths and tables). The model has separate redirect records, but **the dump pack builder stores a redirect as an alias of its target**, not as a record (found in QA-003). Readers resolve both the same way. Recorded for the owner. |
| 135 | Bookmarks use soft anchors; a citation never resolves to a different paragraph in another revision | **Met** | MOD-002, DUI-002, STATE-001 |
| 155 | Catalog entries and manifests carry the listed identity, hash, size, version and provenance fields | **Met** | STORE-001, PACK-001 |
| 161 | `.wpack`: streamed import on Android, hashes, a deterministic manifest, bounded resources, fidelity across platforms | **Met** | PACK-001, MOBPACK-002, TRUST-003's hostile-pack suite (sub-boxes ticked, owner-held); QA-003 ran on desktop and the A54 |
| 163 | Install verifies, stages and **atomically activates**; the store **deduplicates identical objects across packs and saves**; removing a pack releases its objects | **Partly met** | Met: verification, staging and atomic activation (PACK-001, UPD-002, MOBPACK-001); saved articles share images with each other (UX-004). **Open: STORE-002**, dedupe across pack boundaries and reference-counted cleanup (owner-held). |
| 168 | Custom packs: definitions kept apart from built packs, importable on Android, never labelled official because hashes match; rebuilt on desktop for a new snapshot | **Met** | PUI-002, MOBPACK-002, TRUST-002, UPD-003; REL-001 built, exported and reinstalled a pack ("Custom — integrity verified"); the A54 shows the same label (REL-002) |
| 177 | SHOULD start with Mathematics, Physics and Computer Science; a definition survives a rebuild | **Met** | PACK-005 (sub-boxes ticked); UPD-003 (rebuild keeps the definition) |
| 181 | Offline-ready: every essential visual is local; HTML, CSS, fonts and maths resolve offline | **Met** | PACK-003; QA-003 checks that no page source leaves the local image base |
| 183 | Audio and video stream only on demand, after user action, under the cellular/Wi-Fi rule, with a meaningful offline preview | **Met** | MOBPACK-003 (sub-boxes ticked); REL-002 on the release build: refused on mobile data under "Wi-Fi only", notice first, then streamed on Wi-Fi |
| 189 | Familiar Wikipedia presentation; app chrome in M3 Expressive; internal links in-app; external links by policy; search online and local | **Met** | DUI-001, MOB-002, UX-001, QA-001 (layout sub-box ticked) |
| 207 | Article status (pack-owned, saved, cached, online-only); saving takes all media; removing a save never removes pack objects | **Met** | UX-004 (sub-boxes ticked, owner-held) |
| 239 | Locality classified (device, localhost, LAN, cloud); no fallback without consent; destination clear | **Met, with one inconsistency** | AI-002, AI-004, SEC-003; every request review names the destination (REL-001, REL-002). **Inconsistency (REL-001):** desktop Settings says Work offline disables localhost and LAN connections, yet a chat question still went to the localhost server. One of the two must change (owner decision). |
| 241 | A downloaded (not bundled) compact model; inference OOM fails safely | **Met** | LOCAL-001, LOCAL-002; LOCAL-003 (sub-boxes ticked, owner-held); REL-002 downloaded and ran the 0.8B model on the release build |
| 247 | No mandatory vector database; the model must not invent links or cite blocks it never received | **Met** | RAG-001, RAG-004; RAG-002 validates citations against the passages sent (sub-boxes ticked; the parent waits for device evidence, owner-held). **Open: RAG-003**'s measured evaluation (needs review). |
| 274 | Official and custom packs share the format; hosting and publisher-key infrastructure must be evaluated | **Open** | TRUST-001 (signing and pinned key, ticked); MOBPACK-001 and UPD-002 (catalog and update paths). **UPD-001** (hosting, keys, release pipeline) is open for the owner's decisions. |
| 290 | Revision, source and contributor attribution; per-media credits; export keeps attribution; no endorsement implied | **Met** | SEC-002 (ticked) |
| 300 | Open evaluations are not claimed decided | **Met** | Owner decisions are recorded as such (UPD-001, TRUST-003, PACK-002, LOCAL-003 and the release choices of REL-001 and REL-002) |

## What stands between this and v0.1

**Requirements not yet met:**
- STORE-002: dedupe across packs and its cleanup.
- STORE-003: fault injection.
- UPD-001: publisher hosting and keys, then a published release.
- SRC-005: needs SRC-002's Enterprise access.
- RAG-003: the measured evaluation.

**Owner checks:**
- AI-003 (hosted providers, the owner's live test).
- MOB-003 and QA-001 (TalkBack and Orca).
- Ticking the parent boxes whose sub-boxes are all qualified.

**Owner decisions recorded by this reconciliation:**
- Redirects stored as aliases by the builder (line 129).
- Work offline and localhost chat (line 239).
- The out-of-date "still in development" text on the desktop start page (REL-001).

No other v0.1 blocker was found.
