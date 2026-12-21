# REM-002.5: editing links are removed from offline articles (2026-12-21)

## What was wrong

On the A54, the cs-24 pack's "KeePassDX" article (revision 1359376000) showed the infobox's "Edit this at Wikidata" pencil as a broken image on a white box (see `REM_002_5_BUILD_OUTPUT_INSTALL_2026-12-21.md`). The pencil is a link to wikidata.org with an icon from upload.wikimedia.org, which a pack does not hold. Wikipedia's other editing affordances (`[edit]` section links, "Edit links") are equally useless offline.

## What was changed

`crates/wiki-source/src/edit_links.rs` removes, as whole elements (including their nested icon images), any element whose class is `penicon`, `wikidata-link`, `mw-editsection`, `mw-editsection-like` or `wb-langlinks-edit`, and any `<a>` titled "Edit this at Wikidata". An element that is never closed is left alone. Article content, images and other links (including other wikidata.org links) are not touched; `noprint` is not removed.

The step runs on the output of the sanitiser in all three shared sanitisers in `reader_document.rs`: `sanitize_online_article_html` (used when the builder and the online reader store HTML, so new packs never contain the links), and `sanitize_article_html` and `sanitize_pack_article_html`. The pack sanitiser also runs every time either app opens a pack article (`OfflineLibrary::open_page_for_display` in `wiki-ffi`, used by Android and desktop), so packs already installed are fixed without a rebuild. No `wiki-ffi` export changed, so the Kotlin bindings are unchanged.

## Tests

- `reader_document::tests::editing_affordances_and_their_icons_are_removed_by_every_sanitiser` (committed failing first): the infobox pencil, the section `[edit]` link and the icon are gone from the online, plain and pack sanitisers; the value, heading and text stay.
- `edit_links::tests`: the pencil goes with its icon while the neighbouring cell and logo image stay; nested section-edit and "Edit links" spans are removed whole; a bare edit anchor goes while an ordinary Wikidata link, `noprint` and a look-alike class stay; an unclosed element removes nothing.

## CI

Exact head `87d8a03bc0e8cabea225eb863d21a26b56f3643d`: Rust workspace 50881968168, Android FFI bridge 50881968231 and Platform shells 50881968105 all succeeded.

## On the A54

A debug build of the side-by-side test app (`org.foundationlibrary.reader.remtest`) made from `87d8a03b` (native library rebuilt; APK SHA-256 starts `c03acd09e0de7eda`) was installed over the earlier one, keeping its library. The cs-24 pack was not reinstalled or rebuilt. Opening "KeePassDX" (revision 1359376000, offline copy) now shows the infobox with no broken image or white box: Developer, Release, Available in, License, Website and Repository rows are intact. The real app was not touched; it gets the fix with its next release build.
