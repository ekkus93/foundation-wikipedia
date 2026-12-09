# Android reader redesign: layout, palette and fonts (2026-12-09)

On 2026-12-09 the owner tried the new Back and Forward buttons on the A54 and said the app "functionally works ok but the UI looks like crap". They asked to do the planned UI/UX work now. This records what they chose, what changed and how it was checked.

## What was wrong

A screenshot of the A54 (dark theme, font scale 1.1) showed these problems:

- **Header height:** at that text size, the title bar, the two source chips and the search row took about a quarter of the screen.
- **Search row:** the new ← and → buttons, the outlined search field and a blue "Search" text button were squeezed into one row.
- **Mixed colours in dark mode:** the bars were pure black, the article was navy (`#101418`) and the phone's three-button bar was a grey scrim. The app took its colours from the wallpaper (dynamic colour); the article stylesheet had its own Wikipedia-like colours.
- **Actions button:** it was a text-only floating button whose label filled it edge to edge, and it covered the article.
- **Fonts:** everything used the phone's default font, apart from Georgia for article headings.

## The owner's choices

They were asked three questions, with previews, and chose the recommended option each time.

1. **Layout: bottom toolbar.** A slim search bar sits at the top and hides while scrolling down. A bottom bar holds ← → bookmark ⋮ in thumb reach, and replaces the Actions button.
2. **Palette: "Library: ink and paper".** Warm paper and deep ink blue with a brass accent in light mode. Dark mode is a soft charcoal, not pure black, with warm off-white text. The same colours are used in the app and in the article pages.
3. **Fonts: Literata and Inter.** Both are bundled, so they work offline.

## What changed

### Palette (`ReaderTheme.kt`, `reader_document.rs`)

| Role | Light | Dark |
|---|---|---|
| Background | `#FBF8F1` | `#1B1D21` |
| Text | `#1F2430` | `#E8E4DA` |
| Links / primary | `#2F5A8A` | `#9DBBE0` |
| Accent (secondary) | `#7A5C1E` text, `#A07A2C` highlight | `#D6B26A` |
| Bars (surfaceContainer) | `#F1ECE1` | `#24272C` |
| Rules / outlines | `#D5CFC3` | `#45474C` |

- **Material 3 roles:** the app sets every role in its own light and dark schemes. It no longer takes colours from the wallpaper. The System/Light/Dark setting is unchanged.
- **Article stylesheet:** it uses the same colours. The cited-passage highlight now has a brass bar.
- **Welcome page:** it matches the new colours.
- **System bars:** they are see-through. The status bar shows the app's background and the navigation area shows the bottom bar's colour. The grey scrim behind three-button navigation is turned off (`isNavigationBarContrastEnforced = false`), and the bar icons follow the theme.

### Fonts

- **Literata** (opsz 12) is used for article text and headings, and for the app's display, headline and the two larger title styles. That includes the Settings headings and the article titles in search results.
- **Inter** (opsz 14) is used for everything else in the app. In articles it is used for tables, captions, infoboxes, the revision line and the licence section.
- **Files and size:** seven static, subset TTFs in `android/app/src/main/res/font`, 1.6 MB in total:
  - Literata Regular, Italic, Bold and Bold Italic;
  - Inter Regular, Medium and SemiBold.
- **Coverage:** Latin, Latin-1 and Extended-A/B, IPA, combining marks, Greek, Cyrillic, Latin Extended Additional, punctuation, super- and subscripts, currency, letterlike symbols, arrows and maths operators. Other scripts fall back to the phone's fonts, glyph by glyph.
- **Licences:** both fonts are under the SIL Open Font License 1.1. Their licence texts ship in the app as `res/raw/ofl_literata.txt` and `res/raw/ofl_inter.txt`, and Settings › About credits them (`FONT_CREDITS`).

#### How the article view gets the fonts

- **Security policy:** the article's Content-Security-Policy gains `font-src https://foundation.invalid`, for offline and live pages alike.
- **Stylesheet:** it names six files at `https://foundation.invalid/fonts/<name>`.
- **Serving:** the WebView client serves exactly those six names from the app's resources (`ReaderLinks.fontName`, `fontResponse`). Any other name, a query, a fragment, a port, another host or a main-frame load is refused.
- **Other readers:** a reader that does not serve the fonts, such as the desktop preview, falls back to Georgia and the system sans-serif.

#### Font sources

The fonts come from the `google/fonts` repository (`main`). The last commit on `ofl/literata` was `4e5f06dbb274a27ebe71ed54ea706b3ee40eabd9`; on `ofl/inter` it was `dbfdcd6cf817c18d0ea706577a40d9c490f2d821`.

| File | SHA-256 |
|---|---|
| `ofl/literata/Literata[opsz,wght].ttf` | `b41138c9373112f32abb589cc22e8674b06ed4048b0c513be922bdd26f274440` |
| `ofl/literata/Literata-Italic[opsz,wght].ttf` | `d483dfaeba9cbf4ce71d32a52ee65df82f7e35b15fff8d1011cdb242d1fcd465` |
| `ofl/literata/OFL.txt` | `8742963604cd89dc81437811a850018fc03b2bfad686d7422c8235967c87614e` |
| `ofl/inter/Inter[opsz,wght].ttf` | `29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031` |
| `ofl/inter/OFL.txt` | `5b9321a4298cfeb6b34354164a1c3afc3db114569984c502b9b35d988fd58c57` |

