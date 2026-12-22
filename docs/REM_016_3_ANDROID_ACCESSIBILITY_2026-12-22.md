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

## Open

- **Run the instrumented tests** (CI, then a phone): the new rotation test, the changed source button and the new chat sheet heights have only been compiled.
- **Reading position across rotation:** the WebView is not reloaded, but the text reflows and nothing restores the same passage. The new test only asserts the place is not lost to the top.
- **Activity recreation** (system font size, language or display size changed, or the process killed) still closes the chat sheet; this is the existing choice in `ReaderShellState.restore`.
- **Keyboard and D-pad on a device:** focus is shown only by Material's faint state layer (not measured); closing the reader menu does not return focus to its button; opening a linked article image from the keyboard was not verified; the image viewer zooms by touch gestures only.
- **Large text:** Settings pages were not examined one by one at 2.0; the Settings title bar may shorten a long page name. Article text size under the system setting was not checked.
- **Live TalkBack:** REM-016.4.

## CI and the one failure (2026-12-22)

On `7f021adb` the instrumented run had 90 of 91 passing (Android FFI bridge 51047263740). `StreamedDraftUiTest.theChatSheetPassesAccessibilityChecksAtEveryHeightAndWhileDrafting` failed the touch-target check: "This item's height is 46dp" for a full-width view at the top of the conversation while an answer was being drafted at full height. Reproduced on a local API 36 emulator at 420 dpi. Cause: the "About this chat" row (`heightIn(min = 48.dp)`) stays in an empty chat while the first question is in flight, and the conversation scrolls to the draft, leaving the row cut off by 5 px at the top. Fix `5573bd4c`: the introduction is hidden while a question is in flight (it is for an empty chat). The failing test is the regression test; all 8 `StreamedDraftUiTest` tests pass locally.

Exact head `5573bd4ca797a74d267bcda70dfd5d480d3aba07`, all passed: Android FFI bridge 51054759787 (OK, 91 tests), Android install smoke 51054759824, Rust workspace 51054759763, Platform shells 51054759755.
