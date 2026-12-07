# MOBPACK-002: search and read across every installed pack (2026-12-07)

## The gap

The enwiki maths series is 69 packs (PACK-005), and the A54 can now import a folder of them at once (`MOBPACK_002_FOLDER_IMPORT_2026-12-07.md`). But the shared library read only the **active** pack. Search, opening an article, following an article link, images, article chat, citations and the "offline status" label all went through it. With 69 packs, a reader would have to guess which pack holds an article and activate it first. A link from one pack into another (for example *Right angle* → *Hypotenuse*) said the article was not in the pack. The owner asked for cross-pack search (2026-12-07).

## The change

The shared `OfflineLibrary` (`crates/wiki-ffi/src/android.rs`, used by both the Android app and the desktop) now treats every installed pack as part of one library.
- **Lookup order:** the active pack first, then every other installed pack in ID order. The active pack still matters, but only as the preferred copy when two packs hold the same article.
- **Search** covers every pack:
  - Each pack ranks its own articles with its full-text index. The new `search_ranked` (`wiki-store`) returns each hit's BM25 rank without reading the article.
  - The lists are merged: a title equal to the query (case and spacing ignored) first, then by rank, then by lookup order.
  - An article in several packs is listed once, from the pack it opens from.
  - Only the hits that make the final list are read from their catalog and checked, so 69 packs do not mean 69 × 20 article reads.
  - Saved articles follow, as before.
- **Each hit now names its pack:** `SearchHit.snapshot_id`, empty for a saved article. The Android results list shows it under the title ("In enwiki-maths-12", or "Saved article").
- **Opening an article, following a link, the offline status label, article chat, cited passages and article vectors** all take the article from the first pack in lookup order that holds it.
- **Images** are looked for first in the pack the last article came from, then in the others, then in saved articles. Each image is still re-hashed on every read.
- **Each pack is opened once and kept open:** verifying a pack's shards and search index is the slow part. Installed packs are immutable, so after the first use the library keeps it open. A pack is verified without holding the library's lock, so verifying one pack does not hold up reading another.
- **Packs are verified several at once, and early:**
  - The new `prepare_packs` verifies every pack not yet open, on up to 8 threads.
  - The Android app starts it in the background when the library opens, and logs `Prepared N offline packs in T ms`.
  - Search calls it too. A second call waits for one already running instead of verifying the same packs again.
  - An article lookup tries the active pack alone first, and prepares the rest only if the active pack does not hold the article.
- **Activating a pack still re-verifies it on disk**, even if it is open. This keeps an existing behaviour: an app update that changes a pack's format is refused at activation. The test `an_app_update_keeps_packs_and_state_and_names_other_formats` caught this during the change.
- **A pack that fails to open** (damaged, or another format version) is left out of library-wide lookups instead of failing them, and stays left out until it is removed. If the active pack fails, the error is reported as before.
- **Removing a pack** closes it and forgets it.
- **Unchanged when no pack can be read:** a link still answers `NotInstalled`, and search with no saved articles answers `NotInstalled`, as before.
- **Android wording:**
  - the search chip says "Offline packs";
  - offline search is the default when any pack is installed, not only when one is active;
  - "not found" messages say "your offline packs";
  - an install says "Its articles are now in offline search" instead of asking the person to activate it;
  - the offline status label says "part of an installed pack".

## Timing with the real maths series

All 69 maths packs (29,352 articles) were installed into a scratch library on the build computer, with the library on the USB microSD card. A release build of the shared library was used (`tmp/crosspack-bench`, not committed). Installing them confirmed that every pack passes the installer, once the JPEG fix in `MOBPACK_002_ICC_PROFILE_JPEG_2026-12-07.md` was in.

| Step | Time |
|---|---|
| Install 60 packs (01–09 were already installed) | 993 s |
| Opening one pack (enwiki-maths-05, cached): shard hashes / index membership / FTS audit | 0.19 s / 0.40 s / 0.40 s |
| First search after start, packs opened one at a time | 57–67 s |
| First search after start, packs opened in parallel (`prepare_packs`) | 29–36 s |
| Every later search ("fourier transform", "prime number", "group theory", …) | 0.06–0.20 s |
| Opening the top hit / reading all its images | 0.002–0.07 s / 0.003–0.08 s |

Results are sensible. "hypotenuse" lists *Hypotenuse* (pack 06) first, "fourier transform" lists *Fourier transform* (pack 05), and "group theory" lists *Group theory* (pack 05).

