# Foundation Library — Review Remediation Specification

**Status:** Planned remediation; implementation and qualification outstanding  
**Created:** 2026-12-14  
**Review baseline:** `fbe2f4670ccafc1361d4101891f0795508062aa0`  
**Implementation plan:** [Remediation TODO](WIKIPEDIA_AI_READER_REMEDIATION_TODO.md)  
**Product authority:** [Product SPEC](WIKIPEDIA_AI_READER_SPEC.md), [canonical TODO](WIKIPEDIA_AI_READER_TODO.md), and dated accepted owner decisions

This specification addresses the six reproduced defects and the broader implementation, maintenance and qualification gaps identified by the 2026-12-14 review. It makes the review actionable without relying on temporary review files. Its companion checklist tracks this remediation effort; the existing canonical TODO remains the project-wide checklist. Corresponding canonical items are reconciled deliberately when remediation evidence is committed.

Creating these documents implements no fix and qualifies no existing task. MUST means required for the relevant remediation item; a requirement involving unavailable credentials, hardware or human judgment remains open until its evidence exists. A qualification gap is distinct from a demonstrated defect.

**Baseline and boundaries**

The review inventoried 249 checkboxes and 73 standalone acceptance criteria, plus 21 current narrative/operating requirements. Of those 343 entries, 135 were Partial, Incorrect, Unverified or Not implemented; the companion TODO maps every one to remediation work. The remaining entries retain their original review scope, including explicitly deferred capabilities.

