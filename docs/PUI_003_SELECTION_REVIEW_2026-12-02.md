# PUI-003 — review a selection before building (2026-12-02)

A category definition's Preview selection (PUI-002) is now a "Review before building" panel. It shows what a build would select, where the topic may leak, and what every pack includes or leaves out. All of it comes before anything is downloaded. Code: `a01fbd92`.

## What was built

- **Counts as a build would count them:**
  - The preview applies the definition's title rules: titles left out by name are removed, and named titles the categories did not select are added (matched against the dump when building).
  - "418 articles: 418 from 17 categories (+ N named, M left out by title) · redirects · disambiguation pages."
  - It still counts past the definition's own limit and says by how much.
- **Possible topic leaks:** `wiki_pack_builder::dump_categories::possible_leak` flags categories below a root that are probably not the subject itself. It never changes a selection.
  - Biographies: a word ending in -ists or -ians, such as Physicists, Mathematicians or Computer scientists.
  - People, media, places or organisations: winners, recipients, companies, television, films, by country, lists, templates, stubs and similar words.
  - Anything two or more levels below a chosen category.
  - The review lists flagged categories with articles, largest first, each with a reason and a **Leave out** button. Leave out saves the rule and previews again.
- **Leaving out a category:** definitions gained an optional `categories.exclude_categories`.
  - A left-out category is listed but never expanded, and its articles are not taken unless another category lists them.
  - Builds, previews and `wiki-pack resolve-definition` all honour it.
  - The wizard's Content step lists left-out categories with Include again.
  - Definitions without it hash exactly as before.
  - The CLI report and JSON show `left_out` and `possible_leak` for each category, plus a "Possible topic leaks" section.
- **Media and search policy:** stated in every review, with no setting to change it.
  - Every image, map, diagram and equation the selected articles show is downloaded, checked and packed. This cannot be turned off, and an article whose images cannot all be fetched stops the build. That matches `render_dump_article`, which fails the article on any image it cannot fetch or verify.
  - Audio and video are not packed; they play online, on demand.
  - Search uses the pack's title index. The optional semantic index for chat is built on the device when used, never part of the pack, and never required (ADR 0010).

## Seen in the running app

Desktop dev build on a virtual display, with a separate data folder and the real simplewiki 2026-11-01 tables; the definition was Physics at depth 1.

- **First review:** "447 articles: 447 from 17 categories · 2 redirects resolved · 1 disambiguation page" and "No category looks off the topic", although Physicists (29 biographies) was selected. That led to the -ists/-ians rule.
  - The dev app had to be restarted to pick up the change: `tauri dev` does not watch the shared workspace crates.
- **After the rule:**
  - Possible topic leaks listed "Physicists — 29 articles, level 1: about people (biographies) rather than the subject", with Leave out.
  - Clicking it saved `exclude_categories: ["Category:Physicists"]`, and the review updated to 418 articles with no leaks left.
  - The policy section and the grouped warnings were shown.

## Tests

- Resolver:
  - `a_left_out_category_is_not_expanded_and_its_articles_are_not_taken`: Lever, only in Mechanics, goes; Force, also in Physics, stays; the warning is "Left out category"; leaving out nothing equals the plain resolve.
  - `likely_topic_leaks_are_pointed_out_without_changing_the_selection`: people, media, biography and depth-2 cases flagged; roots, Mechanics, Lasers and "Peoplehood" not flagged.
- Workspace: title rules and left-out categories applied in the preview (`Lever` left out by title, `Moon` named, `articles() == 2`; Mechanics left out).
- Frontend:
  - `exclude_categories` round trip in native field order, and absent when empty;
  - leak listing order, without hidden, left-out or empty categories;
  - the policy statements.
- Totals: 1,572 Rust workspace tests, 67 desktop, 149 frontend.

## CI

`a01fbd92`: [Rust workspace 46947846912](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46947846912), [Platform shells 46947846887](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46947846887), [Desktop Windows and macOS 46947846947](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46947846947), [Desktop launch smoke 46947846926](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46947846926) and [Android FFI bridge 46947846921](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46947846921) (`OK (64 tests)`) passed.

## Not yet

- **Leak flags are a word heuristic:** an off-topic category with a neutral name at depth 1 is not flagged; the full category list stays in the review for that.
- **Building from the app:** starting the build from the review, with its estimate and progress, is PUI-004.
