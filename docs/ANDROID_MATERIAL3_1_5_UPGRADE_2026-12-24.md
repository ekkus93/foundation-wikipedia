# Android: Compose Material 3 1.5.0 (2026-12-24)

The owner asked for Material 3 1.5.0 for its buttons. This records the
upgrade, which intends no change in appearance, and what is available for a
later restyle. No button was restyled. Designs will be reviewed separately
from mock-ups.

## Versions

| | Before | After | Why it moved |
|---|---|---|---|
| Compose BOM | 2025.04.01 | 2026.12.00 | Newest stable BOM; selects Material 3 1.5.0 (2026.11.01 does too). |
| Material 3 | 1.3.2 | 1.5.0 | The point of the change. |
| Compose UI, foundation, runtime, animation | 1.8.0 | 1.13.1 | Selected by the BOM. |
| compileSdk | 35 | 37.1 | `ui-android` 1.13.1 declares `minCompileSdk=37`, `minCompileMinorSdk=1`. |
| Android Gradle plugin | 8.9.2 | 9.3.3 | The AARs require at least 9.1.0; AGP's compatibility table gives 9.3.1 as the first for API 37.1. |
| Gradle (CI and docs) | 8.11.1 | 9.5.0 | Minimum for AGP 9.3. |
| build-tools | 35.0.0 | 36.0.0 | AGP 9 minimum. |
| Kotlin and Compose compiler plugin | 2.1.20 | 2.2.10 | AGP 9's built-in Kotlin needs at least 2.2.10. |
| `org.jetbrains.kotlin.android` plugin | applied | removed | Built into AGP 9. `kotlinOptions` went with it; `jvmTarget` follows `compileOptions` (17). |
| `material-icons-core` 1.7.8 | transitive | declared | Material 3 1.4.0 stopped depending on it. Same artifact as before. |
| JDK, `minSdk`, `targetSdk` | 17, 26, 35 | unchanged | |

Pulled in transitively (see `android/runtime-dependencies.txt` for all):
`kotlin-stdlib` 2.2.20, lifecycle 2.10.0, `core` 1.19.0, savedstate 1.5.0,
and new libraries `material3-ripple`, `navigationevent`, `graphics-shapes`,
`window` and `kotlinx-serialization-core`. The third-party notices were
regenerated. Pinned activity, WorkManager, JNA, coroutines and test
libraries did not need to move. The Rust code and UniFFI bindings did not
change.

## Source changes

- `FocusRing.kt`: rewritten. Compose 1.13 removed the implementation of
  `onFocusedBoundsChanged` (its use is now a compile error), which the
  keyboard focus outline (REM-016.3, WCAG 2.4.7) depended on. The new
  modifier node asks `getFocusedRect()` at draw time and checks again after
  each frame the window draws. The outline's colour, width, gap and corners
  are unchanged. One behaviour difference: the ringed content is now a
  non-focusable focus group. `FocusRingTest` gained a test that the outline
  follows focus from one control to another.
- `app/build.gradle.kts`: `assets.srcDir` became `assets.directories`
  (deprecated by AGP 9).
- No experimental-API opt-in was added and no lint check was suppressed.

## Behaviour and visual changes to expect

Found by reading the 1.4.0 and 1.5.0 release notes and comparing the 1.3.2
and 1.5.0 sources for the components the app uses. **Nothing was looked at
on a device or screenshot.**

- **Animations.** Material components now take their timing from
  `MotionScheme` (the standard scheme, as the app sets none). Switches,
  menus, dialogs and the bottom sheet may move slightly differently.
- **Loading spinners.** The indeterminate circular progress animation
  changed (search field, video player).
- **Disabled text buttons** are now `onSurfaceVariant` at 38% rather than
  `onSurface` at 38%: a slightly different grey (chat sheet actions while
  busy). `InkButton`, `PaperButton` and `DangerButton` set their own
  disabled colours and do not change.
- **Unchanged in the sources compared:** the default type scale and line
  height; disabled icon opacity; press, focus and hover opacities; the
  default focus style (the new inset focus rings are opt-in); the text field
  minimum height. Smaller buttons for mouse pointers exist behind a flag
  that is off.