**Why the first search is slow:** opening a pack repeats the full verification that activation always did. It decodes all ~500 articles to check the search index against them, and it audits a scratch copy of the FTS index (`VACUUM INTO` in the library's own directory). That audit is disk-bound, which is why 8 threads give only about a 2× speed-up on the USB card. The phone's library is on internal storage unless moved, so it should be faster there, but it is **not yet measured on the A54**. The app's log line will give that number.

**Not changed:** the full check still runs every time the app starts. Recording a pack as verified once, instead of re-checking it each start, would make the first search fast. But it changes the fail-closed model, so it is the owner's decision.

## Tests

- **`crates/wiki-ffi/tests/cross_pack.rs`** (new, 3 tests):
  - `search_and_reading_cover_every_installed_pack`, with two packs:
    - preparing opens both packs, and a second call opens nothing more;
    - with no pack active, search finds both packs' articles;
    - the exact-title match from the other pack comes first;
    - with one pack active, the other's article opens, and a link from the active pack resolves into it;
    - its offline status is "pack owned";
    - an article in both packs is listed once, from the active pack, and that copy opens. Switching the active pack switches the copy.
    - A removed pack's articles are gone, and the limit still holds.
  - `an_image_is_read_from_the_pack_its_article_came_from`: an inactive pack's article opens with its image readable, before and after reading an active-pack article.
  - `a_damaged_pack_is_left_out_of_search_unless_it_is_the_active_one`: an inactive pack with a corrupted shard is not opened by preparing, and is skipped by search and open. Activating it still fails, and the active pack stays as it was.
  - With lookups limited to the active pack again, the first two tests fail.
- **Unit test** `ReaderLinksTest.anOfflineResultSaysWhichPackItIsIn`.
- **Instrumented test** `CrossPackSearchTest.anArticleOfAnInactivePackIsFoundOpenedAndDrawn`, on the real Rust library: with the sample pack active, a search finds the image pack's *Right triangle* and names its pack, and the article opens with its PNG readable. CI's expected count is now `OK (75 tests)`.

Local checks:
- `cargo fmt`, `cargo clippy -D warnings` and `cargo test --workspace` (1,647 passed);
- the desktop `cargo check` and `cargo test` (68 passed), before the parallel preparation was added. The desktop build cache was then deleted to free disk space, at the owner's request, so the final desktop check is CI's;
- `gradle :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug`.

## A Windows gap: removing a pack that is kept open

On `ebb4bb9f`, six workflows passed, including [Android FFI bridge 47811112997](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47811112997) `OK (75 tests)`, which ran `CrossPackSearchTest`.

[Pack inputs on Windows and macOS 47811113069](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47811113069) **failed on Windows** with `Storage` from `remove_pack`, in three tests:
- `deeply_nested_and_huge_article_html_does_not_crash_the_reader`;
- `raster_polyglots_with_valid_headers_are_only_ever_served_as_images`;
- `identical_images_are_stored_once_and_survive_removing_another_pack`.

Before, activating another pack closed the previous one. Now every pack is kept open, and Windows cannot delete files that are open. **The fix:** `remove_pack` closes and forgets the pack first, then removes its files. If the removal is refused (the pack is active), the pack is simply reopened when next used.

## CI

**`64bde0f1`** (exact head, with the Windows fix), all five workflows passed:
- [Pack inputs on Windows and macOS 47814206782](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47814206782), which ran the three tests that had failed on Windows;
- [Rust workspace 47814206773](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47814206773), which ran `cross_pack.rs`;
- [Platform shells 47814206639](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47814206639);
- [Android Rust ABI qualification 47814206903](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47814206903);
- [Android FFI bridge 47814206793](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47814206793) `OK (75 tests)`, on a re-run of the same commit.
  - The first attempt failed only `ReaderRestoreUiTest.recreationReturnsToTheSameArticleAtTheSameScrollPosition`, which timed out after 30 s waiting for the restored scroll position. That test is already recorded as timing-sensitive (`QA_002_PERFORMANCE_BUDGETS_2026-12-03.md`), and the emulator again logged `Unable to connect to adb daemon on port: 5037` at start-up.
  - It passed on `ebb4bb9f`, which has the same Android code.

The JPEG fix: **`f8701d83`** (exact head) passed all six of its workflows. `92803d3a` failed clippy in Rust workspace (a collapsible `if`), which `f8701d83` corrects (`MOBPACK_002_ICC_PROFILE_JPEG_2026-12-07.md`).
