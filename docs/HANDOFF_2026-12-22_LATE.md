# Handoff (22 December 2026, late)

Where the project stands at the end of 22 December 2026 and what is left, with estimates. This replaces `HANDOFF_2026-12-22.md`, which stays for the day's earlier detail. `HANDOFF_2026-12-21.md` keeps the full working rules.

**Plan and records:**
- Remediation plan: `docs/WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md` and `docs/WIKIPEDIA_AI_READER_REMEDIATION_TODO.md`.
- Canonical checklist: `docs/WIKIPEDIA_AI_READER_TODO.md`.
- Owner decisions: `docs/OWNER_DECISIONS_2026-12-18.md`, with follow-ups 18a–18e.

**Target:** v0.1 by New Year's Eve 2026.

**Scope:**
- Deferred past v0.1 by the owner: REM-012, REM-011.1, REM-011.3, REM-015.2, REM-015.3.
- REM-009.5 (power loss) stays in.

## State right now

- **Branch:** `master` at `ab892df9`, everything pushed. No subagents are running and no worktrees are left. The untracked folders are tool folders only.
- **CI still running when this was written:**
  - `e904d220` (REM-008.5, v1 pack installer removed): 3 of 7 workflows passed, the rest running. Runs:
    - Rust workspace 51204129939;
    - Android FFI bridge 51204129959;
    - Pack inputs on Windows and macOS 51204129899;
    - Desktop Windows and macOS 51204128923.
  - `ab892df9` (REM-014.3, real fixtures and credits): 1 of 6 passed, the rest running. Runs:
    - Rust workspace 51204682033;
    - Android FFI bridge 51204682113;
    - Android Rust ABI 51204682222;
    - Pack inputs on Windows and macOS 51204682007;
    - Platform shells 51204682091.

  Re-read these with `gh run list --commit <full SHA>`, then record each result in its evidence doc: `REM_008_5_RETIREMENT_2026-12-22.md` and `REM_014_3_CREDITS_AND_FIXTURES_2026-12-22.md`.
- **Last code heads with green CI:**
  - `c16f3bd3`, 4 of 4: the card-out tests and the Escape fix;
  - `8dab20ed`, 4 of 4: the zoom-reset crash fix and the restore test;
  - `7518c619`, 7 of 7: failure coverage on all OSes.
- **Disk:** `/home` has 43 GB free (90 % used).
  - Delete `target/` and `android/app/build` after each round.
  - Run at most two building subagents at once.
  - Do not touch the owner's `~/foundation-wikipedia-backups` or the shared `~/.cache` and `~/.gradle`.
- **A54, real app:** signed release of `2a503810` with 49 article packs and 26 image volumes, library on the card. It has none of the later fixes (Escape, zoom reset, the accessibility second pass), so a new release needs the owner's OK.
- **A54, test app `.remtest`:** debug build of `8dab20ed`. Its library holds 21 chemistry article packs (`-05` removed), `enwiki-images-chemistry-01` and two saves migrated from the old format. Work offline is on, and the notification permission was declined. Auto-rotate is back as found (on, portrait). The phone was not in use when this was written.

## Done on 22 December

Ticked, with exact-head CI evidence: REM-002.5, REM-008.4 and REM-009.3. The other day's results:

