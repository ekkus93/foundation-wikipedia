# MOB-004 — bookmarks and history for live Wikipedia pages on Android (2026-11-28)

Code: `ac6af4c2` (feature), `35025e7d` (test isolation).

## What changed

- **User state schema v5 (`wiki_store::user_state`).**
  - `bookmarks` and `history` gain a nullable `live_title` column: the title of a page saved or visited while read live from Wikipedia, which no pack can name later.
  - Pack pages and every existing row keep NULL.
  - A v4 database migrates in place, in the same transaction as the version bump.
  - The schema-shape audit expects the column from v5 on.
  - The persisted-value audit refuses a stored title that is empty, over 512 bytes or contains NUL, so the database refuses to open.
  - New writers `set_live_bookmark_for_generation(_at)` and `record_live_visit_for_generation` share the existing guarded statements (privacy generation, history consent); the old writers are unchanged.
  - Bookmarking the same page from a pack clears its live title and keeps its original saved time.
- **FFI (`ReaderState`).** `toggle_bookmark` and `record_visit` take an optional `live_title`. Each `SavedPage` reports `live_title` next to the pack `title`.
- **Android.**
  - The reader reports the page it shows (`ShownPage`), pack or live. Bookmarks and history use it: a live page is bookmarked and recorded with its title. Chat still uses only pack articles.
  - Settings › History & Saved Content lists a page by its pack title, or else its live title marked "Wikipedia online".
  - Choosing a saved page opens it from the pack when the pack has it (offline first), else live (`savedPageEntry`). With Work offline on, a live page says "Reading Wikipedia online needs Work offline to be off." and requests nothing.
- **Desktop.** No change: it reads the same store, and its 50 tests pass on the v5 schema.

## Tests

- **Rust:** `live_titles_migrate_round_trip_and_are_validated` covers:
  - v4 rows migrating with no title
  - a live bookmark and a live visit round-tripping
  - a pack save clearing the title but keeping the saved time
  - empty, NUL and over-long titles refused
  - a forged stored title refusing to open
- **Rust:** the existing migration tests, now also covering v5; the FFI tests for a live bookmark, a live visit and an empty title refused.
- **Kotlin unit:** `aSavedPageOpensFromThePackFirstThenLiveThenNowhere`.
- **Instrumented (CI too):** `aLiveBookmarkIsListedWithItsTitleAndOpensOnlyOnline`. A stored live bookmark is listed with its title and "Wikipedia online"; with Work offline on, choosing it shows the "needs Work offline to be off" message.
- **Instrumented live** (opt-in, `-e onlineLive true`): `aLivePageIsBookmarkedAndRecordedWithItsTitle`, on the A54.
  - It searched Wikipedia for "moon" and opened *Moon*.
  - The visit was recorded with the title "Moon", and bookmarking showed "Bookmarked “Moon”." with the title stored.
  - Choosing the bookmark in Settings reopened it live, and the bookmark action then read "Remove bookmark".
- **Test isolation (`35025e7d`).** A first, failed live run had left history switched on in the app's store. The bookmark test's stored position then survived, and two `ReaderRestoreUiTest` cases jumped to it on the A54. The restore tests now start with history off, Moon not bookmarked and history cleared, and put back the history choice afterwards. The live test's cleanup now runs in `finally`.
- **A54:** the full suite with the live tests passed, `OK (54 tests)`. The phone's app data migrated to schema v5 during these runs.

## CI

- On `ac6af4c2`: all six workflows passed, incl. [Android FFI bridge 46178371154](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178371154) (`OK (54 tests)`) and [Rust workspace 46178371244](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178371244).
- On `35025e7d`: all four passed:
  - [Android FFI bridge 46178839982](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178839982) (`OK (54 tests)`)
  - [Rust workspace 46178839928](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178839928)
  - [Android install smoke 46178839905](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178839905)
  - [Platform shells 46178839805](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46178839805)

## Not covered

- **Older apps.** A user-state database opened by this build is v5, and older builds refuse it as newer, as designed.
- **Desktop.** It does not write live titles; its bookmark list still shows page IDs.
