# REM-016.3 Android accessibility: names, targets, contrast, large text, restore, keyboard, colour (2026-12-22)

Scope: the Android part of REM-016.3. The desktop part is in [REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21.md](REM_016_3_DESKTOP_ACCESSIBILITY_2026-12-21.md). The REM-016.3 checkbox stays unticked. TalkBack with a person is REM-016.4.

## Method

- **JVM tests (new, `android/app/src/test/.../a11y/`, run by `testDebugUnitTest`):** Compose semantics, layout and focus under Robolectric 4.14.1 (API 35 image, native graphics), at 320–360 dp wide and font scale 2.0 where relevant. `ThemeContrastTest` computes contrast from the theme colours. Robolectric is a test-only dependency; it downloads its Android image the first time.
- **Instrumented tests:** the existing `AppAccessibilityUiTest` (Accessibility Test Framework over the reader, its menu and every Settings page, light, dark and landscape) and `ReaderRestoreUiTest`, plus one new rotation test. **They were compiled here but not run** (no emulator); CI runs them on an API 35 emulator. No phone was used.
- **Source reading** for what neither reaches.

## Results

| Check | Result |
|---|---|
| 1. Names and merged rows | Reader bar, search bar, menu and "Ask about this" all named (test). Three gaps fixed. |
| 2. 48 dp targets | Pass for the reader's controls (test); the instrumented framework check covers the reader and Settings. Chat, the image viewer, the player and the Offline sheet have no automated target check; by source reading they use Material controls or an explicit 48 dp minimum. |
| 3. Contrast, light and dark | Theme text pairs and field outlines pass. Two failures in use fixed. |
| 4. Large text and narrow widths | Six failures fixed. |
| 5. Rotation and return from Settings | Settings return keeps article, scroll and chat (the chat by source reading; article and scroll by an existing instrumented test). Configuration gap fixed. Exact reading position across rotation is not verified. |
| Request review (found on the A54) | One failure fixed. |
| 6. Keyboard focus and motion | One focus failure fixed. Motion passes (test). |
| 7. Dynamic colour | Not used, deliberately (test). Not a defect. |

## Failures found and fixed

1. **The search-source button's name hid the choice.** TalkBack heard "Choose where to search" but not "Packs" or "Wikipedia". The name now starts with the shown word.
2. **The "images left out" line was replaced by its label** for screen readers, so the counts and reasons were never read.
3. **Rows without a button role:** the reader menu (test), and search results and saved pages (same change, no test of their own).
4. **The hidden chat sheet could take keyboard focus** while Settings covered it.
5. **Chat drag handle:** 1.92:1 light, 2.53:1 dark; now drawn at 70% instead of 40% of the same colour (3:1 needed). No palette colour changed.
6. **Audio/video player in the light theme:** "Open in browser" was 2.95:1 on black. The player, black in both themes, now uses the dark palette.
7. **Large text:**
   - the search field had about 67 dp left to type in at 320 dp; the source button now moves under the field when there is under 120 dp;
   - "Don't send" broke across two lines; the chat's and AI settings' button rows now wrap;
   - the player's position slider was 62 dp; it takes its own line;
   - the Offline sheet did not scroll, so "Work offline" could be out of reach;
   - the lowered chat sheet showed none of its status line; it is taller with larger text and its title keeps to one line;
   - at half height the question field was cut to 42 dp; "half" now grows with the text size, up to 85% of the space.
8. **Attaching a keyboard or resizing the window recreated the activity**, closing the chat and losing a typed question. The activity now handles those changes itself, as it did rotation.

9. **The request review was unreadable at half height** (seen on the A54 on 2026-12-22 in the test app): what will be sent sat in a scroll area about 120 px tall, with only "Show the full text that is sent" visible. "Review request" now raises the sheet to full height, as opening "About this chat" does. The JVM test checks that the sheet is asked to rise, not how the review then looks; two instrumented tests were updated for the new height. Not re-checked on the phone.

## Notes on each check

