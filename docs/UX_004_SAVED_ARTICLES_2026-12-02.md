# UX-004 — the Offline action and individually saved articles (2026-12-02)

Owner decision (2026-12-02): a separate saved-articles store beside the installed packs, not one-article packs (several active packs would change the single-active-pack model everywhere).

## What was built

- **Store** (`2b3df344`, `wiki_store::saved_articles`): each saved article is `saved/<project>.<page_id>/` with one record frame, `saved.json` (its SHA-256, revision, sizes) and, when it has images, a pack-format `media/index.json`. Image bytes go in the library's shared `media/` directory, so an image a pack already has is not stored twice. Saved articles count as image owners in the shared collector: removing a saved article keeps images a pack lists, and removing a pack keeps images a saved article lists. A save is staged under `staging/install-saved-*` (reclaimed after a crash), checked with the pack media rules (sanitised SVG, sniffed raster types, pixel caps) and the display limits, then published with one rename; a newer revision replaces the old one only once it is complete. Every read re-hashes the frame and checks its identity.
- **Saving** (`74d4ab2e`, `wiki_ffi::saved_offline`): the current revision is fetched over the app's own rustls client, extended to Wikimedia's media hosts with the curl transport's URL and `Accept` rules, and rendered with the pack builder's pipeline (`render_dump_article`). Progress reports bytes downloaded; cancelling or a network failure saves nothing and keeps an earlier copy. Interactive maps stay online only. `article_offline_status` reports In an installed pack / Saved offline / Cached only / Online only with a shared label and description; the reader (`open_page`, `open_reader_page`, `read_image`) falls back to saved articles when the active pack does not have the page.
- **Offline search** (`d21d8524`): found on the emulator that with no connection nothing led back to a saved article (history was off, and offline search covered only the pack). Offline search now also lists saved articles whose title contains every word of the query, with or without an active pack.
- **Desktop**: the Offline action (previously "not implemented yet") opens a panel with the status, Save offline / Update saved copy with progress and Cancel, Remove saved copy, Manage packs and the Work offline switch; Settings › Wikipedia & Offline Data lists saved articles with Remove.
- **Android**: the Offline action (previously a Work offline toggle) opens a bottom sheet with the same controls; Work offline is also in Settings.

## Tests

- Store: `a_saved_article_reopens_offline_with_its_images`, `pack_owned_and_saved_images_are_each_kept_while_anything_lists_them`, `a_newer_revision_replaces_the_saved_one_only_once_it_is_complete`, `unsafe_or_unreadable_articles_are_never_saved`, `a_damaged_saved_article_is_never_shown`, `interrupted_saves_are_reclaimed_like_interrupted_installs`.
- FFI, against a local TLS server replaying the recorded Hypotenuse replies and committed SVG originals: `a_saved_article_opens_offline_with_its_images_until_it_is_removed` (save, restart with no network, open, every image, offline search, remove) and `a_cancelled_or_failed_save_keeps_nothing_and_leaves_an_earlier_save`; `the_offline_status_names_pack_articles_and_online_only_ones` (host test with an installed pack).
- Desktop: `offlineArticle.test.mjs` (strict parsing, sizes, which actions a status offers, messages) and two native tests; Android: `OfflineArticleTextTest`.

## Seen on the emulator (debug build, 2026-12-02)

Live Hypotenuse (enwiki, revision 1388389784): the sheet said Online only; Save offline showed "Downloading the article and its images… 109 KB so far" with Cancel, then "Saved offline: 26 KB with 3 images · revision 1388389784. 574 bytes of images were already stored and not saved twice" (an installed pack had one image). Then airplane mode on the emulator, a fresh app process: offline search for "Hypotenuse" listed the saved copy, which opened as "Revision 1388389784 · offline copy" with its diagram drawn from local storage (accept: a saved article works offline after the temporary cache is gone). Remove saved copy returned the status to Online only and kept the pack's image. Airplane mode was turned off again.

## CI

- `74d4ab2e`: all eight workflows passed: [Rust workspace 46830514029](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46830514029), [Android FFI bridge 46830514031](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46830514031) (`OK (63 tests)`), [Desktop launch smoke 46830514291](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46830514291), [Desktop Windows and macOS 46830514304](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46830514304), Android install smoke, Android Rust ABI qualification, Android record codec probe, Platform shells.
- `d21d8524`: all five it ran passed: [Rust workspace 46831360277](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46831360277), [Android FFI bridge 46831360336](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46831360336) (`OK (63 tests)`), Android install smoke, Android Rust ABI qualification, Platform shells.

## Not yet

- The desktop panel has not been seen in the running app.
- Search results do not label a saved copy apart from a pack article of the same title; Android Settings has no saved-articles list.
- UX-004 depends on PACK-004, which is still open.