- **Native libraries are now stripped** when the NDK that AGP 9.3 asks for
  (28.2) is installed: in a local release APK `libwiki_ffi.so` went from
  about 18.9 MB to 14.3 MB. The APK carries the same libraries for the same
  ABIs as before.
- **Bottom sheet.** The release notes change partial-expansion anchoring;
  the app's one `ModalBottomSheet` skips the partial state.
- **Not reviewed:** the Compose UI and foundation release notes from 1.8 to
  1.13 (text selection, input and scrolling behaviour in Compose).

Deprecation warnings that remain (they compile and work): the `Slider`
overload in `AvPlayer`, `rememberModalBottomSheetState` in
`OfflineArticleSheet`, `focusProperties { enter }` in `ChatSheetFrame`,
`PasswordVisualTransformation` and the old `KeyboardOptions` constructor in
the AI settings, and the v1 `createComposeRule` in the unit tests.

## Buttons in the app today

The shared styles are in `AppButtons.kt`: 10 dp corners, at least 48 dp tall.
`InkButton` (filled, main action), `PaperButton` (bordered, other actions)
and `DangerButton` (muted red) wrap Material `Button`; `LinkButton` (text
with a chevron) wraps `TextButton`. There are no floating action buttons,
chips, segmented or toggle buttons, or Material button groups.

| Where | Control | What it does |
|---|---|---|
| Bottom bar (`ReaderBars`) | 4 × `IconButton` | Back, Forward, Bookmark/Remove bookmark, open or close reader actions |
| Reader actions menu (`ReaderBars`) | 3 clickable rows | Chat, Offline, Settings |
| Reading view (`ReaderBars.AskAboutThisButton`) | clickable pill `Surface` | Ask about the selected text |
| Reading view (`MainActivity`) | full-screen clickable | Dismiss reader actions |
| Stream prompt (`MainActivity`) | 2 `TextButton` | Play, Cancel |
| Search bar | `IconButton`; `TextButton` with a drop-down and 2 menu items | Search; choose offline packs or Wikipedia |
| Search results (`ArticleReader`) | clickable row | Open an article |
| Settings home (`SettingsMenu`) | clickable rows | Open a settings section |
| Settings top bar | `TextButton` | Back |
| Settings rows (`MainActivity`, `AccessibleRows`, `OfficialPacks`, `PrivacyNetwork`, `SavedContent`) | radio and switch rows | Theme, Work offline, mobile data, update checks, history |
| Chat sheet | `TextButton`s | Close, Remove, Undo, Summarise earlier chat, go to a cited passage |
| Chat sheet | `InkButton` | Review request, Send |
| Chat sheet | `PaperButton` | Stop, Don't send, Set up in Settings |
| Chat sheet | `LinkButton`; clickable rows | AI settings, show or hide the sent text; About this chat, sheet size; radio rows for the model |
| Offline article sheet | `InkButton`, `PaperButton`, `LinkButton`, `TextButton`, switch | Save offline, Remove saved copy, Manage packs, Cancel, Work offline |
| Offline packs | `InkButton` | Import a .wpack file |
| Offline packs | `PaperButton` | Import a folder, Stop after this pack, image volume actions, Cancel/rebuild, Retry, Forget import |
| Offline packs | `DangerButton` | Remove…, Remove old packs… |
| Library upgrade card (`LibraryUpgrade`) | `PaperButton` | Try a failed library upgrade again |
| Offline packs dialogs | `TextButton`s | Confirm or cancel install and removal |
| Official packs | `InkButton`, `PaperButton`, `TextButton` | Check for packs, Download/Resume/Update, Cancel download, disclosure dialog |
| On-device model | `InkButton` | Download/Resume, Use for chat, Verify |
| On-device model | `PaperButton`, `TextButton` | Stop, Don't use, Remove, dialogs |
| Local AI | `PaperButton`, `DangerButton`, `TextButton`, radio rows | Find models, Test, Remove, dialog, choose protocol and profile |
| Hosted AI | `InkButton`, `PaperButton`, `DangerButton`, `TextButton` | Save/Replace key, Test connection, Delete key…, dialog |
| Saved content | `DangerButton`, `TextButton`, clickable row | Clear history, Remove bookmark, dialog, open a page |
| Storage | `PaperButton`, `InkButton`, `TextButton` | Use phone storage, Move here, Move/Cancel dialog |
| Pack notices, licences | `LinkButton`, `PaperButton` | Show or hide notices, Show more, open and close licences |
| Video player, image viewer | `PaperButton`, `TextButton`, `Slider` | Close, Play/Pause, Open in browser, position |
| Image notices | `TextButton` | Manage image volumes |

