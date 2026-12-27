# Owner decisions (2026-12-18)

The owner accepted these recommendations on 2026-12-18, in a Claude Code session. Each one records the open question, the decision, and the remediation item it unblocks.

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 1 | REM-017.3 | How to bound warm-search cost (bm25 scores every match; see [profile](REM_017_3_WARM_SEARCH_PROFILE_2026-12-18.md)) | **Titles first**: answer from the title column, and use the ranked body search only when title matches are fewer than the limit. **Drop very common terms** from all-words body matching when the query also has rarer terms. Measure on the A54 before and after. |
| 2 | REM-014.1 | Approved image omission state | Reserve an `Omitted` state in the DTOs now, with **no categories** until REM-014.2 names the accepted ones. |
| 3 | REM-014.1 | Bind each image to its volume in the pack format | **Yes.** Record each image's volume lineage, backward-compatibly, so the apps can name the exact volume to install. |
| 4 | REM-014.1 | Old `LibraryPack.missing_volumes` | **Keep it for one release** beside the new per-volume status, then remove it. |
| 5 | REM-014.1 | Repair action for a missing official volume | **Offer download** after the existing per-download confirmation, **and always offer import from a file** (works with no Internet). |
| 6 | REM-014.1 | A custom volume that shares an official pack's lineage but cannot satisfy it | Show it as **"present, but from another source; not used"**, not as not installed. |
| 7 | REM-011.2 | Two different page IDs with the same namespace and title | **Error** (fail closed). An enwiki-scale check may be bounded or external. |
| 8 | REM-011.2 | Line endings in live Enterprise NDJSON records | **LF-only**, like every other input; CR is rejected. |
| 9 | REM-011.2 | A redirect whose target is the page's own title | **Reject as malformed.** |
| 10 | REM-013.2 | A title or namespace mismatch under the same page and revision IDs (currently folded into RevisionMismatch) | **Fail the build** (an identity signal). Leave-out-with-notice stays only for true re-creations and empty renders. |
| 11 | REM-017 / REM-003 | Cache or defer the open-time pack-header re-verification | **Keep the full check.** Measure on the A54; cache it (keyed on size and mtime) only if the phone shows open is too slow. |
| 12 | REM-013.3 | Completed-job image cache | **Remove it automatically once the job's packs are installed and verified**, keeping bytes shared with other jobs and anything a retry or resume still needs. Offer a manual **keep** for jobs expected to be rebuilt. Measure the space reclaimed. |
| 13 | REM-008.5 / STORE-002 | `media-maintenance` / `media-owner-release` CLI | **Keep until STORE-002 is closed**, then retire it with the other v1 store code after REM-008.4. |

## Follow-up (2026-12-18)

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 10a | REM-013.2 | A page renamed after the dump (same page and revision IDs, a valid newer title) | **Keep packing it under its dump title**, with a report line, as `a_page_renamed_after_the_dump_is_packed_under_its_dump_title` requires. A rename is not a data error. Decision 10 covers only title or namespace mismatches that are not valid renames. |

## Image omissions (REM-014.2, 2026-12-18)

The owner accepted every recommendation in the [omission categories proposal](REM_014_2_OMISSION_CATEGORIES_PROPOSAL_2026-12-18.md).

| # | Question | Decision |
| --- | --- | --- |
| D1 | The closed list of accepted image omissions | **`no-licence`, `unverifiable`, `too-large`, `not-convertible`.** Anything else missing stays a build failure or a missing/unavailable image. |
| D2 | Record each omission in the article itself | **Yes**: `Article.omitted_media`, written only when non-empty, so older records read and hash as before. |
| D3 | An interactive map the builder did not draw | **A fifth category, `map-not-drawn`.** |
| D4 | GIF stills, SVG-to-raster fallbacks, audio/video previews | **Not omissions**: a local stand-in is kept. Disclosed in notes and credits only. |
| D5 | An unsupported image format | **Stays a build failure** until a real case and a decision name it. |
| D6 | Reconciling the spec and PACK-003 wording | Add "required unless recorded as omitted under a closed category" to the spec's offline-ready paragraph, and a dated note under PACK-003, **without unticking it**. |
| D7 | The reader's wording | **One table keyed by category**, keeping today's note text. |
| D8 | Packs built before omissions were recorded | **Leave them as they are**: their notes still show, and their omission list is empty. Omissions are recorded from rebuilds on. |

