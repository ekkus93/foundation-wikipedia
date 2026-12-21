# REM-016.3 colour contrast and reduced motion (2026-12-20)

Scope: the contrast and motion parts of REM-016.3 only. Keyboard/focus, labels, widths/large text, rotation, dynamic colour, touch and Settings-return state are not covered here. The TODO checkbox stays unticked.

Method: WCAG 2.x relative luminance, `(L1+0.05)/(L2+0.05)`. Normal text needs 4.5:1; large text and UI component boundaries or icons need 3:1. Every ratio below is computed from the real source values by a test (see the end), not copied by hand.

**Result: no pair failed, so no colour was changed.** One motion gap was closed (the shared reader page had no reduced-motion rule).

## Shared reader page (`crates/wiki-source/src/reader_document.rs`, `STYLE`)

Used by both apps for every article. Variables as written in `:root` (light) and `:root.dark`.

| Pair | Light | Dark | Required | Result |
|---|---|---|---|---|
| fg on bg | #1f2430 / #fbf8f1 = 14.63 | #e8e4da / #1b1d21 = 13.29 | 4.5 | pass |
| fg on box | 13.17 | 11.80 | 4.5 | pass |
| fg on cite (unavailable-image note) | 13.00 | 9.87 | 4.5 | pass |
| muted on bg | #5a5f69 / #fbf8f1 = 6.04 | #a9a59c / #1b1d21 = 6.87 | 4.5 | pass |
| muted on box (notes, blockquote, infobox notes) | 5.44 | 6.10 | 4.5 | pass |
| muted on cite | 5.37 | 5.10 | 4.5 | pass |
| link on bg | #2f5a8a / #fbf8f1 = 6.71 | #9dbbe0 / #1b1d21 = 8.53 | 4.5 | pass |
| link on box | 6.04 | 7.58 | 4.5 | pass |
| link on cite (link inside a cited passage) | 5.96 | 6.34 | 4.5 | pass |
| accent on bg (cited-passage bar, dashed note border) | #a07a2c = 3.73 | #d6b26a = 8.39 | 3 | pass |
| accent on cite | 3.31 | 6.23 | 3 | pass |
| rule on bg (table/section dividers) | #d5cfc3 = 1.46 | #45474c | none | decorative only; text in tables does not rely on it |

## Android Compose theme (`ReaderTheme.kt`, `InkAndPaperLight` / `InkAndPaperDark`)

