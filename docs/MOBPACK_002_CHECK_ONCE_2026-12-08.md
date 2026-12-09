# MOBPACK-002: check a pack once, then trust it while unchanged (2026-12-08)

## The gap

Every time the app started, the shared library checked every installed pack in full before search could use it:
- it hashed every shard;
- it decoded every article to check the search index against it;
- it audited a scratch copy of the FTS index.

On the owner's A54, 74 packs on the microSD card took about 4.5 minutes, and the first search after a start waited for it. `MOBPACK_002_CROSS_PACK_SEARCH_2026-12-07.md` left "record a pack as verified once" to the owner, because it changes the fail-closed model. On 2026-12-08 the owner asked to make the first search faster, and chose "check once, then trust" over "search only the packs already checked".

## The change

**A stamp after a passed full check** (`crates/wiki-ffi/src/pack_stamp.rs`, new). When a pack passes the full check, the library writes `verified/<snapshot id>` in its own directory. The stamp records:
- the stamp format;
- the library's version;
- the snapshot's absolute path;
- each file of the snapshot: its relative path, size and modification time (to the nanosecond).

The files are described just before the check and again after it. If anything changed while the check ran, no stamp is written.

**A later open of a pack whose stamp matches skips the whole-pack audits.** The new constructor is `VerifiedOfflineCatalogReader::open_previously_verified` in `wiki-store`. Anything else means the full check again, which then writes a new stamp. That includes:
- a changed, added or removed file;
- a library copied or moved elsewhere;
- another stamp format or library version;
- a missing or unreadable stamp.

**What still runs when a pack is trusted:**
- the installer's `manifest.json` is read and its format checked, so a pack in another format is still refused as such (UPD-004);
- both databases are opened read-only, with their exact schemas checked (SEC-001, TRUST-003);
- every article read checks its frame digest, and every image read is re-hashed.

**Damage found while reading:**
- A read that fails its check drops the pack's stamp, so the next start checks that pack in full.
- If search finds damage in a trusted pack that is not the active one, it leaves that pack out for the rest of the session, as the full check would have. It does not fail the whole search.
- Damage in the active pack is still reported, as before.

**Unchanged:**
- **Activating a pack** always runs the full check (and stamps the pack if it passes).
- **Removing a pack** removes its stamp.
- **A file changed in the last 2 seconds** could change again within the same timestamp tick without its modification time moving. A pack with such a file is not stamped yet: it is checked in full at the next start and stamped then. A pack just installed is therefore trusted from the second start after its install, not the first.

**What the stamp is not.** It is not a defence against someone who can write the library's files. They could rewrite the stamp too, just as they could already rewrite the installer's manifest. It guards against accidents: a file changed or replaced after the check. A file damaged in place with its size and modification time unchanged (for example, bit rot on the card) is no longer found at startup. It is found when an affected article is read, as the tests show.

## Tests

**`crates/wiki-ffi/tests/checked_once.rs`** (new, 3 tests). Each test uses two packs:
- `maths-01` holds *Hypotenuse*;
- `maths-02` holds *Right angle* and is active.

The installed files' modification times are set to a fixed old time, so they are settled.

- `a_pack_checked_once_is_trusted_at_the_next_start_until_a_file_changes`:
  - **First start:** both packs pass the full check and are stamped.
  - Then every byte of `maths-01`'s shards is damaged, with the same size and the same modification time.
  - **Next start:**
    - both packs open (the full check would refuse `maths-01`);
    - search leaves the damaged pack out instead of failing;
    - its article does not open;
    - its stamp is dropped;
    - activating it fails the full check.
  - **The start after that:** `maths-01` is checked in full and refused.
- `a_changed_file_brings_back_the_full_check`: the same damage, with the modification times moving as they would. The next start checks `maths-01` in full and refuses it, and search still finds `maths-02`.
- `a_moved_library_freshly_changed_files_and_a_removed_pack_are_not_trusted`:
  - a pack checked within 2 seconds of its install is not stamped;
  - a copy of the library elsewhere (stamps and times included, with `maths-01` then damaged in place) is checked in full and refuses `maths-01`;
  - removing a pack removes its stamp and keeps the other's.

The existing `cross_pack.rs` tests pass unchanged. That includes `a_damaged_pack_is_left_out_of_search_unless_it_is_the_active_one`.

## Timing with the real maths series

Measured on the build computer with the scratch benchmark from the cross-pack doc (`tmp/crosspack-bench`, not committed), in a release build:
- All 69 enwiki maths packs (`enwiki-20261101/jobs/enwiki-maths-*/pack.wpack`) were installed into a new library on the USB microSD card. The install took 1,325 s.
- After a 3-second pause, the library was started three times. Each start timed `prepare_packs` (open every pack), then a first search.

