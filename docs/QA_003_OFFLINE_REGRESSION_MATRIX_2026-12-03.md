# QA-003 — the offline regression matrix (2026-12-03)

Code: `ca2000d9`, with a Windows test cleanup fix in `0370c8c8`.

- **The test:** `crates/wiki-ffi/tests/offline_matrix.rs`.
- **What it does:**
  - Pinned real Wikipedia revisions are built into packs with the pack builder's own rendering pipeline (`render_dump_article`, `write_dump_pack`).
  - The packs are installed, activated, searched and opened through `OfflineLibrary`, the library object both apps use.
  - It never touches the network.
- **Self-contained:** the fixtures are compiled into the test binary, so the same binary runs on an Android phone.

## The article matrix

Every fixture is an exact Action API response for one revision, with a provenance sidecar (URL, project, page ID, revision ID, SHA-256).

| Kind | Article (project, revision) | What the test checks |
|---|---|---|
| Short, with images | Hypotenuse (enwiki 1383416967) | Its figures are packed (the three committed SVG originals, plus renderings) and every one is served from the pack, matching its digest |
| Long, maths, tables | Fourier transform (enwiki 1387638169) | Opened whole (over 200 KB of HTML), with `<table>` and MathML kept |
| Tables | Recursion (computer science) (enwiki 1387800187) | At least 5 tables kept |
| Science | Electron (enwiki 1388526137) | Opens offline |
| Maths | Euler's identity (enwiki 1388094100) | MathML kept |
| Redirect | Pythagoras' theorem → Pythagorean theorem (redirect revision 777934417; target 1386629982) | The builder stores it as an alias of the target. Both a link and a search for the redirect title reach the target. |
| Disambiguation | Mercury (enwiki 1387325808; `pageprops.disambiguation`) | Opens. Its entries (e.g. *Mercury (planet)*) are not in the pack and are reported as not installed: nothing is fetched. |
| Non-English: Cyrillic | Гипотенуза (ruwiki 156098404) | Lower-case `гипотенуза` finds the title (case folding beyond ASCII); the body word `катетов` finds it |
| Non-English: Japanese | 潮汐 (jawiki 111580865) | The body words `引力`, `満潮` and `月` find it |

**Every opened page:**
- Each `src` is under the reader's local image base, `https://foundation.invalid/media/`: the apps serve it from the pack and it is never fetched.
- No `srcset`, script, frame, stylesheet link or CSS `url(` survives sanitising.
- The attribution section is present.

### Found and fixed: Chinese, Japanese and Korean full-text search

- **The gap:** the first run failed on Japanese. The search index's `unicode61` tokenizer splits only at spaces and punctuation. Japanese and Chinese have no spaces between words, so a whole run of text became one token, and a word inside it could not be found; only an exact whole run such as the title was. Korean attaches particles to words (`지구의`), so `지구` was not found either.
- **The fix** (`wiki-store/src/search_index.rs`):
  - Han, Hiragana, Katakana and Hangul syllables are each indexed as a token of their own, and a query word in those scripts becomes a phrase of its characters in order. Redirect titles are treated the same way.
  - Text in other scripts is unchanged, so English and other spaced languages index exactly as before.
- **Installed packs:** an index made before the fix no longer matches the canonical text the library audits it against. The library already rebuilds a mismatched index from the verified shards when it opens a snapshot (STORE-004), so a pack with CJK text is re-indexed once, without a download.
- **Unit tests:** `unsegmented_script_tests` in `wiki-store` cover Japanese, Chinese and Korean words, characters out of order (no match), a Japanese redirect, and an English article searched as before.
- **Not covered:** Thai, Lao, Khmer and Myanmar are also written without spaces and still index as whole runs. Search matches exact word forms in every language: there is no stemming, so `катет` does not find `катетов`, nor does `triangles` find `triangle`.

## Failures and missing network

The test runs these on the same library, after the readable cases:

| Case | Behaviour checked |
|---|---|
| Interrupted pack update | A pack stream that breaks half way (`install_pack_stream`, as a cut download): nothing is installed, the pack count is unchanged, and the active pack still opens. |
| Unsupported format | A pack whose container is a newer format (`FWPACK02`) is refused with `NeedsNewerApp`; nothing is installed. |
| Corrupt snapshot | One byte flipped in the installed English pack's shard, then the library reopened. Every article of that pack, by link and by search, is refused with `VerificationFailed`: no damaged text is shown. The library still lists all packs, and another installed pack (Russian) activates and reads normally. |
| Missing network | No part of reading uses the network. Links to articles that are not installed return "not in this pack". On the desktop the test also passed inside a network namespace with no interface but a downed loopback and no DNS (`unshare -rn`); on the phone it passed in airplane mode. |

**Related evidence:**
- Interrupted official updates (network cut, bad checksum, read-only staging, declined) are in UPD-002's tests.
- Older and newer installed records are in UPD-004's tests.
- Hostile packs are in `hostile_packs.rs`.

## Results

**Desktop** (Linux, Ryzen 7 5825U), at `ca2000d9`:
- `cargo test --workspace` (with `wiki-ai`): 1,596 tests passed.
- `offline_matrix` passed in 11.4 s, and again inside the network-less namespace.

**Real Android device:** the owner's Samsung Galaxy A54 (SM-A546E, Android 16).
- The test binary was cross-compiled for `aarch64-linux-android` in release mode from the `ca2000d9` sources.
- It ran from `/data/local/tmp` with airplane mode on: `airplane_mode_on=1`, no IPv4 address besides loopback, and a ping failed.
- `test real_articles_of_every_kind_read_offline_and_failures_are_contained ... ok`, in **2.24 s**.
- Airplane mode was turned off afterwards, with the owner's approval. The binary and its temporary folders were removed.

**Fixture tooling:** `scripts/fetch_rag_corpus.py --project <lang>wiki` now fetches from other Wikipedias. Slugs keep letters of any script, which names the Russian and Japanese files.

## CI

**`ca2000d9`:** five workflows passed, including [Android FFI bridge 47284041963](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47284041963) with `OK (70 tests)`.

[Pack inputs on Windows and macOS 47284041943](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47284041943) failed on Windows only:
- Every search assertion of `words_inside_chinese_japanese_and_korean_text_are_found` passed.
- The test then deleted its temporary folder while the catalog database was still open, which Windows refuses (`os error 32`).

**`0370c8c8`** closes both databases first. All six workflows passed on that exact head:
- [Rust workspace 47286928746](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928746), which runs `offline_matrix` and the CJK unit tests
- [Pack inputs on Windows and macOS 47286928566](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928566)
- [Platform shells 47286928717](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928717)
- [Android FFI bridge 47286928635](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928635), `OK (70 tests)`
- [Android Rust ABI qualification 47286928603](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928603)
- [Android record codec probe 47286928633](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47286928633)
