# REM-016 walkthrough on the A54 and the desktop app (2026-12-20)

This covers REM-016.1, REM-016.3 and REM-016.5 by hand in both apps, plus the desktop part of REM-017.4. It records what was seen, the defects found, and what was not checked. Screenshots were kept locally (not committed, because phone screenshots carry the status bar and notifications); each step below names what they showed.

## Setup

**Android**
- **Phone:** the owner's Samsung Galaxy A54 (`R5CW31AX4FL`), Android 17 (API 37), library on internal storage.
- **Build:** the side-by-side `.remtest` debug build from `fdb24363`, with its own library. The real app and its library were not touched.
- **Data:** `enwiki-earthspace-01` and its image volumes, copied from the build card, plus `enwiki-cs-01` and `enwiki-images-maths-01` for the import checks.
- **Chat:** the bundled on-device model `qwen3.5-0.8b-q4_0` ("Nothing is sent over the network").
- **Phone settings changed with the owner's approval and restored:** auto-rotate (restored to on, rotation 0) and font scale (restored to 1.1).

**Desktop**
- **Build:** release build (`tauri build --no-bundle`) from `fdb24363`, run on a hidden 1600×1000 Xvfb display with WebKitGTK and no window manager.
- **Data:** HOME and every XDG folder pointed into scratch; the real app folder was not created. No keychain, no API keys.
- **Packs:** `fixtures/synthetic/wpack/android-sample-v2.wpack`, plus a pack built in the app from a synthetic dump holding four real enwiki revisions from `fixtures/` (Hypotenuse, Pythagorean theorem, Pi, Prime number) and invented category and pagelinks tables.
- **Chat:** `Qwen3.5-0.8B-Q4_0.gguf` served by `llama-server` on 127.0.0.1, connected as an OpenAI-compatible local server.
- **Load:** the machine was busy (load average 13–18), so desktop timings are upper bounds.

## REM-016.1: pack builder in the running desktop app

| Step | Result |
| --- | --- |
| Import a `.wpack` | The review card read "Custom · integrity verified"; installing it gave "Installed android-sample. Its articles are now found by search." |
| Empty definition | "Categories: 1 to 64." was listed as a problem and Save stayed disabled. |
| Related-article rule, minimum 0 | Rejected: "the minimum number of topic articles linking must be 1 to 500". |
| Related rule without a pinned pagelinks table | Rejected: "Related articles need the dump's pagelinks table…" |
| Valid related rule (minimum 2, maximum 50), save, edit, reopen | Saved with the rule and six pinned table digests (checked in the saved file); the rule was still there on reopening. |
| Subcategory warning | "One level of subcategories can bring in loosely related categories…" |
| Import the dump and category tables | "Imported enwiki-2026-12-01; its SHA-256 matched." Table files must be named `enwiki-YYYYMMDD-*.sql.gz`. |
| Preview | "3 articles: 2 from 1 categories + 1 related. Nothing has been downloaded." Pi was listed as linked from 2 topic articles; Prime number (1 link) was correctly left out at minimum 2. |
| Estimate | 3 articles, the dump already local, sizes unknown until built, free disk shown, a download warning. |
| Build under Work offline | Disabled: "Turn off Work offline to build: building downloads from Wikipedia." |
| Build online | Progress per article, then "Built: 3 articles, 70 images, 8.2 MB in 2 pack files." and "Downloaded 10 MB besides the 287 bytes dump file". |
| Install the built packs | "Installed 2 packs (1 with articles, 1 image volumes)", the volume first; the pack listed 3 articles and "All its image volumes are installed." |
| Export | "Exported and verified the packs into …/export/fixture-triangles (8.2 MB)…"; the folder existed. |
| Offline search and open | "Pi" was found and opened from the built pack with its images, revision line and source URL. |
| Settings wording | Desktop wording in General, Appearance, AI, Wikipedia & Offline Data, Privacy and About (version 0.1.0). |

Not checked: a real Wikimedia dump and tables (done separately by the REM-013 builds), cancelling or resuming a build in the app, and a failed download.

## REM-016.3: accessibility, layout and returning from Settings

