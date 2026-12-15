# REM-006 — A lost or damaged search index is detected and rebuilt (2026-12-14)

**Remediation ID / finding / original task IDs:** REM-006 / F06 / STORE-004, STORE-003, ARCH-001, QA-003. Requirement [R-006](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-006).

**Exact tested code SHA:** `9e5695d8e31e670c3d92da350d30c7e6282c9741` (one commit). This document changes no code.

## Baseline failure and corrected behavior

The library's full-text index (`article_fts`, a contentless FTS5 table) is the only path to search. Opening a library ran `CREATE VIRTUAL TABLE IF NOT EXISTS article_fts`. So a library whose index was lost (deleted, or dropped by a failed migration) came back with a new, empty index:

- articles still opened;
- every search returned no results, with no error and no way to repair it.

The new regression `a_lost_search_index_is_reported_not_silently_empty` (`crates/wiki-store/src/library/tests.rs`) installs a pack and checks search works. It then drops `article_fts`, reopens the library, and checks an article still reads. Against the baseline:

```
search is silently empty after the index was lost
```

Corrected behavior (`wiki_store::library`, used by both apps through `OfflineLibrary`):

- **Health is checked on every open, cheaply, and on demand.** `search_health_of` compares:
  - the index's table definition with the one this app makes (`Incompatible`);
  - the recorded search format, a new `search_meta` table with `SEARCH_FORMAT = 1` (`Stale` when different);
  - the number of distinct articles in ready packs with the number of indexed copies, the indexed copies with the number of rows in the index, and that no non-ready copy is indexed (`Missing` when the index is empty but articles are installed, otherwise `Incomplete`).

  An SQLite error while checking is `Corrupt`. `check_search(deep = true)` also runs FTS5's `integrity-check` (`Corrupt`) and checks every indexed copy's entry exists (`Incomplete`).
  - An empty library is `Ready`, so an empty library is told apart from a lost index.
  - A library made before the format was recorded, and complete, has the format adopted rather than rebuilt.
- **Search refuses rather than misleads.** While the index is not ready, `Library::search` returns `SearchNeedsRebuild(problem)`, never an empty list. Reading, title lookup and links are unaffected.
- **Rebuild.** `Library::rebuild_search(cancelled, progress)` runs offline, with no network:
  1. It holds the writer lock (no install or removal meanwhile).
  2. It builds a new index in `article_fts_rebuild`, with a page → copy map, in batches of 256 articles.
  3. For each article it takes the winning ready copy, by revision then version then pack, the same order install and recovery use.
  4. It reads that copy's frame back from the pack, verifying it against the recorded digest, and indexes it with its title and redirect titles through the same `search_row` and Unicode/CJK segmentation an install uses.
  5. It publishes in one transaction: it points every article copy at its new entry, drops the old index, renames the new one into place and records the format.

  How interruptions are handled:
  - A stop between batches, or any failure, leaves the old index exactly as it was and removes the partial build.
  - A crash leaves the build tables, which the next open removes.
  - Progress is (articles done, articles in all).
- **Unreadable stored articles are explicit.** If a copy's frame no longer reads, its pack is recorded as `damaged` (REM-005: not read, restored by importing it again) and reported in `SearchRebuild.damaged_packs`. The rebuild then starts again so none of that pack's other articles stay indexed. The next readable copy of each affected article is indexed, and coverage is never certified with an unreadable copy in it.
- **Apps.**
  - The FFI exports `search_state()`, `check_search(deep)`, `rebuild_search(observer)` (with progress and cancel) and the `SearchNeedsRebuild` error.
  - Desktop and Android Offline packs settings show "Search needs rebuilding" with the specific reason and a **Rebuild search** button. Android also shows progress, and leaving the screen cancels the rebuild. The result names any packs found damaged.
  - The desktop also offers **Check search** (the deep check).
  - A refused search tells the person that articles can still be opened and where to rebuild.

## Tests and environment

Library (`cargo test -p wiki-store --lib library::`, 49 run):

