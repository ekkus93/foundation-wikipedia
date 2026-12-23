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

## Real app, keyboard only (2026-12-23)

The debug Linux app (WebKitGTK) was driven by keyboard only in a virtual display (Xvfb with openbox), in a private network namespace and session bus, with `HOME` and every `XDG_*` folder in a scratch folder. Focus was read through AT-SPI and checked in screenshots. Data: the synthetic packs `android-images`, its image volume, `android-sample` and `android-sample-v2` from `fixtures/synthetic/wpack`, and a stand-in local model server on 127.0.0.1 that lists one model. Screenshots were not committed. One-off, not in CI.

| Area | Driven | Result |
|---|---|---|
| Action button and its menu | open, the four actions, Escape | pass |
| Settings | all nine categories and their controls; licences list; saving a local AI profile and its delete confirmation | delete confirmation failed |
| Pack install | folder and file import, review, Cancel, Install | Escape and focus return failed |
| Installed packs | remove confirmation, licence and credits panel | Escape failed; closing the panel lost focus |
| Reading a pack article | search, open, Tab into the article | focus not visible; heading not focused |
| Article chat | open, type a question, review card, Cancel, Escape | Cancel lost focus; Escape on the card closed the whole chat |
| Image viewer | open from a linked image, `+` `-` `0` and arrows, Tab, Escape | focus did not return to the image |
| Offline panel | open, Tab, Escape | pass |
| 700 px window at 200% (about 350 CSS px) | reader, action menu, chat | pass with the narrow layout below |

Not driven: the audio and video player and the outside-link question, because no test pack has media or a link outside Wikipedia.

## Failures found and fixed (2026-12-23)

Each has a test in `focus.test.mjs` or `readerLayout.test.mjs`, committed before its fix.

1. **Escape did nothing on confirmations and reviews.** Pack install review, image-volume download question, pack and old-pack removal, AI profile and hosted key deletion, history and reading-data deletion, saved chat deletion and the chat request review now treat Escape as Cancel. On the chat review and chat deletion, Escape had closed the whole chat window.
2. **Focus did not return to what opened them.** After Cancel, Escape or Install, focus is back on the button that opened the review or confirmation (once it is enabled again), and after closing a pack's licence and credits, on that button.
3. **Image viewer:** closing left focus on the article frame, so the next Tab went to its first link. The frame now focuses the link that was activated; the link and playback questions do the same.
4. **Focus was off screen in an article.** WebKitGTK scrolls only the article frame to its focused link, not the page around it. The frame now says when keyboard focus lands in it, and the page scrolls it into view. A mouse click does not move the page.
5. **An opened article's heading did not take focus:** it stayed on the tab panel, with nothing visible.
6. **Narrow windows:** at 500 CSS px and below, the 112 px side gutter for the action button is gone (16 px each side). The button is smaller and lies over the page, which has room to scroll the last lines and keyboard focus clear of it. The window is at least 700 px wide, so this width is reached by zooming.

Items 3 and 4 change the article frame's one script, so its hash in `readerLayout.ts` and `tauri.conf.json` changed. The frame's sandbox and policy are otherwise as before.

## Open

- **Live assistive technology** (Orca, NVDA, VoiceOver): not tried. In particular, whether status messages that appear with their text already in them are announced, and how the reader tab row (a tab list that also holds Close and New tab buttons, which ARIA does not allow) is read.
- **WebView2 and WKWebView:** not exercised.
- **Not driven in the real app:** the audio and video player, the outside-link and playback questions, the Pack Builder's review, build, export and My Packs views with data, and the history, reading-data, hosted-key, saved-chat, old-pack and image-volume download confirmations (their changes are covered by tests only).
- **Zoom while focus is inside the article frame:** the zoom keys are heard by the app's own page only, so they are not expected to work there. Zoom is not remembered between launches.
- **Images that are not links** in an article cannot be opened in the viewer by keyboard.
- **Android:** rotation, dynamic colour, touch targets and the same page/tab/scroll/chat on Settings return are not part of this record.

## CI

Exact head `0a6b6a626327a23b7f50596ce2c4c6ac54039245`: all four workflows passed. Rust workspace 50930945967, Desktop launch smoke 50930945978, Desktop Windows and macOS 50930945989, Platform shells 50930945983. It contains `6556aabe`, whose nine workflows also passed (see `REM_017_3_FIRST_SEARCH_WARM_2026-12-21.md`).

### Keyboard pass, 2026-12-23

- Head `1cd65e3829e51514b75da36c346c07a44d29f8cb` (fixes `e5dc8e7b`, `ad7cc779`, `265be92c`): Rust workspace, Desktop launch smoke and Platform shells passed; **Desktop Windows and macOS failed on Windows only** (runs 51388701663, 51388791620). The new narrow-window test split `styles.css` on `"\n"`; Windows CI checks it out with CRLF, so its `@media` lines ended in `\r` and never matched ("320 px: 152 px of side padding"). A test defect, not an app one: reproduced locally by converting the stylesheet to CRLF.
- Fix `d0226022` splits on `/\r?\n/`. Exact head `d02260222e864f4dd81a9fcac46a8f4af0be8937`: all passed. Rust workspace 51392005297, Desktop launch smoke 51392005259, Platform shells 51392005398, Desktop Windows and macOS 51392005338 and 51392003964 (hand-started).