**Android (A54)**
- **Touch targets:** the bottom toolbar buttons are 48×48 dp. Inline links and reference markers (about 24 dp tall) are inline text, which the size rule exempts.
- **Rotation:** landscape reflows the article. Portrait → landscape → portrait comes back to the same paragraph. In landscape the search bar and toolbar take about 45% of the height (a follow-up, not a blocker).
- **Large text (font scale 2.0):** the reader, menus and Settings scale without clipping.
  - **Defect found and fixed:** each font change showed "Something went wrong with the offline pack." Android rebuilds the screen on a font change, Compose cancels the article's loading coroutines, and a handler that caught `Exception` treated the cancellation as a pack error.
  - **Fix (`caa4fdf4`):** all 54 broad handlers in the app now rethrow a cancellation first (`rethrowIfCancelled`). `CancellationIsNeverAnErrorTest` fails if a new handler misses it.
  - **After the fix**, on a fresh `.remtest` build: three font changes (2.0, 1.1, 2.0) showed no error and logged none.
- **Returning from Settings:** the same article and scroll position (screenshots identical apart from the clock), and the open chat conversation kept, with history on.
- **Not checked:** dynamic colour, and TalkBack (REM-016.4, needs the owner).

**Desktop**
- **Keyboard:** from the top of the page, Tab moves through Contents, the tabs, "+ New tab", the article, the edition picker, the search box and Search, each with a visible focus ring.
- **Themes:** Use system, Light and Dark; Dark covers the shell, Settings and the article, and survives a restart.
- **Large text:** the in-app "Large" article size works. Ctrl+plus does not zoom the webview.
- **Widths:** 700×500 (the minimum), 1000×800, 1280×800 and 1600×1000 all give one usable column with no sideways scroll.
  - **Defect:** at 700×500 with Large text, the floating ✦ button covers "Open exact title".
- **Returning from Settings:** the same tab, page scroll, in-article scroll and cited highlight. After changing Appearance the tab comes back but the in-article scroll does not, as the Settings text warns.
- **Not checked:** screen-reader and AT-SPI labels, measured contrast ratios, reduced motion, keyboard use inside Settings and the pack builder, several tabs each with a chat.

## REM-016.5: selected text → chat → citation → highlight, image zoom and restarts

**Android (A54)**
1. Open "103P/Hartley" offline from `enwiki-earthspace-01`; its image shows, in dark mode.
2. Tap the image: the viewer opens; a double-tap zooms. The viewer background is white in both themes.
3. Select text, then ⋮ › "Ask about this". The action is only in the overflow menu, not the main selection bar.
4. The chat sheet shows "Asking about: …" with a Remove button, a review step, and "Model qwen3.5-0.8b-q4_0 on this phone. Nothing is sent over the network."
5. The answer ("The comet was discovered by Malcolm Hartl…") cites [1]–[5]. Tapping [3] scrolls the article to that paragraph, highlights it, and lowers the sheet to a peek.
6. Another question ("How big is the nucleus?") was not shown: "The answer's citations did not match this article, so it is not shown." That is the citation check working; answer quality is the deferred REM-015.2.
7. **Restarts (history on):**
   - Force-stop, then reopen: the empty home page.
   - The system closes the app in the background, then return through Recents: the same article and scroll position.
   - The same, but reopened from the app icon: the empty home page.

**Desktop**
1. Open Pi from the installed pack and select text inside one paragraph. A selection across paragraphs is refused: "Select text inside a single paragraph."
2. The chat review step shows exactly what will be sent and where ("This will be sent to http://127.0.0.1:8089/v1, on this device…").
3. **The answer:**
   - The first try, with the model's thinking on, used its whole 1024-token limit thinking. It showed "The model refused the request or stopped before finishing an answer.", which is misleading for an answer that was cut off.
   - With thinking off, the answer came in about 30 s with citations.
4. **Citations:**
   - [2] jumped to the article and highlighted the passage.
   - [4] and [5] fell back to "The cited passage is shown at the top: its exact place in the page could not be found."
5. Image zoom under Work offline: the viewer opens at 100%; "+" twice gives 156%; Esc closes it.
6. **Restart:**
   - Theme, packs and settings were kept. The open tab was not.
   - Work offline came back off. That was fixed in `4565dbdc`: the choice is now remembered, as on Android.

**Desktop AI settings under Work offline.** Chat with a saved localhost server already worked offline (`chatAllowedOffline`), but AI Settings blocked discovering, testing and saving even a localhost server, saying "Localhost and LAN connections are disabled". It now follows the same rule as chat: under Work offline a server on this computer can be reached, and only a LAN server is blocked (`1cfb1099`).