| Test | What it shows |
| --- | --- |
| `a_lost_search_index_is_reported_not_silently_empty` | REM-006.1 regression |
| `a_lost_search_index_is_rebuilt_from_the_packs_to_the_same_answers` | a library with overlapping packs (the older copy of "Cell" is not searched), redirects ("powerhouse" → Mitochondrion) and a CJK article (`引力`, `満ち引き` → 潮汐). The lost index is reported `Missing`, search is refused, and the rebuild reports 3 articles with progress ending (3, 3). Search answers exactly as before, after a restart too, and the deep check is `Ready` |
| `incompatible_stale_incomplete_and_corrupt_indexes_are_told_apart_and_rebuilt` | another tokenizer → `Incompatible`; another format → `Stale`; an article without an entry → `Incomplete`; a deleted entry plus a stray one → `Incomplete` (deep); zeroed FTS5 data blocks → `Corrupt` (deep). Each refuses search, and after a rebuild passes the deep check with the original answers |
| `an_empty_librarys_search_is_ready` | an empty library is `Ready`, searches empty, and rebuilds to 0 |
| `a_stopped_or_interrupted_rebuild_changes_nothing` | a stopped rebuild returns `Cancelled`, the index stays as it was (still `Missing`) and no build tables are left; build tables a crash left are removed on open; the rebuild then succeeds |
| `a_rebuild_reports_a_pack_whose_articles_no_longer_read` | a damaged frame makes the rebuild report that pack and record it `Damaged`. The older copy of the damaged article is indexed instead, the damaged pack's other article is read and searched from the other pack's copy, and search is `Ready` |

FFI: `search_state_check_and_rebuild_through_the_exported_api` (`crates/wiki-ffi/src/android.rs`):
- the state is `Ready`, and so is the deep check;
- a stopped rebuild returns `Cancelled` and leaves search working;
- a rebuild reports 1 article with progress (1, 1);
- the error and state mappings are checked.

Scale (`scale_probe`, release build, this desktop), opening the library:

| Articles | Article packs | Open (ms) |
| --- | --- | --- |
| 10,000 | 10 | 25 |
| 50,000 | 50 | 66 |
| 100,000 | 100 | 115 |

Search and reads were unchanged from ARCH-001 (search p50 0.2–0.6 ms). ARCH-001 opened 10,000 articles in 2 ms. Opening now re-reads each pack's header (REM-003) and counts search coverage, about 1 ms per 1,000 articles here.

Local, at the tested code:
- `cargo fmt --all -- --check`, clippy (`-D warnings`) and `cargo test --workspace --locked --no-fail-fast`.
- Desktop: clippy, `cargo +1.90.0 test --locked`, `npm run lint`, `npm test`.
- Android: app and instrumented-test Kotlin compile, with UniFFI bindings regenerated.

## CI

Exact-head CI for `9e5695d8e31e670c3d92da350d30c7e6282c9741`, all passed:

| Workflow | Run |
| --- | --- |
| Rust workspace | 49461368692 |
| Platform shells | 49461368764 |
| Android FFI bridge | 49461368695 |
| Android Rust ABI qualification | 49461368942 |
| Android install smoke | 49461368758 |
| Android record codec probe | 49461368750 |
| Desktop Windows and macOS | 49461368647 |
| Desktop launch smoke | 49461368756 |
| Pack inputs on Windows and macOS | 49461368910 |

Desktop clippy could not run locally (the 1.90 toolchain has no clippy component); the desktop workflows above build and test that crate.

REM-006.1–.3 are qualified by this evidence. Two items stay open:
- REM-006.4: the apps' notices, rebuild button and progress need an instrumented or device run.
- REM-006.5: the disk-full case was not simulated.

## Remaining gaps

- **Open-time cost on the phone.** The check now grows with article count. On the A54's card behind FUSE it must be measured with the real library; it can be cached against the database's change counter if it is too slow.
- **Disk full during a rebuild.** This is an SQLite error like the failures tested, which leaves the old index, but it was not simulated.
- **Desktop has no progress or cancel.** The desktop rebuild shows only "busy". A closed app interrupts it safely (see above).
- **Device and UI.** The rebuild notices and buttons were compiled and type-checked, not exercised in an instrumented test or on the A54.
