# QA-001 — accessibility and visual fidelity (2026-12-03)

Code: `12da699e`, with follow-ups `53b8231e` and `c95c87e4`.

- **What was checked:** every main screen of both apps, in light and dark themes, in Android portrait and landscape and at the largest system font, and on the desktop at three window widths.
- **Android:** checked with Google's Accessibility Test Framework (ATF).
- **Desktop:** checked by reading the app's real accessibility tree (AT-SPI, what Orca reads) and by keyboard alone.
- **Regression checks:** what was found is fixed, and both apps gained checks that run in CI.

## Android

### The check

`AppAccessibilityUiTest` (instrumented) walks the real app with ATF enabled for every screen and every action:
- the reader showing an article;
- the open action menu;
- Settings, and each of its nine pages.

**Configurations:**
- It runs in four of them: light, dark, dark landscape and light landscape. That is 48 checked screens, and the test asserts the count.
- ATF checks labels, touch target size, text and image contrast, and duplicate or unlabelled controls.

**Subpage behaviour:** each Settings page must lead back to the page list, and Back from Settings must reach the reader again.

**Screenshots:**
- One screenshot per checked screen is saved where the CI workflow collects them (`android-ffi-bridge-evidence`).
- On a phone whose test package has no external cache, the app's cache is used instead.

**Safe on a real phone:** the test records and restores the active pack, the theme and the offline choice. It removes the sample pack afterwards unless it was already installed.

### Run on the owner's Galaxy A54 (SM-A546E, Android 16)