## Button APIs in Material 3 1.5.0

Read from the 1.5.0 sources jar. **Every API below is stable:** none carries
`@ExperimentalMaterial3Api` or `@ExperimentalMaterial3ExpressiveApi`.
"Expressive" is a design family, not an experimental marker.

| Family | Composables and types |
|---|---|
| Common buttons | `Button`, `ElevatedButton`, `FilledTonalButton`, `OutlinedButton`, `TextButton`; each also has an overload taking `shapes: ButtonShapes`, which morphs shape while pressed |
| Sizes | heights `ButtonDefaults.ExtraSmallContainerHeight` 32 dp, `MinHeight` 40 dp, `MediumContainerHeight` 56 dp, `LargeContainerHeight` 96 dp, `ExtraLargeContainerHeight` 136 dp; helpers `shapesFor`, `contentPaddingFor`, `iconSizeFor`, `iconSpacingFor`, `textStyleFor` |
| Shapes | `ButtonDefaults.shape`, `squareShape`, `pressedShape` and per-size pressed shapes |
| Toggle buttons | `ToggleButton`, `ElevatedToggleButton`, `FilledTonalToggleButton`, `OutlinedToggleButton`; `ToggleButtonShapes`; `ToggleButtonSize.ExtraSmall`, `Small`, `Medium`, `Large`, `ExtraLarge` |
| Button groups | `ButtonGroup` with `clickableItem`, `toggleableItem`, `customItem`, `Modifier.animateWidth`; `ButtonGroupDefaults.connected…Shapes` for connected groups |
| Split buttons | `SplitButtonLayout` with `SplitButtonDefaults.LeadingButton`, `TrailingButton` and Tonal, Outlined and Elevated forms (the release notes mention a `SplitButton`; the 1.5.0 sources have no composable of that name) |
| Icon buttons | `IconButton`, `FilledIconButton`, `FilledTonalIconButton`, `OutlinedIconButton` and a toggle form of each, with `IconButtonShapes` / `IconToggleButtonShapes` overloads; `IconButtonDefaults` sizes extra small to extra large, round and square, and `IconButtonWidthOption` widths |
| Floating action buttons | `FloatingActionButton`, `Small…`, `Medium…`, `Large…`, `ExtendedFloatingActionButton`, `Small/Medium/LargeExtendedFloatingActionButton`, `FloatingActionButtonMenu`, `FloatingActionButtonMenuItem`, `ToggleFloatingActionButton` |
| Toolbars | `HorizontalFloatingToolbar`, `VerticalFloatingToolbar` |
| Segmented | `SingleChoiceSegmentedButtonRow`, `MultiChoiceSegmentedButtonRow`, `SegmentedButton` |
| Chips | `AssistChip`, `FilterChip`, `InputChip`, `SuggestionChip` (and elevated forms) |
| Theme | `MaterialExpressiveTheme`, `expressiveLightColorScheme()`, `MotionScheme.expressive()` |

Still experimental in 1.5.0 and nearby: `LoadingIndicator`,
`ContainedLoadingIndicator`, `MaterialShapes`.

A restyle must keep 48 dp touch targets (the extra small and small sizes are
shorter than that visually), the contrast checks in `ThemeContrastTest` and
`ContrastInUseTest`, the TalkBack labels and the focus outline.

## Checks

Run locally with Gradle 9.5.0 and JDK 17: `:app:assembleDebug`,
`:app:testDebugUnitTest`, `:app:lintDebug`, `:app:assembleDebugAndroidTest`,
`:app:assembleRelease` (unsigned), again after rebasing onto the library
upgrade screen, which needed no change. 237 unit tests passed. Instrumented tests were compiled but not
run locally; CI's Android FFI bridge runs them on an emulator. Nothing was
checked on a phone.