- **Android has no reader tabs.** "Same page, tab, scroll and chat" means the article, the search source, the place and the chat sheet.
- **Contrast exceptions:** the search field and the paper buttons have edges under 3:1; each is identified by its text or icon, which pass. Disabled controls are exempt. The article stylesheet was computed by hand (not a test): text, muted text and links are at least 5.1:1 on the page, box and citation colours in both themes, and the citation bar at least 3.3:1.
- **Motion:** with the system's animator duration at zero the chat sheet jumps to its height; Compose applies the same setting to its own animations, and the article stylesheet honours reduced motion.
- **Dynamic colour:** the "ink and paper" palette is the owner's choice (2026-12-09, [UI_REDESIGN_2026-12-09.md](UI_REDESIGN_2026-12-09.md)).

## Commits

| Commit subject | Content |
|---|---|
| `refactor(rem-016): extract reader composables so tests can reach them` | No behaviour change |
| `test(rem-016): check reader control names, roles and touch targets` | Failing first |
| `test(rem-016): check large text, contrast in use, focus, motion and configuration changes` | Failing first |
| `fix(rem-016): name, focus, contrast, large text and configuration gaps on android` | Fixes 1–8 |
| `test(rem-016): keep the chat question in view at half height with large text` | Failing first |
| `fix(rem-016): raise the half-height chat sheet with the text size` | Part of fix 7 |
| `test(rem-016): keep the article and open chat across rotation` | Instrumented; CI count 90 → 91 |
| `test(rem-016): raise the chat sheet when the request review opens` | Failing first |
| `fix(rem-016): raise the chat sheet for the request review` | Fix 9 |

## Second pass: the gaps left open (2026-12-22)

Each fix has a test that failed first. All of them were checked on the JVM (unit tests, lint, debug and instrumented APKs build). **The instrumented tests were not run, and no phone or emulator was used.**

### 10. The same passage after rotation

- The place is now the fraction of the **page** above the view, not of the length that can be scrolled. The latter changes meaning when the view's height changes.
- `ReaderPlace` puts it back whenever the WebView's width changes, and after loading. While the page is laid out again, scroll reports are not recorded; a touch stops the restoring; a place the turned view cannot reach (near the end) is kept for turning back.
- **This is approximate.** The article runs no scripts (SEC-001), so no element can be asked where it is. The passage holds where text reflows evenly and can drift where images above it scale differently from the text. Not measured on a device.
- Positions already stored (bookmarks, history) were written as the older fraction and reopen less than one screen off, once.
- Online pages keep their place across rotation, but not across activity recreation (as before).
- Tests: `ReaderPlaceTest`, `ReaderScrollTest`; instrumented `rotationKeepsTheArticleAndTheOpenChat` now requires the place to stay within 0.03.

### 11. The chat survives activity recreation

- A font size, language or display size change keeps the chat sheet, its height, the conversation, the selected text and the typed question (`ChatSession`, a `ViewModel`).
- **Process death is deliberately not covered.** The session is in memory only, never in saved instance state or on disk, so no chat content is written without the history choice. After process death the chat is closed, as before.
- A reviewed request is reviewed again, and a request in flight is stopped (the sheet then says so): consent stays tied to one request on one screen.
- Tests: `RecreationTest`, `ChatDraftTest`, `ReaderShellStateTest`; instrumented `recreationKeepsTheOpenChatAndItsQuestion` (CI count 93 → 94).

### 12. Keyboard and D-pad