Checked: every `on*` colour on its role colour (primary, secondary, tertiary, error, and their containers, background, inverse surface); `onSurface`, `onSurfaceVariant`, `primary`, `secondary`, `tertiary` and `error` as text on all ten surface roles (background, surface, surfaceVariant, surfaceDim, surfaceBright, surfaceContainerLowest..Highest); `inversePrimary` on `inverseSurface`; `outline` against background, surface and surfaceContainer (3:1). That is 71 text pairs plus 3 outline pairs per scheme. All pass in both schemes; the lowest text pair is light `secondary` (#7A5C1E) as text on `surfaceDim`, 4.55. `outline` is #7C7F87 (light) and #8D8A84 (dark), both above 3:1 on the surfaces. Other hard-coded colours in the app Kotlin are white on black in the audio/video player (21:1) and black icon fills that are tinted at draw time.

## Desktop (`desktop/src/styles.css`)

Palette variables `--reader-*` for the light default, explicit dark and system-dark (the test also checks the system-dark block equals the explicit dark one).

| Pair | Light | Dark | Required | Result |
|---|---|---|---|---|
| text on bg / surface | 16.13 / 15.30 | 15.30 / 12.56 | 4.5 | pass |
| muted on bg / surface | #54595d: 7.09 / 6.72 | #c8ccd1: 9.99 / 8.21 | 4.5 | pass |
| link on bg / surface | #36c: 5.37 / 5.09 | #9dbbff: 8.44 / 6.93 | 4.5 | pass |
| text on hovered settings button (bg = border colour) | 13.64 | 6.72 | 4.5 | pass |
| search box and settings-button border (muted) on bg / surface | 7.09 / 6.72 | 9.99 / 8.21 | 3 | pass |
| floating-button icon, white on #4b3a8b | 9.22 | same | 4.5 / 3 | pass |
| speed-dial label #2a2156 on #ede6ff (hover #dcd0ff) | 11.97 (10.00) | same | 4.5 | pass |
| notice #202122 on #f1ebff | 13.88 | same | 4.5 | pass |
| AI settings button, white on #4b3a8b | 9.22 | same | 4.5 | pass |
| internet-use warning and offline error: #b32424 on bg / surface | 6.57 / 6.24 | #fd7865: 6.18 / 5.08 | 4.5 | pass |
| `.eyebrow` before override (#72777d on white) | 4.52 | n/a | 4.5 | the theme rule recolours it to muted (7.09), so the original value is never shown |
| dark `--reader-border` #54595d on bg (card/tab outlines) | n/a | 2.28 | none | decorative dividers, content inside is labelled text; not a control boundary |

## Reduced motion

- **Desktop app:** already honoured. `@media (prefers-reduced-motion: reduce)` sets `scroll-behavior:auto`, `transition:none` for everything, and the only keyframe animation (`.offline-article`, 160 ms fade) is declared only under `prefers-reduced-motion: no-preference`. The new Node test fails if a new `animation:` is added without that guard.
- **Reader page (both apps):** had no animation or transition, and the cited-passage jump (`scrollIntoView({block:"center"})` in the desktop frame script) has no `behavior`, so it is instant unless CSS asks otherwise. Gap closed anyway: `STYLE` now ends with `@media (prefers-reduced-motion:reduce){*{scroll-behavior:auto!important;animation:none!important;transition:none!important}}`, so future page animation or smooth scrolling cannot bypass the setting. Android WebView does not forward the OS animation setting as a media query, so on Android this block is inert; the page has nothing animated there.
- **Android Compose:** the chat sheet height (`ChatSheetFrame.kt`) already uses `snap()` when the animator duration scale is 0 (the "Remove animations" setting). The chat auto-scroll (`animateScrollTo` in `ArticleChatSheet.kt`) and any other Compose animation run on Compose's `MotionDurationScale`, which Compose on Android sets from the same system animator duration scale, so with animations removed they complete instantly. No code change.
- WebView scrolling to the saved position uses `scrollTo` (instant); the app has no `smoothScrollTo`, `ValueAnimator` or view animations.

## Tests that pin this

- Rust: `reader_document::tests::reader_text_colours_meet_wcag_contrast_in_both_themes` and `reader_stylesheet_honours_reduced_motion` (read the real `STYLE`).
- Android JVM: `ThemeContrastTest` (`lightSchemeMeetsWcagContrast`, `darkSchemeMeetsWcagContrast`, `contrastMathMatchesKnownValues`) over the real `InkAndPaperLight` / `InkAndPaperDark`.
- Node: `desktop/scripts/contrast.test.mjs` (in the `npm test` list), parsing the real `styles.css`; covers the palettes, hover, borders, fixed-colour components, warning text and the reduced-motion rules.

## Still needs a human on a device

- Android with bold text, the light theme, a cited-passage jump with Remove animations on, and the chat scroll. Not checked yet (see the A54 check below).
- Check Windows/macOS/Linux desktop with the OS reduce-motion setting on a real window; the CSS media query is tested by reading, not in a browser.
- Disabled-control colours (Material 3 uses 38% alpha, exempt from WCAG) and images/diagrams inside articles are not measured.

## A54 check with Remove animations and high-contrast text (2026-12-21, owner-approved)

- **Device:** SM-A546E, Android 17, font scale 1.1 (the owner's setting), dark theme. The real app ran the release APK from `86a944e4`.
- **Settings:** the window, transition and animator scales were set to 0, which is what "Remove animations" does, and `high_text_contrast_enabled` was set to 1. Afterwards all three scales were put back to 1.0 and the contrast setting was removed, which matches the values read before the test.
- **Steps:** home, offline search "Photosynthesis", open the article, open and close the image viewer, the ⋮ actions menu, and open the chat sheet.

**Worked**
- Every screen drew straight away with no stuck or half-finished transitions.
- System high-contrast text outlined the Compose labels: the search field, "Packs", the menu items and the chat sheet text.
- The article text inside the WebView is not outlined, because Android applies high-contrast text only to native text. The reader page's own measured contrast still holds.
- The image viewer opened on the dark background, with the diagram on its white backing.

**Found**
- **The first frame after launch was white** across the page area, under the dark toolbar, before the dark theme drew. It was seen once, on the first screenshot. This was with animations off; whether it happens with normal settings is not checked.
- **Back with the chat sheet open went back a page underneath it.** It left the article for the search results and kept the sheet open, which then said "Open an article from your offline pack first". Back should close the sheet first. This also happens with normal animation and contrast settings.
- **The chat sheet header clips its own text** at font scale 1.1. A two-line title ("Ask about "Aquatic photosynthesis"") covers the "AI settings" link under it, and the intro text is cut off mid-line above the Question field. This also happens with normal settings.