- **Normal font size:** passed, 48 screens in about 68 s. The 48 screenshots were reviewed.
- **Largest font (system `font_scale` 2.0, with the owner's approval):** passed after the fixes below, in about 70 s. The font scale was restored to the owner's 1.1.
- **After each run:**
  - the active pack (`simplewiki-sample-images`), the theme and the offline choice were as before;
  - the screenshots were deleted from the phone.
- **Not committed:** the A54 screenshots, because Settings › AI Assistant shows the owner's saved local model.

### Found and fixed

| Problem | Found by | Fix |
|---|---|---|
| Theme choices (Appearance & Reading) were 26–37 dp tall and announced without a selected state | ATF touch target check | `Modifier.choiceRow`: radio role, selected state, at least 48 dp. Used for every one-of-many choice (theme, AI provider and protocol, saved models, chat model, update check). |
| Switches separate from their labels: TalkBack read "Switch, off" with no name, and the label was not a target | Code review | `Modifier.switchRow`: the whole row is the switch, named by its text (Work offline ×2, Save reading history). The mobile-data rows already were; they gained the 48 dp minimum. |
| In landscape the Actions button sat under the side navigation bar | Landscape screenshots | The button column is padded by the horizontal safe-drawing insets. |
| The open action menu's buttons were transparent, and their labels collided with the article text | Screenshots | Opaque tonal surface with a small shadow. |
| At the largest font the "Offline pack" source chip was crushed to 27 dp wide | ATF, at `font_scale` 2.0 | The two source chips wrap (`FlowRow`). |
| At the largest font the top bar title was cut in half | Large-text screenshots | One line with an ellipsis; the page repeats its full name as a heading. |
| Text fields had no name for screen readers when empty and a password (the API key), or when scrolled partly off screen (Server address) | ATF on the CI emulator, where the AI page lays out differently | `Modifier.fieldName`: every text field is named with its label (search, server address, API key, model name, question) |
| After a search the keyboard stayed open, covering the results | The landscape runs | Searching closes the keyboard |
| "Activate", "Remove…" and "Licence and credits" did not say which pack | AT-SPI review on desktop, then code | Each is named with its pack (e.g. "Activate simplewiki-noble-gases"). |

**Reduced motion:** the only custom animation, the chat sheet's height spring, already snaps when the system's animations are off (`ANIMATOR_DURATION_SCALE` 0). Progress indicators follow the system setting.

**Known limitation: landscape with the keyboard open.** On a phone in landscape, while the on-screen keyboard is open, too little height is left. The source chips and the search field are compressed below 48 dp until the keyboard closes. The walk checks every screen with the keyboard closed, and checks are paused only while it types the search.

**Not done: a live TalkBack listen.** At the owner's choice it is recorded as an owner check, like MOB-003's. The automated checks cover what TalkBack reads (names, roles, states), not how it sounds.

## Desktop

### The live audit

- **Setup:** the Tauri app ran in a virtual display (Xvfb) with its own session bus and a scratch data folder (`tmp/pui002/data`). The owner's real app data was not touched.
- **Method:** `tmp/qa001/atspi_audit.py` read the accessibility tree through AT-SPI and listed every visible control with its role and name, flagging any without a name. The app was driven by keyboard alone.
- **Screens:**
  - the reader, start page and an offline article (Simple English *Argon*);
  - the open action menu;
  - Settings and all nine pages;
  - the five Pack Builder tabs and the Create Pack wizard.
- **Themes and widths:** light at 1280 px; dark at 1280, 1000 and 700 px (700 is the window's minimum width).
- **Result:** every screen had 0 unnamed controls. Nine read-only text items reported with WebKit's text role are not controls.

**Keyboard:**
- **Tab order** follows the visual order: top bar, contents, tabs, the search form, Work offline, the action button. Disabled buttons are skipped (Search and Open exact title with an empty field; Close tab with one tab).
- **Action menu:** Enter on the action button opens the menu with focus on Chat, the item nearest the button. Escape closes it and returns focus to the button.
- **Settings:** opening it puts focus on "← Return to article", and each page puts it on "← All settings".
- **Narrow windows:** at 700 px the contents column hides and the Settings categories wrap above the page.

### Found and fixed

| Problem | Fix |
|---|---|
| In dark theme the focus ring of the action button, its menu, the Settings list and Back was `#202122` on the `#202122` page (1:1, invisible) | Drawn in the theme's text colour (16.1:1 light, 15.3:1 dark) |
| The red "uses the Internet" chat label had a dark-theme colour only for the explicit Dark theme, not for System on a dark desktop | Same rule under `prefers-color-scheme: dark` |
| The search form was unstyled: labels ran into their controls ("Wikipedia editionEnglish▾Search articles"), and the fields had no focus ring | Label-and-control grid (stacked under 500 px), 40 px controls, theme colours and a focus ring |
| Opening an article left keyboard focus nowhere (the button that opened it was gone) | Focus moves to the article's heading, unless a control still has focus |
| Pack buttons did not say which pack | Accessible names with the pack ID (as on Android); the licence toggle reports whether it is expanded |
| "Pack Builder" wrapped onto two lines at 1000 px | `white-space: nowrap` |

### The regression check

`desktop/scripts/check-accessibility.mjs` runs in `npm test`, and so in CI. It checks the stylesheet in both themes:
- **Contrast:** WCAG text contrast of 4.5:1 for body, muted and link text on the page and on surfaces, and for the fixed colours (action button, menu items, notice, error text).
- **Focus rings:** at least 3:1 against the page, with any removed outline flagged.
- **System dark:** the theme tokens are identical to Dark, and every Dark-only recolouring also applies to System on a dark desktop.
- **Motion:** every animation is limited to `prefers-reduced-motion: no-preference`, and a `reduce` rule turns transitions and smooth scrolling off.

Its own tests (`check-accessibility.test.mjs`, 6 tests) prove it finds each kind of fault. Before the fixes it reported exactly the three stylesheet faults above.

## Results

- **Android:**
  - `AppAccessibilityUiTest` passed on the A54 at normal and the largest font size;
  - `testDebugUnitTest` and `lintDebug` passed;
  - `AppAccessibilityUiTest` also passed on an API 35 emulator configured like CI, with both hardware and software (`swiftshader_indirect`) rendering;
  - the full instrumented suite passed there (`OK (71 tests)`, before REL-002's test made it 72).
- **Desktop:**
  - `npm test`: 163 passed, with the stylesheet check;
  - `tsc` with unused checks clean;
  - the desktop Rust library: 68 passed.

## CI

**`12da699e`** (the fixes and both regression checks):
- The desktop workflows passed: [Desktop Windows and macOS 47291551409](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47291551409), [Desktop launch smoke 47291551243](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47291551243), [Platform shells 47291551218](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47291551218) and [Rust workspace 47291551272](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47291551272).
- [Android FFI bridge 47291551293](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47291551293) ran the new walk on the CI emulator and found an unnamed text field. It is fixed in `53b8231e`.

**Follow-ups:**
- [`53b8231e`'s bridge run 47297699564](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47297699564) and `894d6b26`'s failed on the CI emulator's keyboard timing: a squeezed Search button in landscape, then a check while the keyboard was still closing.
- `c95c87e4` submits the search with the keyboard's action and checks screens once the keyboard has closed.

**`c95c87e4` (exact head):** all four workflows that ran passed:
- [Android FFI bridge 47303399818](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399818), `OK (72 tests)`, including `AppAccessibilityUiTest`;
- [Rust workspace 47303399975](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399975);
- [Platform shells 47303399834](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399834);
- [Android install smoke 47303399922](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47303399922).

The desktop code is unchanged since `12da699e`.