The static files were cut with fontTools 4.55.3:

- `varLib.instancer` pinned the axes: Literata at opsz 12, wght 400 and 700; Inter at opsz 14, wght 400, 500 and 600.
- `subset` kept all layout features and names, the Unicode ranges above, and a `.notdef` outline, and dropped hinting.

| Bundled file | Bytes | SHA-256 |
|---|---|---|
| `literata_regular.ttf` | 222,820 | `614e367340fdba53bee90cc66ae85784d305a55c3ab4ca719e31a347eaa4b5c1` |
| `literata_italic.ttf` | 215,980 | `d183be106282b5d2d46d72bb083e12f44688c86855b69148b671451ae437e697` |
| `literata_bold.ttf` | 227,760 | `db95e867f3d5eacd9bf597de168c0a8079ccd2e0a3d3898b4c69c6ef846f3752` |
| `literata_bold_italic.ttf` | 221,220 | `e30377e8d3c02fbf5c559776b6d0d6d2d057c952b79d45dc8f1f3e1cd4d5003f` |
| `inter_regular.ttf` | 243,216 | `3008e814ba9e6b4f8abdbb3b773edcd83e508deeaed73c010cf73dbd686cc11a` |
| `inter_medium.ttf` | 243,680 | `2176d5af5c01e8d09c8c959aabf57ccc97e713ba788f72d8b825aec8adb750fb` |
| `inter_semibold.ttf` | 244,332 | `619d195a0213947aa2540a711963c0a9be48c6dd4fec082fe4fd80668df571bc` |

### Layout (`ArticleReader.kt`, `ReaderBars.kt`, `MainActivity.kt`)

#### Search bar

- **No title bar while reading.** The title bar now appears only in Settings, where it holds "← Reader" and "← Settings".
- **One rounded field.** The search button sits at the start of the field and turns into the spinner while a search runs. "Packs ▾" or "Wikipedia ▾" sits at the end and chooses where to search. It replaces the two chips; Wikipedia is greyed out while Work offline is on.
- **Hiding on scroll.** The bar hides when an article is scrolled down and comes back on scrolling up or near the top. It always shows with search results and on a newly opened page.
  - It is not animated. An animated size change (`AnimatedVisibility` with expand and shrink) left the bar undrawn beside the WebView on the emulator, though it still took input.
  - At the very end of a page the bar does not change. Hiding it there makes the page taller, which moves the end up and would read as a scroll up.

#### Bottom bar

- **Contents:** ← and → (`ReaderControls`, kept up to date by the reader's history), a bookmark button (outline, or a filled brass bookmark when the page is bookmarked; "Bookmark" or "Remove bookmark") and ⋮ ("Open reader actions" or "Close reader actions").
- **Where it shows:** it is hidden in Settings and while chat is open. Its colour reaches under the navigation bar.
- **The ⋮ menu:** a rounded panel above the bar with Chat, Offline and Settings, each with an icon. A tap outside closes it, and Chat takes focus when it opens, as before.
- **Icons:** the bookmark, chat and download icons are drawn from Material path data (even-odd fill), because the core icon set lacks them and the extended set would add several megabytes.

## Tests

- **`fonts_come_only_from_the_bundled_files_at_the_reader_origin`** (Rust): the stylesheet names exactly the six bundled files under `https://foundation.invalid/fonts/`, and the document's policy carries `font-src` for that origin.
- **`onlyTheBundledFontsAreServedAtTheReaderOrigin`** (JVM): every bundled name is served. Another name (including `inter_medium.ttf`, which only the app uses), path traversal, a query, a fragment, an explicit port, http, another host, the media path, an empty name and a main-frame load are all refused.
- **Device tests updated for the new controls:**
  - the search button is found by its description "Search";
  - the source is chosen through the new menu (`chooseSearchSource`);
  - the bookmark is the bar's button;
  - the menu is opened with `openReaderActions`.

## Not covered

- Settings pages and dialogs only pick up the new colours and fonts; their layout is unchanged.
- The desktop preview gets the new article colours but not the fonts.
- Contrast was chosen with WCAG AA in mind (body text about 15:1, links about 6.6:1 in light mode) but has not been measured on the device. The accessibility test (`AppAccessibilityUiTest`) runs Google's Accessibility Test Framework on the reader, the menu and every Settings page in both themes.

## CI on `fac5b654`

All four workflows passed on the exact head `fac5b6541d68788f0ced4b2765867d4914ac8d65`:

- Rust workspace: https://github.com/ekkus93/foundation-wikipedia/actions/runs/48286652860
- Android FFI bridge (81 device tests): https://github.com/ekkus93/foundation-wikipedia/actions/runs/48286653004
- Android install smoke: https://github.com/ekkus93/foundation-wikipedia/actions/runs/48286652960
- Platform shells: https://github.com/ekkus93/foundation-wikipedia/actions/runs/48286653200. The first attempt failed while an Ubuntu package mirror was syncing; the re-run passed.