## Follow-up (2026-12-20)

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| D-AV | REM-014.4 connected playback | Does desktop need a metered-connection rule for audio/video streaming, like Android's Wi-Fi-only setting? | **No.** The metered-connection warning is Android only. On desktop the one-time stream disclosure is the whole policy. |
| D-BACKUP | REM-018.2 Android backup | Should app data go into Google backup and device-to-device transfer? | **No.** All app data is excluded from both (`cf171340`). |
| D-SERIES | REM-013.1 durable copies | Where should the only copies of the series selections and the four A54-only subjects live? | **Commit** the manifests and definitions to `data/science-series/` (`ff7e2657`). **Back up** the A54's official maths, physics, CS and biology packs to the development computer. |

## v0.1 scope (2026-12-20)

The owner set a target of a v0.1 release by New Year's Eve 2026. These items are **deferred past v0.1**. Each stays open in the remediation TODO, and v0.1's qualification report must list them as open, not as satisfied:

| Item | What v0.1 does instead |
| --- | --- |
| REM-012 (in-app Source Data) | Packs are built from dumps downloaded and verified with the `wiki-pack` CLI. The in-app discover, download, resume, verify and import workflow comes after v0.1. |
| REM-011.1, REM-011.3 (adapter guarantees, extra fixtures) | Kept to today's evidence. The guarantees write-up and the extra maths, infobox, figure, table, reference and non-English fixtures come after v0.1. |
| REM-015.2, REM-015.3 (AI quality fixes, on-device model failures) | v0.1 ships with the owner's answer review (REM-015.1) recorded as measured. Fixing demonstrated quality failures and qualifying model-failure behaviour on the device come after v0.1. |

**Not deferred:** REM-009.5, real power-loss qualification, stays in v0.1's scope. REM-011.4 (Wikimedia Enterprise) stays open, as already recorded.

## Real-dump follow-ups (2026-12-20)

Rebuilding a chemistry pack from the real enwiki 2026-11-01 member `p80168734p84667105` (REM-013.4) found two cases where today's rules rejected the whole 2.35 GB member. The owner decided:

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 9a | REM-013 self-redirect | A redirect naming its own title (page 80196861, "Dirk Schouten (racing driver)") is malformed (decision 9). Reject the whole member? | **No: skip that page.** It is still malformed, but only it is passed over and counted; a pack that selected the title leaves it out with a named notice (`3f028182`). |
| 7a | REM-011.2 duplicate title | Two page IDs share the title "Trial by Treatment": redirect 84632708 (2026-10-27 16:25) and article 84632589 (21:09, moved onto the title while the dump was written). Decision 7 failed the member closed. | **Keep the newer page.** The page whose revision is newer held the title last and is kept; the other is passed over, and a pack that selected the title names it in a notice. Equally recent pages still fail closed (decision 7). |

Titles are identified by the dump's exact spelling, so titles MediaWiki keeps apart (pages 82393296 and 83119200, Unicode 16 U+A7CC and U+A7CD) are two pages, not a duplicate (`2c43bab2`).

## Follow-up (2026-12-21)

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 17a | REM-017.3 search index merge | Merging the full-text index into fewer segments roughly halved cold first-search time on the host (60 → 30 ms for "photosynthesis" on a 109,613-article library) and changes no results, but took 22 s on that library. Merge after installs? | **Yes: merge the index after installs.** The extra install time is accepted. |
| 16a | REM-016.5 Android "Ask about this" | Samsung's selection bar keeps the reader's action in ⋮ and ignores the app's request to show it on the bar. | **Show the reader's own "Ask about this" button while text is selected** (`700d4236`). |