- **Focus outline** (WCAG 2.4.7): 3 dp of the theme's `primary`, 2 dp outside the focused control, drawn once per window (screen, every dialog, the source menu, the Offline sheet, player, image viewer, licences). Only in keyboard mode. No palette colour changed. Contrast against the app's surfaces: at least 5.4:1 light, 4.6:1 dark, 10.6:1 on the player's black.
- Links in articles get a 3 px outline in the link colour (shared with the desktop's article stylesheet).
- Closing the menu, the chat or Settings returns focus to the reader-menu button.
- The image viewer takes focus on opening; `+`/`=`, `-` and `0` zoom, and the arrows move a zoomed image (at its edge they move focus as usual).
- Tests: `FocusRingTest` (pixels, both themes), `MenuFocusTest`, `ImageZoomKeysTest`, `AppPolicyTest.everyWindowOutlinesKeyboardFocus`, `reader_document` link outline test.

### 13. Settings with text at 2.0 (320 dp wide)

- The title bar no longer cuts page names: a name that does not fit beside the back button goes below it and wraps.
- The Settings menu broke "Appearance" mid-word; its decorative icons and chevrons are left out with large text on a narrow screen.
- The storage-place and bookmark rows broke words beside their buttons; the button now wraps below.
- Tests: `SettingsLargeTextTest` (the menu and every page), `SettingsRowsLargeTextTest`. A hyphenated compound wider than a line (for example "OpenAI-compatible") may still break inside.
- **Limit:** on the JVM the Rust library is absent, so what a page shows only with data (installed and official packs, on-device models, saved AI servers) was not rendered; only the two rows above were tested with data.

### Commits (second pass)

| Commit subject | Content |
|---|---|
| `test(rem-016): keep an open chat across activity recreation` | Failing first |
| `fix(rem-016): keep the open chat and unsent question across activity recreation` | Fix 11 |
| `test(rem-016): check the focus outline, menu focus return and keyboard image zoom` | Failing first |
| `fix(rem-016): outline keyboard focus, return it to the menu button and zoom images with keys` | Fix 12 |
| `test(rem-016): outline article links with keyboard focus` | Failing first |
| `fix(rem-016): outline article links with keyboard focus` | Fix 12 |
| `test(rem-016): check every settings page with large text on a narrow phone` | Failing first |
| `fix(rem-016): keep settings titles and menu words whole with large text` | Fix 13 |
| `refactor(rem-016): extract the storage and bookmark rows so tests can reach them` | No behaviour change |
| `test(rem-016): keep the storage and bookmark rows whole with large text` | Failing first |
| `fix(rem-016): wrap the storage and bookmark rows instead of squeezing their text` | Fix 13 |
| `test(rem-016): keep the same passage at the top when the article is laid out again` | Failing first |
| `fix(rem-016): keep the same passage at the top across rotation and recreation` | Fix 10 |

## A54 checks of the second pass (2026-12-22)

Test app `.remtest`, debug builds of `60fb5478`… then `8dab20ed`, on the owner's SM-A546E (Android 17), keys sent with `adb shell input keyevent`. No settings were changed, so rotation was not tried on the phone.

- **Focus outline:** Tab moves through the search field, the search button, the Packs source button, the page and the reader-menu button; the focused control has a clear outline (seen on the Packs button and on the Chat menu item and image viewer).
- **Focus return:** Enter on the reader-menu button opens the menu; **Back** closes it and focus is back on the menu button. **Escape** does not close the menu; it moves focus into it. Open.
- **Keyboard zoom:** in the image viewer (opened from *Hypotenuse* by touch) **+** zooms in. **0 crashed the app**: `IllegalArgumentException: zoomFactor must be greater than 0.01.`, because the reset called `WebView.zoomBy(0.01f)` and WebView takes only factors above 0.01. Test `ImageZoomResetTest` (a WebView that checks factors as the platform does) failed 3 of 3 with that message; `1ac6ef2b` resets by zooming out until WebView reports the fitted size, bounded at 50 steps. On the phone after the fix: + + 0 returns the diagram to its fitted size and the app stays open.
- **CI failure on `13e01a39`:** Android FFI bridge 51176787661 failed 1 of 94, `ReaderRestoreUiTest.aBookmarkedPageReturnsToItsStoredPlace…`: the test scrolled as soon as the restored place was reached, while `ReaderPlace` was still restoring (it re-places the page until the height has settled and treats scrolls that are not touches as layout until then), so the scroll was undone and never stored. A touch cancels the restore, so readers are not affected; `8dab20ed` waits for the restore to end before scrolling.

- **Rotation (owner's permission, settings restored afterwards):** *Hypotenuse* (saved copy) scrolled so that "The Pythagorean theorem states that the square…" was at the top. Locked to landscape (`accelerometer_rotation 0`, `user_rotation 1`): the top showed the section heading "Pythagorean theorem" and its figure, which sit just above that paragraph; the paragraph itself was below the shorter landscape screen. Back to portrait: the same line was at the top again, exactly. As the second pass expected, the kept fraction drifts where an image above the passage scales differently from the text; here by about one figure. Auto-rotate was turned back on (`accelerometer_rotation 1`, `user_rotation 0`, the values found).

## Open

- Escape does not close the reader menu (Back does).
- Rotation to landscape keeps the section but not always the passage on screen (below).
- **Run the instrumented tests** (CI, then a phone), including the new recreation test and the stricter rotation test.
- **On a device:** how close the passage stays after rotating a long article with images; the focus outline and D-pad order with a real keyboard; zoom keys in the image viewer.
- **Images from the keyboard:** an image that is not a link cannot take focus in the article, so it cannot be opened full screen without touch; opening a linked image with Enter was not verified. A D-pad without `+`/`-` keys cannot zoom.
- **Large text:** Settings content shown only with data (see 13); article text size under the system setting.
- **Live TalkBack:** REM-016.4.

## CI and the one failure (2026-12-22)

On `7f021adb` the instrumented run had 90 of 91 passing (Android FFI bridge 51047263740). `StreamedDraftUiTest.theChatSheetPassesAccessibilityChecksAtEveryHeightAndWhileDrafting` failed the touch-target check: "This item's height is 46dp" for a full-width view at the top of the conversation while an answer was being drafted at full height. Reproduced on a local API 36 emulator at 420 dpi. Cause: the "About this chat" row (`heightIn(min = 48.dp)`) stays in an empty chat while the first question is in flight, and the conversation scrolls to the draft, leaving the row cut off by 5 px at the top. Fix `5573bd4c`: the introduction is hidden while a question is in flight (it is for an empty chat). The failing test is the regression test; all 8 `StreamedDraftUiTest` tests pass locally.

Exact head `5573bd4ca797a74d267bcda70dfd5d480d3aba07`, all passed: Android FFI bridge 51054759787 (OK, 91 tests), Android install smoke 51054759824, Rust workspace 51054759763, Platform shells 51054759755.
- Exact head `8dab20ed8491f56852352e761d753846b0907439` (the second pass, the zoom-reset fix `1ac6ef2b` and the restore test timing): Android FFI bridge 51182470982 (94 instrumented tests), Android install smoke 51182470998, Rust workspace 51182471140, Platform shells 51182471026 passed.

## Chat kept through font-size changes on the A54 (2026-12-23)

Owner-approved, in the side-by-side test app (debug build of `62f707d5`; the real app was not touched).
- **Setup:** chat was pointed at a fake local model server on the development computer (`127.0.0.1:11435` through `adb reverse`, listing one model). The server received only `GET /api/tags`; no question was sent.
- **Steps:** with the chat open on *Potassium hexachloroosmate* and "How dense is it" typed but not sent, the system font scale was switched between 1.1 and 1.3 nine times. Each switch recreates the activity.
- **Result:** after every switch the chat was open with its title "Ask about “Potassium hexachloroosmate”" and the typed question. The font scale was then set back to 1.1, as found.
- **CI flake:** `ReaderRestoreUiTest.recreationKeepsTheOpenChatAndItsQuestion` failed on two emulator runs (`97d3c6de`, `ab892df9`). The device did not reproduce it. The test now reports the screen and any busy library threads when it times out (`57d045a5`, `c19a0248`), so its next failure shows its cause.

## Image viewer on the A54 (2026-12-23)

- **Found:** the viewer drew the image at full width at the top of an empty screen. "+" pushed it off the top, and the arrow keys panned into blank space.
- **Fixed:** the image is now centred and fitted, so zoom and the arrow keys stay on it (`62f707d5`, unit test written first). The emulator test now also checks that the image is centred.
- **Seen on the A54 after the fix:** the photo opens centred; "+" twice keeps its subject on screen; "0" returns to the fitted size.
- **Not checked:** pinch zoom, which adb cannot do.
