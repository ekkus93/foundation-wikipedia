# REM-016.3 desktop accessibility: keyboard, focus, names, contrast, widths, large text (2026-12-21)

Scope: the desktop part of REM-016.3. Colour contrast of the palettes and reduced motion were already covered in [REM_016_3_CONTRAST_AND_MOTION_2026-12-20.md](REM_016_3_CONTRAST_AND_MOTION_2026-12-20.md). The REM-016.3 checkbox stays unticked: Android items and live assistive technology are still open.

## Method

- **Automated (runs in `npm run build`):** `check-accessibility.mjs` over the real `styles.css`; new `focus.test.mjs`, `tabs.test.mjs`, `names.test.mjs` and `zoom.test.mjs`. The focus, tab-key and contrast rules are tested as logic. The wiring into components is checked by reading the source, not by rendering React.
- **Visual and keyboard, headless (one-off, not in CI):** the built front end in headless Chromium with the native commands replaced by fixed test data, driven at 1280×800, 640×400 (1280×800 at 200%) and 320×640, light and dark. No real app data was read or written. Chromium is not the Linux app's engine (WebKitGTK), and the data was synthetic.
- **Real app (one-off):** the debug build (WebKitGTK) on a private X display with every user folder in a scratch directory and no packs installed. Keyboard only: opening the Pack Builder, arrowing along its tabs, choosing a topic tile and the focus that follows (visible at each step). Ctrl `+` five times gave 200% with the layout reflowing and nothing off to the side; Ctrl `0` was sent afterwards.

## Checked, by screen

| Screen | Checked | Result |
|---|---|---|
| Reader, tabs, search, Work offline switch | contrast, 320 px and 200% overflow, labels | dark notice button failed; no horizontal overflow |
| Action button and speed dial | focus order, Escape, names | pass |
| Settings › Wikipedia & Offline Data (pack list, import review, trust status, remove) | focus after each action, names, dark, 320 px | focus failures; trust status name |
| Settings › Storage, General, Privacy, Advanced, About | names, overflow (Storage) | pass |
| Settings › AI Assistant, History & Saved Content | confirmations, names (source reading) | focus failures; one unnamed group |
| Pack Builder (tabs, definition wizard) | tab keys, field edges, light/dark, 640 and 320 px | tab keys and field borders failed |
| Pack Builder review, build, export, My Packs | names and focus (source reading only; not rendered with data) | covered by the view-level focus fix |
| Article chat (window, review, citations) | focus on open, Escape, names | focus, Escape and citation name failed |
| Image viewer / zoom | focus, Tab, Escape, after zoom buttons | Escape lost after "Fit" |
| Audio/video player, link and playback confirmations | Tab, Escape, focus return (source reading; not rendered) | failed |

## Failures found and fixed

1. **Dark theme: the notice's dismiss button was invisible** (white "×" on lavender). It now takes the notice's text colour.
2. **Pack Builder text fields had a faint edge** (1.18:1 light, 2.28:1 dark; 3:1 needed). They now use the muted ink colour, as other fields do.
3. **Focus fell to the page body** whenever the focused control was removed or disabled: Remove…, Cancel, Import, busy buttons and the like. In the image viewer, "Fit" or "Zoom out" at the limit then left Escape doing nothing and let Tab leave the dialog. Now: focus stays in the view and returns to a button once it is enabled again; confirmations focus Cancel; cancelling a pack or old-pack removal returns to the button that asked; the import, download and chat request reviews take focus.
4. **Pack Builder tab lists** were five (and three) separate tab stops with no arrow keys and no link to their panel. Now one tab stop, arrows and Home/End, `aria-controls`/`aria-labelledby`.
5. **Article chat** did not take focus when opened and had no Escape. **Audio/video player** let Tab out of its modal dialog and did not give focus back. **Link and playback confirmations** ignored Escape.
6. **Names:** the trust status, saved AI destination and player time carried an `aria-label` on an element with no role, which assistive technology may drop; a citation button's name did not contain its visible "[1] Section" text (WCAG 2.5.3).
7. **Text could not be enlarged.** Sizes are in pixels and the window did not zoom. `zoomHotkeysEnabled` is now on (Ctrl/Cmd with `+`, `−`, `0`, or Ctrl with the wheel; up to 1000% on Linux and macOS), with the single added permission `core:webview:allow-set-webview-zoom`.

## Open

- **Live assistive technology** (Orca, NVDA, VoiceOver): not tried. In particular, whether status messages that appear with their text already in them are announced, and how the reader tab row (a tab list that also holds Close and New tab buttons, which ARIA does not allow) is read.
- **WebKitGTK with real packs, WebView2 and WKWebView:** apart from the Pack Builder steps above, the focus changes were driven only in Chromium. Dialogs, the chat, the image viewer and the player were not exercised in the real app.
- **Zoom while focus is inside the article frame:** the zoom keys are heard by the app's own page only, so they are not expected to work there. Zoom is not remembered between launches.
- **Images that are not links** in an article cannot be opened in the viewer by keyboard (linked images, the usual Wikipedia form, can, by reading the script).
- **Narrow windows:** nothing scrolls sideways at 320 px, but the reader keeps a wide right margin for the action button, leaving a narrow column.
- **Android:** rotation, dynamic colour, touch targets and the same page/tab/scroll/chat on Settings return are not part of this record.

## CI

Exact head `0a6b6a626327a23b7f50596ce2c4c6ac54039245`: all four workflows passed. Rust workspace 50930945967, Desktop launch smoke 50930945978, Desktop Windows and macOS 50930945989, Platform shells 50930945983. It contains `6556aabe`, whose nine workflows also passed (see `REM_017_3_FIRST_SEARCH_WARM_2026-12-21.md`).