## Follow-up (2026-12-21, index merge)

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 17b | REM-017.3 | Keep the open-time search index merge as well as the one after installs and removals? | Keep both. The A54's one-time catch-up took about 16 minutes in the background; later calls write nothing. Fix the slow common-word query ("speed of light", about 5 s cold) separately. |

## Follow-up (2026-12-22)

| # | Item | Question | Decision |
| --- | --- | --- | --- |
| 18a | REM-014.3 | When an article whose pack version has a map drawn offline is saved, does the saved copy keep the drawn map? | Keep it, so the saved copy shows the map offline even after the pack is removed. |
| 18b | REM-014.3 / offline-first | Saving downloads the article again from Wikipedia, so a pack article cannot be saved offline and neither app offers Save on an article read from a pack. Should saving work straight from installed packs? | Yes. Both apps offer Save on every article read from an installed pack and save it with no connection: the pack's own revision, with its images and drawn maps. Online saving stays for articles read online. |
| 18c | REM-014 save from packs | Should a save made from an installed pack copy its images when it is saved, or only list them and copy them when their image volume is about to be removed (no duplicate bytes while the pack is installed)? | Copy at save time. A saved article owns its bytes and stands on its own whatever happens to the pack (ADR 0012 §4 as before); the images are stored twice while the pack is installed. The copy-at-removal design from `ea301203` is replaced. |
| 18d | REM-017.4 | The box was ticked in an unrelated docs commit while its evidence doc said it stays open (no start-up timing in CI; installed Windows/macOS packages not timed). Keep it ticked under a per-release-candidate timing plan, or untick? | Untick until each OS's installed package has been timed with the release-candidate method and the doc says done. |
| 18e | REM-018.3 proposals A1–A7 | Tick the boxes the docs review found fully evidenced? | Ticked: canonical SRC-005 negative-cases and RAG-003 question-kinds sub-boxes; ARCH-001 'one bad article fails a whole pack build' and 'build image caches were kept'; remediation parents REM-001, 003, 004, 005, 006, 007, 010; REM-018.1 and REM-018.2. REM-014.3 stays open. |
| 18f | REM-008.5 activation | Remove `activation.rs` and its tests, and with it the one media function that depends on it (`release_inactive_snapshot_pack_and_reclaim_media`, no app or CLI caller, cited in the STORE-002 notes of 2026-10-27)? | Remove it (2026-12-23). The rest of the media group and its CLI stay until STORE-002 closes; the STORE-002 notes get a line saying the function is gone. |
| 18g | REM-008.5 Wikidata lookup | Drop the exact-revision Wikidata lookup (`revision_lookup.rs` on `offline_reader.rs`; no caller, no `Library` replacement) or port it first? | Drop it (2026-12-23). If it is wanted later it is rebuilt on `Library`. |
| 18h | REM-019.1 real-machine installs | Who installs and starts the NSIS and .dmg packages on real Windows and macOS machines? | The owner, later, from a checklist in the REM-019.1 doc; the item stays open until they report back (2026-12-23). |

## v0.1 release (2026-12-27)

The owner said the app is due now, so v0.1 ships ahead of New Year's Eve.

| Item | Question | Decision |
| --- | --- | --- |
| REM-019.4 | Licence of the project's own code | **Apache-2.0 only.** `Cargo.toml` said `MIT OR Apache-2.0` with no MIT text. |
| REM-019.5 | What v0.1 publishes | **The apps only.** No packs, image volumes or catalog yet. |
| REM-019.4, REM-019.1 | Platforms | **Android, Linux `.deb`, Windows and macOS.** Windows and macOS are marked unsigned and not installed on a real machine; REM-019.1 stays open. No AppImage. |
| REM-009.5 | Real power-loss test | **Ship first, test later.** The item stays open and the release page says so. This changes the 2026-12-20 "not deferred" note above. |

Publishing itself still needs the owner's explicit approval of the final files.