| Item | Result | Evidence |
|---|---|---|
| REM-002.5 | 23-pack chemistry set installed on the A54; desktop installs the rest of a set when one pack is refused; two Windows fixes | `REM_002_5_GUI_CLI_EQUIVALENCE_2026-12-22.md` |
| REM-008.4 | Old-format saves migrated on the A54 (17 Dec build to today's), mixed library, an overlapping pack removed with the save intact | `REM_008_4_MIXED_LIBRARIES_2026-12-22.md` |
| REM-008.5 | v1 pack installer and its tests removed (about 3,160 lines); 1,818 workspace tests pass | `REM_008_5_RETIREMENT_2026-12-22.md` |
| REM-009.3 | Interrupted folder imports, with the "Try the import again" / "Forget this import" buttons and UI tests | `REM_009_3_INTERRUPTED_IMPORTS_2026-12-22.md` |
| REM-009.4 | Host tests for a card that is out during and after a move (`c16f3bd3`, CI green) | `REM_009_4_A54_LIBRARY_MOVE_2026-12-21.md` |
| REM-009.5 | Failure tests run on Linux, Windows and macOS; three Windows/macOS fixes | `REM_009_5_FAILURE_COVERAGE_2026-12-22.md` |
| REM-013.4 | Installed size measured from a real scratch install | `REM_013_4_REBUILD_AND_RESUME_2026-12-20.md` |
| REM-014.3 | Four real articles as fixtures (photos, animated GIF, builder-drawn map, maths); credits survive build, conversion, install, saving and migration; no defect found | `REM_014_3_CREDITS_AND_FIXTURES_2026-12-22.md` |
| REM-014 saves | Saving works offline from installed packs, copying images at save time | `REM_014_SAVE_FROM_PACKS_2026-12-22.md` |
| REM-015.5 | Consent review, local-only never falls back to hosted, citations; checked on the A54 | `REM_015_5_AI_CONSENT_AND_CITATIONS_2026-12-22.md` |
| REM-016.3 | Labels, contrast, large text, rotation, chat kept on recreation, focus outline, keyboard zoom; on the A54: zoom-reset crash fixed (`1ac6ef2b`), Escape closes the reader menu (`97d3c6de`) | `REM_016_3_ANDROID_ACCESSIBILITY_2026-12-22.md` |
| Offline sheet | Opens at full height, so its buttons are no longer under the navigation bar | `16018f7d` |

## Waiting on the owner

1. **REM-009.5 power loss.** Pick one:
   1. accept the kill, fault and flush-order evidence, and state plainly that power loss is not tested (this changes the earlier v0.1 decision);
   2. replay power cuts at the disk level on Linux;
   3. a physical power cut on a named machine.
2. **Ticks:** REM-009.4 (CI green) and REM-013.4 (evidence complete).
3. **Unlinked images from the keyboard (REM-016.3):** make the shared renderer wrap them in a link in both apps, or accept this as a v0.1 limit.
4. **Rotation (REM-016.3):** keep it approximate? In landscape it can land about one figure off; back in portrait it is exact.
5. **Wikidata exact-revision lookup:** drop it, or port it to the v2 library first? It has no callers, but it keeps `revision_lookup.rs` and `offline_reader.rs` alive.
6. **REM-008.5, step 3:** removing `activation.rs` also deletes `release_inactive_snapshot_pack_and_reclaim_media` from the media code, which the STORE-002 notes cite. Allow it, or wait for STORE-002?
7. **Android Work offline:** should it also stop chat with local-network and hosted models, as on desktop?
8. **Licence questions** in `REM_019_4_LICENCE_BRANDING_REVIEW_2026-12-21.md`:
   - the MIT licence text is missing;
   - a non-affiliation line;
   - eight desktop licence expressions;
   - LGPL notices for the AppImage.
9. **Remaining B-items** in `REM_018_3_STATUS_DISCREPANCIES_2026-12-22.md`.
10. **Release:**
    - Windows and macOS code signing;
    - back up the publisher and Android release keys before the first public release;
    - OK for a new signed release on the real A54 app.

## Next round (proposed, not started)

The owner paused before these began:
- **REM-008.5:** subagent to remove `shard_io`, its tests and its Windows/macOS CI step, plus the unused `saved_articles::saved_image_digests`.
- **REM-019.1:** subagent for a Linux desktop update over an existing library with packs, using a scratch home and never the real data folder. Most of REM-019.1 was done on 20–21 December. What remains:
  - running the Windows and macOS installers on real machines;
  - code signing (owner);
  - a final rebuild from the release head.
- **REM-014.3 on the A54, test app only:**
  - pinch zoom and keyboard zoom on article images;
  - credits in the image viewer;
  - a look by eye at photos, diagrams and formulas.

## What is left, with estimates

These are agent working time, including local checks and CI waits; machine time and owner time are extra. Deferred items are left out.

| Item | What is left | Estimate |
|---|---|---|
| REM-008.5 | Step 1–2: `shard_io` and the unused saved-image helper | 1–2 h |
| | Step 3: `activation.rs` and the snapshot switch test (owner, item 6) | 2–3 h |
| | Wikidata lookup and `offline_reader.rs` (owner, item 5) | 1–2 h |
| | Media group, after STORE-002 (owner) | 2–4 h |
| REM-009.4 | Tick (owner) | 0.1 h |
| REM-009.5 | Option 1 / 2 / 3 (owner, item 1) | 0.5 h / 3–5 h / 2 h + owner |
| REM-013.1 | Finish the core-science subjects the owner selected, with notice receipts per series member | 4–6 h + days of machine time |
| REM-013.4 | Tick (owner) | 0.1 h |
| REM-014.3 | Record CI on `ab892df9`; A54 zoom and credits check; desktop look by eye | 2 h |
| REM-015.1 | Human answer review with real marks and receipts | 2 h + owner |
| REM-015.4 | Live OpenAI/Anthropic and secure-store round trips | 1–2 h + owner keys |
| REM-015.5 | Live traffic with real providers | 1 h + owner keys |
| REM-016.3 | Unlinked images from the keyboard in both apps (owner, item 3); Settings data at 2.0 text; desktop check | 3–5 h |
| REM-016.4 | TalkBack and desktop assistive technology, observed by a person | 2 h + owner |
| REM-017.2–.5 | Full declared library measured; installed-package start-up timing on each OS; budgets set by the owner, overruns fixed | 8–12 h + owner |
| REM-018.3/.4 | Status reconciliation, durable receipts | 3–4 h |
| REM-019.1 | Linux desktop update over a library; Windows/macOS installers run (owner machines); final rebuild | 2–3 h + owner |
| REM-019.2–.5 | Acceptance runs on each OS and the A54, official v2 packs and signed catalog, licence review, release artifacts (owner authorises publication) | 12–18 h + owner |
| REM-020.2–.5 | Final requalification and reconciliation report | 6–10 h |
| **Total** | | **about 52–82 h** |

There are nine days to the New Year's Eve target. The work fits if owner decisions come quickly, since most remaining items wait on one. The longest pieces are REM-019.2–.5, REM-017 and REM-020, and they come last.

## Working rules (short)

The full rules are in `HANDOFF_2026-12-21.md`. The ones most often needed:
- **Git and CI:**
  - no commit trailers (a hook rejects them);
  - `gh run list` needs the full SHA;
  - never a bare `git stash`;
  - start the desktop Windows/macOS workflow by hand when crates change.
- **Scratch and disk:**
  - scratch only in `./tmp`, never `/tmp`;
  - `umask 022`, `CARGO_INCREMENTAL=0`;
  - delete build output after each round.
- **Keys:**
  - never print or copy the signing keys;
  - the release APK certificate SHA-256 must be `4b4687ed…ec8889`.
- **Phone:**
  - check focus and call state before input;
  - never enter the PIN;
  - destructive tests go only in `.remtest`;
  - never uninstall the real app or clear its data;
  - a plain `assembleDebug` builds the real package id, so check with `aapt` before installing.

## Since the handoff (23 December 2026)

- Owner decisions 18f–18h: remove snapshot activation, drop the Wikidata exact-revision lookup, and the owner runs the Windows/macOS installers later.
- CI recorded for `e904d220` (7/7) and `ab892df9` (6/6, one emulator re-run).
- REM-008.5: v1 shard reader (`34dd8e8d`), snapshot activation (`876924f7`) and Wikidata lookup (`8eba78a4`) removed; only the media group, waiting on STORE-002, is left.
- Image viewer centred so zoom and arrow keys stay on the image (`62f707d5`), seen on the A54.
- Desktop dark mode puts white behind images (`d7932840`).
- A54 test app: the open chat and unsent question survived nine font-size changes.
- Emulator timeouts now report what was on screen and what was busy (`57d045a5`, `c19a0248`, `2adc3cac`).
- REM-019.1: Linux desktop update passed over a small test library and over the official chemistry packs.
- REM-019.1: Windows and macOS install checklist added for the owner.
- REM-018.3/.4: status discrepancies and receipts index brought up to date; new proposals are in section F of the discrepancies doc.

### Later on 23 December (before a restart)

- **Reader fixes, both apps:** `0c0a9b4e` — "Open exact title" and in-app links open a saved article by its title (the lookup searched packs only; regenerated Kotlin bindings). `455768c4` — the micro periodic table in every element infobox is drawn as small cells; without Wikipedia's stripped stylesheet it pushed the whole infobox off screen (Sulfur, Silicon). Checked on the real chemistry packs.
- **REM-016.3 desktop keyboard pass** (`e5dc8e7b`, `ad7cc779`, `265be92c`, doc `1cd65e38`): Escape/focus return on confirmations, article focus, narrow windows. Article-frame script and CSP hash changed.
- **REM-015.5** tests (`6678fda3`, doc `2f8a9866`): instrumented count is now 95.
- **CI pending at the restart:** exact heads `455768c4` and `1cd65e3829e51514b75da36c346c07a44d29f8cb`, each with a hand-started Desktop Windows and macOS run. Check both (`gh run list --commit <full sha>`), record them in the REM-016.3 desktop doc and a short note for the two reader fixes.
- **Proposals waiting for the owner** (from the REM-018.3 update `9637d0ca`): tick REM-009.4 and REM-013.4; possibly REM-014.3 (A54 look and pinch zoom unrecorded); parent REM-002.
- **Still found, not fixed:** official chemistry packs (12 Dec) predate the image-to-volume map, so images say "an image volume this pack does not name" — rebuild under REM-019.3.
- **Disk:** keep to one large build at a time; three together filled /home on 23 Dec.
- No subagents, worktrees or local builds are running. The A54 is idle; REM-014.3 is on hold until the owner hands it over.

### After the restart (23 December)

- **CI:** reader fixes `455768c4c4c9ec789843f19b73a221f110b9958d` passed all workflows (Rust 51388020407, Android FFI bridge 51388020418, Desktop launch smoke 51388020193, Platform shells 51388020593, Desktop Windows and macOS 51388020347 and 51388018158). The REM-016.3 head `1cd65e38` failed Desktop Windows on a CRLF test defect, fixed at `d0226022` and green there; recorded in the REM-016.3 doc.
- **Owner ticks:** REM-009.4 (`be63b447`), REM-002 (`2069be47`), REM-014.3 (`8ae96d8b`), REM-014 (`57323784`). REM-013.4 also ticked; its parent REM-013 waits on 013.1, REM-009 on 009.5.