| Start | Opening all 69 packs | First search ("hypotenuse") |
|---|---|---|
| 1 (full check; each pack stamped) | 46.94 s | 0.026 s, 20 hits, *Hypotenuse* (enwiki-maths-06) first |
| 2 (stamps match) | 0.08 s | 0.029 s, same results |
| 3 (stamps match) | 0.10 s | 0.029 s, same results |

The first search after a start no longer waits for the packs to be checked. On the A54 this was about 4.5 minutes for 74 packs. That is **not yet measured on the phone**. The app logs `Prepared N offline packs in T ms`: the first start after the update still runs the full check and stamps every pack, and later starts should show the short time.

## Local checks

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings`: pass.
- `cargo test --workspace --locked`: 1,653 passed (1,650 before, plus the 3 new tests).
- `python3 -m unittest discover -s scripts`: only the known 3 failures and 26 errors, all from the missing `jsonschema` module on this computer.
- `python3 scripts/verify_fixture_provenance.py`: pass.

## CI

**`758cdf1f`** (the change): six workflows passed, including [Rust workspace 48022739525](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48022739525), which ran the three new tests. [Android FFI bridge 48022739381](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48022739381) **failed** at "Committed Kotlin bindings match the Rust exports". UniFFI copies a Rust export's doc comment into the Kotlin bindings and its API checksum, and the comment on `prepare_packs` had changed without the bindings being regenerated.
- A release APK built from `758cdf1f` (new library, old bindings) was installed on the A54 at 03:38:51 and replaced at 03:40:28, before it was ever opened. The mismatched checksum would most likely have stopped the library from loading.

**`745c5f43`** (exact head; bindings regenerated): all four workflows passed:
- [Android FFI bridge 48052054647](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48052054647), `OK (80 tests)`;
- [Rust workspace 48052054625](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48052054625), which ran the three `checked_once` tests;
- [Android install smoke 48052054825](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48052054825);
- [Platform shells 48052054887](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48052054887).

The signed release built from `745c5f43` (certificate SHA-256 `4b4687ed…8889`, arm64 only) was installed on the A54 on 2026-12-08 at 03:40, with data kept (74 packs). The first and later start times on the phone are not measured yet.

## On the A54 (2026-12-08 evening)

The owner started the release app built from `745c5f43` twice, with the same 74 packs. The library is on the phone's microSD card. The app's log line `Prepared N offline packs in T ms` gave:

| Start | Opening all 74 packs |
|---|---|
| 21:31 (full check; each pack stamped) | 272.6 s |
| 21:52 (stamps match) | 1.9 s |

## Gap found on the A54: the library opens about 20 seconds after a start

On the second start, search still could not be used at first. The packs opened in 1.9 s, but the offline search field stays disabled until the library itself is open, and that took about 20 s:
- the app started at 21:52:30;
- the owner tapped at 21:52:35–36, with the field disabled;
- the library was open at 21:52:53, when the pack step began.

The first start had the same wait, about 33 s, hidden behind the 4½-minute check.

**Cause.** Opening the library ran `reclaim_abandoned_staging`, which always collected unlisted shared images. Collecting reads every one of the 47,781 shared image names on the card, plus all 74 media indexes. Listing those names alone took 2.0 s from the phone's shell, and a full `ls -l` of them took more than two minutes.

**Fix.**
- A collection now runs at start only when it can find something:
  - when staging residue shows an interrupted install or removal;
  - or when a durable mark, `staging/.collection-owed`, says a collection is owed.
- The mark is set under the exclusive media lease before any step that can leave an image unlisted:
  - an install sharing images;
  - a saved article being saved;
  - a pack or saved-article removal, after its rename.
- The mark is cleared by a finished collection, or by the install or save that set it, once the snapshot or saved article listing those images is published.
- A collection that fails, for example because a media index cannot be read, leaves the mark, so the next start collects.
- A library that has never shared an image takes no lease and leaves no mark when a pack is removed, as before.

**The app side.**
- While the library is opening, the offline search field says "Opening your offline library…" rather than looking broken.
- The app logs `Opened the offline library in T ms`.

**Tests.**
- `shared_images_are_repaired_collected_and_never_collected_on_a_guess` (`crates/wiki-ffi/tests/pack_images.rs`) now checks:
  - that a start after finished installs leaves an unlisted image alone;
  - that install residue makes the start collect it;
  - that a removal whose collection failed leaves the mark, and the next start then collects, once the index reads again, and clears it.
- A saved-article test checks that a save and a removal leave nothing owed.
- `OnlineReaderUiTest.workOfflineKeepsSearchOnThePack` waits for the field to change from the opening text.

**Local checks.**
- `cargo fmt --check`, `cargo clippy -D warnings` and fixture provenance pass.
- `cargo test --workspace` has 1,656 passed.
- Python is the known `jsonschema` baseline (3 failures, 26 errors).

A signed release built from this change (certificate SHA-256 `4b4687ed…8889`) was installed on the A54 at about 22:16 with data kept. Its open time on the phone is not measured yet.

**Measured on the A54 after the fix** (22:23, the release from `a5d85e71`):
- `Opened the offline library in 2596 ms`, about 20 s before;
- `Prepared 74 offline packs in 2777 ms`.

The owner found the search after that a little slow, with no sign that anything was happening. While a search runs, the Search button now shows a small spinner in its place, which TalkBack announces as "Searching", and each offline search logs `Offline search found N in T ms`. This was installed on the A54 at about 22:40.

## Gap found on the A54: a search took 14–17 seconds

The app's new log showed `Offline search found 20 in 14469 ms` and `17355 ms`. To find out where that time went, a read-only scratch program (not committed) was cross-compiled for the phone. It ran from the phone's shell against the real library on the card, with 74 packs:
- Searching every pack's index, one after another, took 16–20 s for queries with common words ("A* algorithm", "the", "pythagorean theorem"), and 2.9 s for "hypotenuse".
- Reading and checking the top 20 hits took 1.2–1.8 s.
- On the computer, the same query on one pack's index (`enwiki-maths-03`, 500 articles) took about 10 ms. On the phone it took 0.2–0.9 s per pack.

**Why it was slow.**
- Every query word was optional (`"a" OR "algorithm"`), so any query with a common word matched nearly every article in every pack, and all of them were ranked.
- Each page of an index was a separate read through Android's storage layer to the card.

**Three changes, measured on the phone** (one pass of the same program per setting, screen off, 23:05). Each figure is the time for one search across all 74 packs:

| Query | One pack at a time | + memory map | 4 at a time + memory map |
|---|---|---|---|
| `"a" OR "algorithm"` | 19,716 ms | 8,837 ms | 4,335 ms |
| `"a" AND "algorithm"` | 11,507 ms | 1,953 ms | 159 ms |
| `"pythagorean" AND "theorem"` | 1,406 ms | 1,418 ms | 102 ms |
| `"the"` | 14,945 ms | 504 ms | 277 ms |
| `"hypotenuse"` | 1,767 ms | 181 ms | 95 ms |

The first query in each pass also warmed the phone's file cache, so these numbers are rough. They do all point the same way.

**What changed.**
- **Every word first.** A search first asks for articles holding every word of the query (`TermMatch::All`). Only when no pack has one does it ask for any word, as before. This also gives better results: "A* algorithm" no longer lists articles that only contain "a".
- **Memory-mapped indexes.** A read-only search index is mapped into memory (`PRAGMA mmap_size`, at most 256 MiB per index). A pack's index is never written while it is open. One known cost: if the card is pulled out during a search, Android may stop the app instead of reporting a read error.
- **Four packs at a time.** Up to four packs are searched at once, each under its own lock with its own connection. The merged order is the same as before.
- Test: `a_search_shows_articles_with_every_word_before_any_with_some` (`crates/wiki-ffi/tests/cross_pack.rs`), plus expression checks in the wiki-store query test.
- Local checks: `cargo fmt --check`, `cargo clippy -D warnings` and fixture provenance pass; `cargo test --workspace` has 1,657 passed; Python is the known `jsonschema` baseline.

## CI of the follow-up commits (recorded 2026-12-09)

- **`a5d85e71`** (unlisted images collected only when owed): all seven workflows passed, including [Rust workspace 48243010206](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48243010206) and [Android FFI bridge 48243010016](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48243010016).
- **`5b9c0f6e`** (search button spinner): all four passed, including [Android FFI bridge 48245476444](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48245476444).
- **`ba446dc8`** (search every word first, memory-mapped indexes):
  - five passed, including [Rust workspace 48250872881](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48250872881) and [Android FFI bridge 48250872934](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48250872934);
  - [Pack inputs on Windows and macOS 48250872777](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48250872777) **failed** on macOS, in `catalog::tests::full_shard_coverage_rejects_empty_catalog`: two catalog tests shared a folder when the clock gave them the same name.
- **`e23d4331`** (each catalog test gets its own folder):
  - [Pack inputs on Windows and macOS 48267948899](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48267948899) and the other four passed;
  - [Android FFI bridge 48267948762](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48267948762) **failed** one of 80 instrumented tests, `RustOfflineLibraryTest.installsSearchesAndOpensThroughSharedRust`. That test passed on every later run, so it was not reproduced.
- **`671aa1e7`** (MOB-002 back and forward buttons): [Android FFI bridge 48273782683](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48273782683) ran `OK (81 tests)` but **failed** its check for `OK (80 tests)`, because the new test raised the count.
- **`9b2dfb5e`** (CI expects 81): all three passed, [Android FFI bridge 48274148778](https://github.com/ekkus93/foundation-wikipedia/actions/runs/48274148778) with `OK (81 tests)`.
