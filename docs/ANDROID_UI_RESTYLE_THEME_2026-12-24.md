# Android restyle: theme and shared buttons (2026-12-24)

The owner chose this look from mockups. This records the foundation that the
screens build on: the colour roles, the buttons and the shared surfaces, all
in `android/app/src/main/java/org/foundationlibrary/reader/`.

## Colour roles (`ReaderTheme.kt`)

Screens use roles, never hex values. The schemes keep their old names,
`InkAndPaperLight` and `InkAndPaperDark`.

| Role | Light | Dark | Use |
|---|---|---|---|
| `background`, `surface` | #FAFAF8 | #0B0B0D | page chrome |
| `onSurface` / `onSurfaceVariant` | #111113 / #5F5F66 | #F5F5F3 / #A3A3AB | text / secondary text |
| `outlineVariant` / `outline` | #E4E4E0 / #87878D | #36363D / #6C6C74 | hairlines / control outlines |
| `surfaceContainerLowest` | #FFFFFF | #141417 | cards |
| `surfaceContainerHigh`, `Highest` | #EEEEEA, #E8E8E4 | #18181C, #1F1F24 | tracks, wells, bars |
| `primary` / `onPrimary` | #111113 / #FFFFFF | #F5F5F3 / #111113 | main button |
| `primaryContainer` / `onPrimaryContainer` | #141417 / #FFFFFF | same | the dark hero card |
| `tertiary` / `onTertiary` | #B4233C / #FFFFFF | same | accent **fill** only |
| `tertiaryContainer` / `onTertiaryContainer` | #F6E4E7 / #8E1B2F | #2A1519 / #E6A3AE | accent tint, accent **text and icons** |

Crimson is under 3:1 on the dark surfaces, so it is never used there as text
or as a lone icon; `onTertiaryContainer` is.

Headline and title text styles are now Inter, semibold with tight tracking
(they were Literata). The app's screens used `titleLarge` and `titleMedium`
only for interface headings and for search result titles. Article text is
styled by the page itself and is unchanged, as are `reader_colors.xml` and
`ReaderBack.kt`, which hold the article page's paper colour.

## Buttons (`AppButtons.kt`)

| Button | Face | Smallest height |
|---|---|---|
| `InkButton` | near-black (dark theme: white) | 54 dp |
| `AccentButton` | crimson; at most one per screen | 54 dp |
| `PaperButton` | neutral | 50 dp |
| `HeroButton` | translucent, for the hero card only | 54 dp |
| `TintButton` | accent tint, 12 dp corners | 44 dp (48 dp touch) |
| `DangerButton` | neutral, red outline, bin, error-coloured label | 50 dp |
| `LinkButton` | text and chevron | 48 dp |

All but `LinkButton` share one drawing: a vertical gradient, a 1 dp rim, inner
top and bottom lines, a platform shadow, an inset well behind a leading icon
(not on `TintButton`), and a 100 ms press that moves the face down 1 dp,
darkens it and drops the shadow. The ripple is kept. Disabled buttons are
flat with a dashed outline.

The focus ring is now edged in `onPrimary`, so that it shows on the dark hero
card in the light theme.

`AppSurfaces.kt` has `AppCard` and `HairlineDivider`. `SettingsMenu` moved to
`SettingsMenu.kt`.

The launcher icon changed colour only: near-black spines, one crimson.

## Differences from the mockup

- `TintButton` labels are not in capitals. Compose cannot capitalise a
  caller's text in drawing only, and Inter as bundled has no small capitals.
- Inter is bundled up to semibold, so the mockup's 700 weights are 600.
- `outline` is #87878D, not #8A8A90, to keep 3:1 on `surfaceContainerHigh`.
- The shadow is Android's elevation shadow, not the two CSS shadows. Its
  colour (the crimson glow) needs Android 9; older phones show grey.
- Dark `outlineVariant` is #36363D, not #27272C, which could hardly be seen
  in screenshots, and the dark secondary rim is #3A3A42 to match.
- The secondary face's lower colour in light is #F1F1EE as in the mockup;
  there is no hover brightening.

## Checks

`ThemeContrastTest` and `ButtonFaceContrastTest` compute label contrast over
both schemes and every shade of every face. `AppButtonsTest` checks roles,
heights, the 48 dp touch height and a dialog's buttons at twice the font size
on a 320 dp screen. The `@Preview`s are in `AppButtonsPreview.kt`.

## Not verified

Nothing has been seen on a phone or in an emulator, and the instrumented tests
were not run. The buttons were looked at only as Robolectric renderings (light
and dark; enabled, pressed, disabled), which leave out the shadows. Look first at: the shadows and inner lines in both themes; the
press; the focus ring with a keyboard; buttons side by side at large font
size and in dialogs; a right-to-left layout; and, in the dark theme, the join
between the new #0B0B0D chrome and the article page's #1B1D21.

## After the fourth device look (Galaxy A54 held sideways, 2026-12-24)

- `LinkButton` and the disclosure buttons have no start padding, so their words
  sit on the same edge as the text around them.
- Checked by temporary Robolectric renderings at 784 by 360 dp and 384 by
  800 dp, light and dark, and the page HTML in headless Chromium. Not seen on
  the phone.