At the reviewed SHA, formatting, strict Clippy, 1,700 Rust tests, 672 Python tests, frontend checks and fixture provenance passed under the documented environment. Exact-head Rust, Platform shells and Android FFI CI also passed. Those results missed the six defects below and are historical baseline evidence, not qualification of a future fix. Baseline CI: [Rust 49304528895](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49304528895), [Platform shells 49304528915](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49304528915), [Android FFI 49304528793](https://github.com/ekkus93/foundation-wikipedia/actions/runs/49304528793).

Accepted [ADR 0012](adr/0012-library-store-and-pack-format-v2.md) governs the current library: `FWPACK02`, whole article packs and image volumes, one library database/FTS index, embedded signatures, retirement of v1 installation, and automatic removal of authorized superseded versions after successful publication. Dropping v1 installation is intentional. Compatibility between today's builder and today's importer is still required.

Later owner decisions permit explicit notices for certain unlicensed, unverifiable, oversized or unrenderable images. They MUST be recorded accurately instead of being mistaken for complete visual fidelity. [ADR 0010](adr/0010-semantic-hybrid-retrieval.md) keeps article embeddings derived; [ADR 0011](adr/0011-on-device-chat-model.md) retains the accepted local-model choice and owner-deferred battery measurement. Existing iOS, delta transport, full-Wikipedia vector search, offline A/V, sync and interactive offline-map deferrals remain outside this remediation.

**Finding register**

Locations refer to the baseline implementation; symbols are more durable than line numbers.

| Finding | Priority | Trigger and observed result | Baseline implementation |
| --- | --- | --- | --- |
| F01 | P1 | Save an article with an image, then remove old packs. Saved-image reads fail because cleanup removes its only shared bytes. A saved-only library is also misidentified as containing old packs. | [`OfflineLibrary::remove_legacy_packs`, `LEGACY_ENTRIES`](../crates/wiki-ffi/src/android.rs), [`save_article`](../crates/wiki-store/src/saved_articles.rs), [`shared_media`](../crates/wiki-store/src/shared_media.rs) |
| F02 | P1 | Build a valid pack normally, then inspect/install it in either current app. Builder emits `FWPACK01`; current importer returns `UnsupportedFormat { newer: false }`. | [`build_pack_with`](../crates/wiki-pack-builder/src/pack_build.rs), [`write_dump_pack`](../crates/wiki-pack-builder/src/public_dump_pack.rs), [`BuildJob::artifact`](../crates/wiki-pack-builder/src/build_job.rs), [`builder_job_pack`](../desktop/src-tauri/src/pack_builder.rs) |
| F03 | P1 | Install a signed pack, reopen with its key revoked. Persisted publisher still produces Verified publisher. | [`trust_of`, `library_pack`](../crates/wiki-ffi/src/android.rs), [`Library::packs_where`, `verify_files`](../crates/wiki-store/src/library.rs) |
| F04 | P1 | Import an unsigned custom pack with an official pack's lineage and higher version. Official file/row is deleted. Arbitrarily high custom versions can also block official installation. | [`Library::install_blocker`, `install_into`, `recover`](../crates/wiki-store/src/library.rs) |
| F05 | P2 | Remove an installed file, reopen, then import the intact original. Its missing inventory row causes AlreadyInstalled; folder import skips it. | [`Library::recover`, `install_blocker`, `is_installed`](../crates/wiki-store/src/library.rs), [`PackFolderImport`](../android/app/src/main/java/org/foundationlibrary/reader/PackFolderImport.kt) |
| F06 | P2 | Lose only `article_fts` while pack/article rows remain. Reopen creates an empty index; searches return nothing although article reads work. No v2 rebuild API repairs it. | [`Library::create_schema`, `search`](../crates/wiki-store/src/library.rs); older [`OfflineSearchIndex`](../crates/wiki-store/src/search_index.rs) rebuilds target a different store |

All six were reproduced through public production APIs with local synthetic data and throwaway keys. F06 used SQLite table deletion as controlled index-loss injection; it does not assert that a real storage fault executes SQL. The regression requirements below preserve these distinctions.

<a id="r-001"></a>

**R-001 — Preserve saved content during legacy cleanup (F01)**

Cleanup MUST distinguish retired pack ownership from current saved-article ownership. It MUST preserve saved text, revision, attribution, indexes and every saved-owned image, including images shared with an old pack. A library containing only current saves MUST NOT advertise those saves or their working directories as removable old packs.

An immediate protective fix MUST work before the larger saved-store migration is finished. It may retain required legacy objects or refuse destructive cleanup with an actionable explanation until ownership is established. Cleanup MUST coordinate with saves, removals and migration so a concurrent save cannot lose its image after an earlier ownership scan. Unreadable ownership metadata MUST prevent deletion of objects whose ownership is uncertain.

Acceptance: real public cleanup calls preserve readable image bytes before/after restart in saved-only, old-pack-only, mixed and shared-image libraries. Interrupted/retried cleanup preserves saves; reclaimable old data is eventually removed. Include active save/cleanup races and corrupt ownership records.

<a id="r-002"></a>

**R-002 — Produce artifacts supported by current apps (F02)**

The normal desktop GUI and CLI build service MUST finish with a supported v2 artifact set: article pack(s), required image volumes, and sufficient dependency metadata for review, export, installation and later rebuild. Any conversion needed internally MUST be part of the shared production service. Requiring an extra terminal conversion after the GUI says the build succeeded does not satisfy this requirement.

Job success and installability MUST describe the same verified artifact set. Resume, restart, inspection, byte estimates and export MUST account for all outputs and keep reusable definitions separate. Export MUST provide the dependencies through a supported user flow, such as a selected output folder and the existing folder importer; a single article file with undisclosed missing volumes is insufficient. A partial set MUST NOT appear complete or installable.

Inspection, verification and signing tools MUST understand the generated v2 outputs. Legacy reading needed for conversion remains explicit and separate from app install support. Custom output remains custom; a build does not gain publisher trust without the existing signing policy.

Acceptance: a normal Workspace/BuildJob GUI-equivalent build and a CLI build, using the same pinned source/definition, produce equivalent supported objects. Their actual completion/export outputs install through the public app API, search, render all expected assets offline, and survive restart. The test MUST NOT insert a conversion step absent from production. Exercise images, multiple outputs, cancellation and corrupt/missing dependencies.

<a id="r-003"></a>

**R-003 — Reevaluate installed trust under current keys (F03)**

Installed trust MUST be derived from authenticated manifest/header information and the current pinned-key policy, including publisher identity, signatures, revocation, key removal and validity windows. A persisted nonempty publisher is not sufficient. A cached decision MUST be bound to the authenticated pack identity and key-policy version and invalidated when either changes.

All library cards, details, import/update reviews and validation results MUST carry the resulting trust status. A formerly official pack that fails current verification MUST show Verification failed, never Verified publisher or a silent downgrade to Custom. Full-file verification MUST evaluate origin/signatures as well as object integrity. Data MUST be preserved for inspection/recovery; this fix does not authorize deletion of revoked packs. Reading behavior for retained failed-trust content MUST follow a documented policy and retain all reader sanitation boundaries. Failed-trust content cannot authorize automatic official replacement.

Acceptance: install with a throwaway key, reopen/list/validate after revocation, unpinning, expiry-policy change and publisher mismatch; all surfaces agree. Valid key rotation and multiple-signature cases continue to work. Changed header/signature bytes cannot retain a stale verified decision.

<a id="r-004"></a>

**R-004 — Restrict replacement authority (F04)**

Automatic supersession MUST operate within an authenticated replacement family, including project, pack kind, publisher/trust domain and lineage as applicable. An unsigned custom lineage string MUST NOT delete, shadow as an official update, or version-block an official family. Different publishers cannot replace each other's data. Image-volume dependency resolution and removal protection MUST respect the same identity rules.

Custom definition IDs and version numbers are also untrusted declarations. They MUST NOT alone authorize destructive replacement of another custom installation. A custom replacement needs an explicit review binding the incoming digest to the exact installed data being replaced, or an equivalent locally established authority. Ordinary import consent, especially one folder confirmation, does not grant arbitrary replacement authority. Legitimate official key rotation retains stable publisher authority.

Preflight, uniqueness constraints/migrations, publish, recovery, update selection and removal MUST enforce one policy. Existing ambiguous records MUST be migrated conservatively without deleting either family's content. Genuine authorized newer versions may still retire old versions after successful durable publication, as accepted in ADR 0012.

Acceptance: official/custom in both directions, two publishers, two custom definitions claiming one ID, project/kind collisions, excessive versions, key rotation, folder import and crash recovery cannot cross replacement boundaries. Approved same-family updates still succeed and select the intended article/image copies.

<a id="r-005"></a>

**R-005 — Restore missing or explicitly repaired packs (F05)**

Inventory MUST distinguish usable installed content from missing, staging and damaged content. Same-digest import of missing content MUST be eligible for fully verified restoration. Header-only folder preflight MUST not skip data requiring restoration. Missing rows must not incorrectly block a legitimate recovery because of a maximum-version query.

Restoration MUST preserve inventory identity and dependency ownership, atomically repair relevant article/title/image/search rows, and never expose partial content. Failed, canceled or corrupt restoration leaves the previous usable library and the missing-state diagnostic intact. A usable authorized newer version still obeys rollback/replacement policy; restoring a missing older copy must not silently make it current. Damaged-file repair MUST verify replacement bytes rather than trust the existing filename.

Acceptance: restore an article pack and an image volume still required by installed articles through stream, file, folder and official-download paths. Repeat import is idempotent. Wrong signatures, quota failure, truncation and restart preserve other packs and ownership.

<a id="r-006"></a>

**R-006 — Repair derived v2 search locally (F06)**

The current library MUST detect missing, incompatible, incomplete or corrupt derived FTS state and expose an actionable state instead of silently presenting an empty recreated table as a complete index. Validation MUST bind index/schema generation and winning article/revision membership to current installed content. Initialization MUST distinguish a genuinely empty library from one with lost search data.

A shared service, callable by desktop/Android repair controls and diagnostics, MUST rebuild from hash-verified current pack frames without network access. A contentless FTS table cannot be reconstructed from its own empty columns; use canonical articles. Reconstruction MUST reproduce title/redirect/Unicode tokenization and highest-revision/winning-copy rules, with bounded memory, progress and cancellation. Publish the complete rebuilt generation atomically; interruption leaves a valid old index or an explicit recoverable unavailable-search state. Canonical content and personal state MUST remain usable and unchanged. Reject corrupt canonical frames rather than silently certifying partial coverage.

Acceptance: missing table, stale row references, incompatible tokenization/schema, incomplete coverage and FTS corruption have tested repair outcomes. Overlapping packs, deletion/replacement, CJK and redirects return the same expected results before loss and after repair. Cancel, disk-full and process interruption do not destroy canonical data or falsely report success.

<a id="r-007"></a>

**R-007 — Qualify converter and rebuild versioning (review follow-up)**

The review observed `version: 1` in converter manifests. Its effect across source generations needs a focused reproduction before choosing the correction; it is a static follow-up, not a seventh reproduced defect.

The supported rebuild/conversion service MUST maintain stable partition/family identity and monotonically increasing versions when published family content changes. An unchanged retry MUST not consume a new version or change the artifact digest merely because it ran again. Registry state and outputs MUST be consistent after interruption and resumed publication. Reusing an image from an earlier volume MUST retain a resolvable dependency. A changed snapshot cannot be stranded as a different digest with the same conflicting family/version.

Acceptance: two real or representative pinned source generations are built/converted, exported and installed as an authorized update. Test unchanged retries, changed articles/images, registry reopen, failed publication, custom replacement review and official rotation. Preserve byte-equivalent canonical records/images and attribution when converting v1; no re-download is required solely for format conversion.

<a id="r-008"></a>

**R-008 — Finish saved-article migration and storage ownership**

Complete ADR 0012's remaining saved-article migration with an explicit schema/storage design: saved records in mutable user state and saved-image bytes in an indexed user-image store integrated with library lookup/ownership. Preserve saved revision, time, attribution, readable bytes and personal anchors. During transition, both old and new save layouts MUST be readable until each migration is verified and durable.

Image reuse across packs and saves MUST have explicit ownership semantics. Removing a pack/volume MUST preserve any saved-owned bytes, materializing a protected saved copy first if needed. Removing a save must not damage packs or other saves. Cache, explicit-save/pin and pack ownership remain distinguishable; reclamation occurs only after no live owner needs the bytes. Migration MUST be restartable, bounded and safe under disk-full/card removal. Delete old data only after new records/bytes have been verified and committed.

After migration, retire unused media subsystems, per-article folder scans and obsolete per-pack catalog/search/stamp/active-pack paths according to a caller inventory. Preserve legacy conversion utilities where still required. Removing tests or code is justified by a supported replacement path, not by hiding a failing case.

Acceptance: migrate a mixed old/new library, kill/retry it, move it, reopen it offline and remove overlapping packs/saves in both orders. Digests, credits and user state match; required bytes remain readable. Demonstrate indexed lookup and bounded reclamation rather than a library-wide file scan on each image miss.

<a id="r-009"></a>

**R-009 — Qualify current lifecycle failures and storage moves**

Fault qualification MUST exercise the v2 Library used by both apps. Retired ActiveSnapshotStore/pack-install harnesses are historical coverage, not proof of current publish/recovery behavior. Inject process death at durable-write boundaries in install, authorized update, missing-file restoration, saved migration, cleanup and search repair. Include ENOSPC, short writes, failed sync/rename/commit, corrupt bytes and unavailable/remounted storage.

After recovery, no staging data is visible; unrelated working content and committed personal state remain intact; pending cleanup/import work is either safely resumed or explicitly offered. Recovery MUST not repeat an unauthorized replacement. Test nonseekable document-provider interruptions and WorkManager restart with persisted folder grants, including the real process-kill scenario behind ARCH-001. A temporarily unreadable folder/card must not be misreported as an empty completed import.

Library moves MUST close coordinated handles, verify the full copied library, switch location durably, reopen current holders and keep the original until safe completion. Interrupted moves are recoverable before/after the switch. Qualify internal and exFAT/FUSE card behavior. Process-death tests and ordinary fsync injection MUST be labeled separately from actual power-loss/storage-fault evidence; satisfy any retained power-loss criterion with its own evidence or an explicit accepted scope decision.

Acceptance: repeatable fault matrix records each boundary, expected state, observed recovery and orphan ownership. Run on appropriate desktop platforms and Android emulator/device. Current-format hostile-input tests retain path, quota, MIME, reader and signature defenses.

<a id="r-010"></a>

**R-010 — Make tests follow the supported product path**

Integration tests MUST obtain actual production build/job/export artifacts and feed them into the shared public importer, with the same dependency handling the apps expose. Conversion inside a test is valid only when testing conversion itself or when the same production entrypoint performs it. Keep a clear distinction between current-path, legacy-conversion and historical primitive tests.

The offline matrix MUST cover short/long/science/math/media/table/redirect/disambiguation and representative non-English articles, exact revisions, overlapping packs, saved content, corrupt input, unsupported format, interruption and missing network. Include expected visuals, citations, ownership and attribution, not just successful article text lookup. Each first-party fixture added under `fixtures/` needs its provenance sidecar; synthetic unit tests need no external services or model download. Existing model-backed integration/quality gates must explicitly declare pinned prerequisites and remain separate from network-free synthetic unit acceptance.

Acceptance: the F02 production-path regression fails on the baseline and passes only after real integration is fixed. All six regressions run in CI. Desktop/Android contract tests cover current DTOs and workflows; intentional failure is observable. Evidence records the exact artifact/source SHA and does not substitute an old green workflow for current acceptance.

<a id="r-011"></a>

**R-011 — Close source provenance and fixture evidence gaps**

Preserve the usable authoritative public-dump path without making paid Enterprise access mandatory. Qualify independently obtained official generation metadata, exact member checksums, completeness where claimed, and exact project/page/revision joins for each supported adapter. Caller-consistent DTOs, synthetic receipts and diagnostic JSONL alone MUST NOT be described as independent publication authentication.

The fixture/regression suite MUST cover duplicate/deleted/recreated pages, redirect/title collisions, category cycles/admin fan-out, schema drift, invalid dates/timestamps, LF-only diagnostics, malformed/duplicate JSON keys, math, infoboxes, figures, tables/references and non-English content. Topic resolution MUST be deterministic for pinned source/definition hashes. Enterprise-specific real-source acceptance remains explicitly open if lawful access/evidence is unavailable; public-dump product acceptance can progress independently.

Acceptance: evidence identifies actual source URLs/generation/revisions/checksums and diagnostic drift behavior. Authenticated real-source tests and deterministic offline fixture tests are labeled separately. Unsupported or incomplete joins fail before publishing a purported complete snapshot; upstream outages do not mutate active content.

<a id="r-012"></a>

**R-012 — Complete desktop source discovery and acquisition**

Source Data MUST enumerate actually completed official snapshots and show project, generation, format, exact size and verification state. Users MUST be able to import a local verified source or start a resumable verified download from the desktop, using the shared acquisition service. Mirror/local transport cannot change authority. Expose cancel/resume/error diagnostics and staging status; do not invent filenames or sizes.

Acceptance: a clean desktop user discovers a completed source, starts/intercepts/resumes it, verifies it and selects it in Pack Builder without terminal/browser metadata assembly. Incomplete publication, checksum mismatch and offline/failure cases leave prior sources/content intact. Existing CLI acquisition semantics agree with the GUI.

<a id="r-013"></a>

**R-013 — Complete reproducible science builds and job policy**

Retain validated Mathematics, Physics and Computer Science definitions/rosters and finish the owner-selected expanded science series, including remaining chemistry and earth/space work. Record selections, exclusions, coverage/fan-out, definition hashes and stable page-ID manifests against pinned sources. Do not infer topical quality from deterministic output alone.

Qualify leaving out an individually unavailable/recreated/unrenderable article with a durable named notice when permitted by the accepted policy. A systemic source/authentication/integrity failure MUST still fail the build. Resolve the current cache policy explicitly: retry/resume retains verified downloads, while successful jobs offer/document safe cache reclamation without invalidating the artifact, registry or future dedup dependencies. Downloads, resumable article caches, estimates and reports must reflect the supported v2 artifact set.

Acceptance: repeat builds/restarts reproduce the intended selections and supported outputs. The specific recreated-page/empty-render cases from ARCH-001 have regressions and notices. Completed-job cache cleanup is measured, recoverable and preserves rebuild ability; partial jobs retain useful verified work.

<a id="r-014"></a>

**R-014 — Reconcile visual completeness, availability and credits**

Represent text availability, missing image-volume dependencies and authorized visual omissions separately from origin trust. An installed article with required absent volumes MUST not receive an unconditional claim that all its images work offline. Show named missing dependencies, placeholders and an install/repair action. Once dependencies arrive, status and rendering update without corrupting history or citations.

Preserve accepted omission categories with per-article/file reason and build/install/read notices. Reconcile those exceptions explicitly with PACK-003 and the governing spec wording; do not silently redefine every missing asset as optional. Unexpected mandatory-media failure remains an error. Essential MathML/SVG/CSS/font resources and detailed diagrams must render locally with legible zoom under the selected image policy.

Article and media provenance, creator/license/source/derivative credits MUST survive build, conversion, export, saved migration and offline read. A/V keeps local previews/metadata and streams only after user action and the established connectivity/disclosure policy. Validate actual redistribution/branding requirements in the existing release review.

Acceptance: current-format real science/math samples, omitted-image cases, absent volumes and shared saves display truthful states offline. Image/math/reference/credit inventories match the declared policy; no hidden resource request occurs. Attribution survives the exported/imported artifact set and cache/pack cleanup.

<a id="r-015"></a>

**R-015 — Finish AI quality, privacy and failure qualification**

Keep citation provenance separate from factual entailment. Complete the existing human review of sampled answers, publishing reproducible question/evidence/model/prompt/settings receipts and the permitted reviewed annotations/aggregate answer-support and citation-precision scores. Human judgments MUST not be fabricated or replaced with citation-ID checks. Set/confirm justified quality thresholds before declaring the quality gate passed; expose failed metrics and rerun after relevant changes.

Qualify the current exact pipeline for selected passages, multi-section/ambiguous/no-answer questions and local model behavior. Exercise missing/changed models, OOM/error containment, deadline/cancel and throttling while the reader stays usable. Preserve accepted battery deferral. Keep per-article vectors derived and rebuildable and ensure model-backed integration prerequisites are disclosed.

Use authorized live OpenAI/Anthropic requests and native OS secret-store roundtrips to close AI-003 evidence; keys remain masked/redacted and absent from logs/artifacts. Recheck exact consent preview, provider locality, local failure without hosted fallback and no hidden telemetry with current apps. Missing credentials or human marks leave only their dependent qualification open.

Acceptance: committed reproducible quality reports with real review provenance, explicit pass/fail thresholds, current provider/secret-store evidence without secrets, and reader-preserving failure/traffic tests. Streaming drafts and final citation links behave correctly after restart and Settings return.

<a id="r-016"></a>

**R-016 — Close interactive UI/accessibility and policy-copy gaps**

Observe the current related-article definition wizard, preview/link counts, artifact completion actions and settings controls in the running desktop app. Verify save/edit/reopen, warnings before downloads and retained article/tab/scroll/selection/chat state across Settings and navigation. Settings descriptions MUST match actual online reading, AI and A/V behavior and distinguish platform capabilities.

Qualify keyboard/focus restoration, labels, contrast, reduced motion, large text, responsive widths/themes and Android orientations/dynamic color/touch targets. Complete the owner-held live TalkBack listening check and remaining supported desktop assistive-technology interactions; automated naming checks do not replace listening. Existing owner-accepted reader limitations must remain explicit rather than being promoted to universal language/feature parity.

Acceptance: reproducible screenshots/steps and assistive-technology results for supported configurations on current candidate artifacts, including citation jump/highlight and offline images/zoom. Remaining issues are either fixed or recorded as explicit accepted limitations without falsely checking the affected acceptance criterion.

<a id="r-017"></a>

**R-017 — Measure and qualify the complete current library**

Retain the 500-pack/100,000-image synthetic scale probe as a regression and complete measurements on the A54/exFAT card using the actual full selected science library. Record pack/article/image counts, exact bytes, device/OS/storage/build mode and dataset/artifact digests. Measure per-pack/volume install, cold start to searchable, cold/warm p50/p95 search, article/image latency, pack listing, GC/migration, internal/card move, RAM, scrolling, disk/space, update/build time and inference/thermal behavior as applicable.

The earlier 40-pack A54 evidence (~49-minute install, 1.3–2.38-second searches) and small 10-article budgets MUST NOT qualify the full library by extrapolation. Profile the observed warm-search delay and remaining scale costs. Compare chosen journal/storage behavior on target storage where ADR 0012 leaves measurement pending. Include release APK and desktop application startup and appropriate ongoing device checks.

The owner sets/accepts budgets from measurements; no invented numeric release target is introduced here. Add practical CI regressions for code-controlled costs and keep synthetic/host limits distinct from phone acceptance. Acceptance requires measured budgets and successful repeatable runs at the declared supported scale; missing hardware measurements remain open.

<a id="r-018"></a>

**R-018 — Restore documentation and requirement traceability**

Update current-state documentation deliberately: product spec/canonical task claims, ADR 0012 status and supersession, development prerequisites, real CLI/build/reader behavior, v2 format/signing/catalog paths and Settings policy text. Keep dated evidence historical and add a concise current-state pointer; do not rewrite failed historical runs into successes. Resolve PACK-003 exceptions, STORE-004 rebuild claims, TRUST-001/002 trust claims and STATE-003 policy-copy gaps with exact evidence.

Record all reviewed normative spec requirements, not only capitalized MUSTs. Preserve the canonical checklist's identity and reconcile corresponding parent/child states only after their own criteria pass. A software fix can close its REM task without claiming unrelated Enterprise/device/release work is complete. Retired tests, compatibility paths and debt removals need explicit traceability to supported replacements.

Acceptance: current docs agree with supported code paths, accepted decisions and qualified behavior. All review findings and open questions have an owner task/evidence disposition. Historical unavailable artifacts are identified; durable manifests, digests, commands and essential results are committed instead of relying solely on expiring CI uploads or temporary files.

<a id="r-019"></a>

**R-019 — Qualify packages, official distribution and release custody**

Build self-contained supported desktop packages and the signed arm64 Android release artifact from an exact candidate SHA. Validate bundled assets, stable data paths, schema/version errors, existing compatible packs/saves/state, and recovery after an app update. Exercise fresh install/import/build/export/AI/Settings/back interactively on supported desktop OSes beyond launch-only evidence and run the current full acceptance on a real Android device.

Prepare a current-format authoritative official test pack/catalog, exact sizes/digests/signatures, complete volume dependency set, monotonic catalog sequence, resumable downloads and connectivity policy. Stage and test a bad/failed update without losing prior working content; authorized successful replacement follows ADR 0012. Verify trust after key-policy changes and after card transfer. Reconcile hosting/catalog documentation with embedded pack signatures.

Complete existing article/media/open-source licence and branding review, publisher-key custody/rotation/backup and APK-key backup requirements. Prepare release checksums and concrete release artifacts before any publication request. Production signing credentials, paid calls, device/destructive operations and publication follow existing authorization and owner-held gates; writing this plan grants none. [ADR 0009](adr/0009-official-pack-hosting.md) retains its explicit approval requirement for the first real public pack release. Local readiness can be qualified separately; publication/discovery acceptance remains open until approved publication and clean-client verification occur.

Acceptance: exact artifact receipts, OS/device steps, secure custody evidence without secrets, clean published-client verification when authorized, current binary/content update behavior and complete licence/attribution results. No unrelated pack rebuild/download is triggered solely by a compatible app update.

<a id="r-020"></a>

**R-020 — Requalify closure against the actual product**

Closure requires the six baseline reproductions to pass as committed regressions, current code paths to satisfy their acceptance criteria, broader follow-ups to have evidence or explicit still-open owner dependencies, and every coverage-map row to have a truthful disposition. No defect can be closed only by changing its checkbox, lowering a test to match broken behavior, adding test-only conversion, or citing the original green CI.

The final candidate journey is: discover/import an authoritative source on desktop → create/edit/rebuild a reproducible science definition → build/review/export a supported v2 artifact set → install on desktop and Android through ordinary app paths → search/read images/math/citations offline → retain saved content through cleanup/repair/move/update → get a genuine cited local answer when the model is installed → play A/V only on consented connected action → return from Settings to the same article/position. Separately validate official publisher trust, current revocation, authorized updates and failed-update preservation.

Run repository gates in CI order, applicable platform/negative/integration tests and scoped manual/device checks. Evidence names the exact code SHA, artifact/dataset digests, commands/results, CI URLs with matching head SHA, device/OS/storage and limits. A documentation-only evidence commit may cite the exact tested code SHA if its implementation bytes are unchanged, with that relationship recorded. Mark complete only after committed qualification; follow the canonical master/CI discipline and re-read ambiguous remote write state before retrying any mutation.

Acceptance: a committed current qualification/reconciliation report accounts for every remediation requirement and the remaining canonical v0.1 gates. All demonstrated defects are resolved; outstanding external/manual work is visible and does not masquerade as completed product acceptance.

<a id="r-021"></a>

**R-021 — Make pack install, update and removal efficient at full-library scale**

Found 2026-12-23/24 while updating the owner's A54 to the version 2 science packs: about 7 minutes a pack on average (2–4 minutes typical, with stalls of 14–23 minutes) for 64–76 MB article packs. Measured on a Linux host in a 6-pack library (150 MB database, `crates/wiki-store/examples/install_timing.rs` under `strace`): a fresh install of a 62 MB pack wrote 433 MB and synced 90 times; an update of a 64 MB pack wrote 622 MB and synced 100 times. The A54's `library.sqlite` is 1.78 GB with a 352 MB write-ahead log for 3.3 GB of article packs, on exFAT behind FUSE.

Causes read from `crates/wiki-store/src/library.rs` (measured where stated, otherwise to be confirmed by REM-021.1):
- every article is re-hashed, decoded, has its text extracted and is inserted into the one library-wide FTS5 index on the device; that index is 86% of the database (measured);
- a pack is committed in about 20 batches of 256 articles, each adding an index segment that FTS5 then merges repeatedly, and the Android app starts a further merge 5 seconds after every pack, so merges overlap the next install;
- every page is written to the write-ahead log and again to the database, and 160–190 MB a pack goes to a SQLite temporary file (measured; believed to be the statement journal, no `temp_store` is set);
- an update indexes the new pack and then deletes the old pack's index entries one by one; freed pages are never reclaimed (a third of the host database after two updates, measured);
- every row and index of `articles`, `titles`, `images` and `image_volume_of` carries the pack's 64-character digest as text, and keys land at random places in large B-trees;
- `synchronous=FULL` applies to staging work that can be redone, and on Android every sync goes through FUSE to exFAT.

Install, update and removal cost must be proportional to the pack being changed, not to the library, and must not rewrite the same data several times. Search must keep library-wide ranking and must not fan out one query per pack: ADR 0012 replaced per-pack indexes for that reason at the declared scale (about 540 packs) and rejected a prebuilt SQLite index per pack; its named fallback is shipping each pack's tokenised term lists. Any design that changes this must amend ADR 0012 with measurements. Crash safety (R-009), verification of every article against its signed digest, search-repair (R-006) and existing installed libraries must be preserved; a pack format change must keep already published version 2 packs installable.

Acceptance: an ADR records the chosen design and the rejected ones with measurements; on the host, installing or updating one article pack into the full science library writes no more than a recorded small multiple of the pack's own bytes and uses no SQLite temporary file on disk; on the A54 (exFAT card and internal storage) the full 49-pack update and a fresh full-library import meet owner-accepted time budgets with no multi-minute stall; search results and ranking are unchanged or the change is measured and accepted; removal and update leave no unreclaimed space beyond a recorded bound; power-loss and repair regressions still pass.

<a id="r-022"></a>

**R-022 — Make full-library search return the right article at bounded cost**

Found 2026-12-24 by running the apps' search statements against a copy of the owner's A54 library (233,145 articles, 1.78 GB `library.sqlite`).

- **The main article of a topic is not returned.** For a one-word query the apps rank the articles whose title holds the word (`search_bounded`, `RANKED_SQL`, bm25 weights 8 and 1) and keep at most 100. bm25 normalises by the whole article's length, so the longest article, usually the main one, ranks last: "DNA" is 286th of 286 title matches, "Water" 509th of 511, "Gravity" 102nd of 104, "Evolution" 229th of 230, "Cell (biology)" 785th of 795, "Electron" 181st of 182. `wiki-ffi`'s `search` moves a title equal to the query first only among the rows already kept (`android.rs`, "A title equal to the query first"), so the article is cut before that step. Small test libraries never show this because every match fits in the limit. Not yet reproduced by hand in the app.
- **Cost grows with the number of matches.** Every match is scored before the top rows are kept. First-run reads from the database file, and warm time on the Linux host: "photosynthesis" 3 MB, 15 ms; "theory" (33,911 matches) 4 MB, 180 ms; the phrase "speed of light" 13 MB (about 3,000 page reads), 116 ms; "the" (230,584 matches) 20 MB, 3 s. Cold cost on the A54's card is not yet measured. The common-word, ubiquitous-word and warm-up special cases work around this.
- **One connection and one lock** serve search, article and image reads and installs (`locking_mode=EXCLUSIVE`), so a slow search delays image loads. Read from the code, not measured.
- **To check:** the library's `titles` table holds exactly one title per article and no redirect names; whether links through redirect titles resolve offline is unverified.
- Article and image opens are one indexed lookup, one range read and one digest check; their query plans are index searches. No change needed.

A query that names an article must return that article first, and titles that begin with or closely match the query ahead of incidental title matches, at the full declared library size. Ranking must not depend on truncating before exact and near-exact titles are considered. Search cost must be bounded independently of how many articles match, with cold and warm budgets measured on the A54. Any index-format change (for example less positional detail) must state what query forms it removes, be measured, and migrate existing libraries; it is coordinated with R-021's schema work so the index is rebuilt at most once.

Acceptance: a committed regression at realistic scale (thousands of title matches, a long main article) fails before and passes after; a recorded query set on the full science library shows the named article first for each, in the app on the A54; cold and warm search times and reads meet owner-accepted budgets; redirect-title navigation is verified or its gap recorded; no reading or install regression.