## REM-017.4: desktop startup

Release build, same setup as above, a small library (2 packs, 5 articles), warm file cache. Times are seconds from process launch; the screenshot polling adds 0.1–0.3 s, so the last three columns are upper bounds.

| Run | Window mapped | Search form drawn | "Pi" submitted | First result shown |
| --- | --- | --- | --- | --- |
| 1 | 0.172 | 1.564 | 2.171 | 3.042 |
| 2 | 0.238 | 1.600 | 2.185 | 2.993 |
| 3 | 0.177 | 1.570 | 2.143 | 2.887 |
| 4 | 0.200 | 1.667 | 2.224 | 2.603 |
| 5 | 0.165 | 1.557 | 2.134 | 2.495 |
| 6 | 0.192 | 1.551 | 2.195 | 3.072 |

- **Host:** AMD Ryzen 7 5825U (8 cores, 16 threads), 27 GB RAM, Debian with kernel 6.12, NVMe, Xvfb software rendering, load average 13–18.
- **Reading:** the window appears in about 0.2 s, the app is usable in about 1.6 s, and the first search result appears about 2.5–3.1 s after launch.
- **Not covered:** a large library, a true cold cache, an idle machine.
- **The release-APK half** is in `REM_017_2_A54_FULL_LIBRARY_2026-12-20.md` (cold start to first frame, median 0.66 s).
- **Still open for REM-017.4:** continuing device and host CI checks.

## Defects and follow-ups

| Defect | State |
| --- | --- |
| Android: a screen rebuild (font size) showed a pack error | Fixed, `caa4fdf4`, CI passed |
| Desktop: Work offline reset on restart | Fixed, `4565dbdc`, CI passed |
| Desktop: AI Settings blocked localhost under Work offline | Fixed, `1cfb1099` |
| Desktop: ✦ button covers "Open exact title" at 700×500 with Large text | Fixed, `56a176d3` (the page keeps a right gutter; stylesheet test), CI passed; not yet seen in the running app |
| Desktop: raw LaTeX (`$\pi$`) in chat answers; "refused or stopped" shown for a cut-off answer | Fixed: TeX shown as readable text on desktop (`df16265f`; Android not yet); a cut-off answer now says it ran out of room on both apps (`3fbf67b8`). CI passed |
| Desktop: two of three citations fell back to "exact place could not be found" | Fixed, `a4bb64d8`: paragraphs with math, sub- and superscripts are now found. Of Pi's 166 paragraph blocks, all are located; the 4 fallbacks left are image captions and a side box. CI passed |
| Desktop: pack builder checkbox layout, "1 categories", a stale "five files" footer, a stale "Saved definition" notice | Open |
| Desktop: Settings opens at the article's scroll offset; Ctrl+plus does not zoom | Open |
| Android: "Ask about this" only in the ⋮ overflow | Fixed, `700d4236`: the reader shows its own "Ask about this" button while text is selected. Checked on the A54 test app (2026-12-21): the button appears with the selection, opens the chat with "Asking about: …" and hides when the selection is cleared. Samsung's bar ignored the request to show the menu item on the bar (`3104b541`) |
| Android: landscape chrome takes about 45% of the height | Fixed, `3104b541` and `f4fbd71d` (the search field keeps its own height; a 48 dp field clipped the query). Checked on the A54 test app: about 27% of the height in landscape; portrait unchanged. CI passed on both |
| Android: the image viewer is white in dark mode | Fixed, `392a85b5` and `86a944e4` |
| Android: Back with the chat sheet open leaves the article and keeps the sheet open; the sheet header clips its text at font scale 1.1; a white first frame at launch in dark mode | Open (found 2026-12-21, see `REM_016_3_CONTRAST_AND_MOTION_2026-12-20.md`) |
| Android: a start from the app icon after the system closed the app opens the empty home page | Open, by design so far |

## Qualification

- REM-016.1 and REM-016.5 are ticked on this record. The exact-head CI on `bd011b00`, the commit that added it, passed: Rust workspace and Platform shells.
- The fixes it names passed CI on their own heads: `caa4fdf4` (all 6 workflows, including the Android FFI bridge) and `1cfb1099` (all 4, including the desktop launch smoke and the Windows and macOS builds).
- REM-016.3 stays open: labels, measured contrast, motion and dynamic colour are not checked, and the ✦ overlap is not yet fixed.
