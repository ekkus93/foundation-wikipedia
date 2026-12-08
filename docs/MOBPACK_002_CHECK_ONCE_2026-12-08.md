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
