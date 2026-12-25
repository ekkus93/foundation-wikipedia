# Android restyle: Settings, the chat sheet and the remaining screens

2026-12-24. Part of the crimson restyle. The pack manager, reader chrome and
theme are covered by their own work. This is a restyle: behaviour, strings,
content descriptions and test tags are unchanged.

## Inventory and decisions

| Item | Where | Decision |
| --- | --- | --- |
| Settings top bar | `SettingsTopBar.kt` | Flat, background colour, theme title style (Inter). The back control stays a text button with its words ("← Reader", "← Settings"), in ink. |
| Settings menu | `SettingsMenu.kt` | One card with hairline dividers; quiet leading icon (no tile), title, description, chevron. |
| Group headings | `SettingsParts.kt` `GroupHeading` | Small, SemiBold, `onSurfaceVariant`. |
| About text | `AboutSection.kt` | One card, a hairline between statements. |
| Open-source licences button and full-screen dialog | `OpenSourceNotices.kt` | `PaperButton`; dialog on the background colour; "Close" is a `PaperButton`. |
| Privacy switch and disclosures | `PrivacyNetworkSection.kt` | Switch in a card; disclosures in one card with hairlines. Material 3 switch roles (monochrome `primary`) kept. |
| Hosted AI provider radios, key state, two text fields, buttons, message | `HostedAiSection.kt` | Radios in a card; an accent check marks a saved key; fields 14 dp; save `InkButton`, delete `DangerButton`, test `PaperButton`. |
| Delete key dialog | `HostedAiSection.kt` | `AppDialog`: card surface, 24 dp corners, rim; `DangerButton` and `PaperButton`. |
| Protocol, found-model and saved-model radios, address field, Find / Test / Remove | `LocalAiSection.kt` | Cards with hairlines; `PaperButton` and `DangerButton`. |
| Remove profile dialog | `LocalAiSection.kt` | `AppDialog`. |
| `LocalAiProfiles.kt` | | No UI. |
| Model rows, status, problems, progress bar, Download / Resume / Use / Verify / Don't use / Stop / Remove | `OnDeviceModelSection.kt` | One card, the pack list's row language: `TintButton` for the row action, thin bar with numbers, accent check for an installed model, `PaperButton` for Stop and Don't use, `DangerButton` for Remove. |
| Download disclosure and remove dialogs | `OnDeviceModelSection.kt` | `AppDialog`; "Continue" is an `InkButton`. |
| History switch, bookmarks, history, Remove, Clear history, dialog | `SavedContentSection.kt` | Cards with hairlines; `DangerButton` for Clear history, confirmation kept in `AppDialog`. |
| Error lines | `ErrorLine` | A warning icon, words and the error colour; never colour alone. |
| Text fields | `appFieldColors`, `FieldShape` | 14 dp, card fill, 2 dp ink rim on focus. |
| Chat sheet surface and drag handle | `ChatSheetFrame.kt` | Card surface, 24 dp top corners, hairline rim. The spring no longer overshoots; "remove animations" still snaps. |
| Chat title, Close, AI settings link, About row | `ArticleChatSheet.kt` | Unchanged controls; they take the theme. |
| Selected-text card, model radios, model field, draft, request review | `ArticleChatSheet.kt` | `AppCard`, hairlines, 14 dp fields. |
| Question bubble and answer | `ArticleChatSheet.kt` | Question: `primary` bubble with `onPrimary` text, at the end side (mirrors in RTL). Answer: card with its citation buttons. |
| Review, Send, Don't send, Stop | `ChatRequestButtons` | `InkButton`, `AccentButton` (the sheet's one accent), `PaperButton`, `PaperButton`. |
| Progress bars | `ThinProgress` | Monochrome, neutral track. |
| `ChatMarkdown.kt`, `ChatMath.kt` | | Produce styled text only; nothing to restyle. |
| `AskSelectionActivity.kt` | | Shows no UI of its own except a system toast. Unchanged. |

In `MainActivity.kt`: the "Color theme" radios and the "Work offline" switch are
rows in cards, the "Play from Wikimedia?" dialog is an `AppDialog` (`InkButton`
"Play", `PaperButton` "Cancel"), and the snackbar has 14 dp corners with the
theme's inverse colours. The pack manager still hosts the "Reading & offline"
header and footer.

There is no checkbox, slider or chip in these screens.

## Not consistent, and why

- The top bar's back control is words, not a 48 dp icon button: tests and
  TalkBack use those words.
- Resting text fields are rimmed with `outline`, not the hairline: a field's
  edge needs 3:1 contrast.
- Row actions that are only words ("Remove" on a bookmark or a selection,
  "Undo", "Summarise earlier chat", citations, "Close") stay text buttons.

## Checked

`assembleDebug`, `testDebugUnitTest` (no failures), `lintDebug` and
`assembleDebugAndroidTest` pass. The settings menu, Privacy, the AI Assistant
sections, About and the chat sheet were rendered in both themes with a
temporary Robolectric screenshot test (not committed) and looked at. The
settings pages' large-text test (320 dp, font scale 2.0) caught a broken word
in the privacy disclosures; their inset now narrows for large text.

One test changed: the drag handle's contrast is measured against
`surfaceContainerLowest`, the sheet's new surface.

## Unverified

Nothing has been seen on a phone. CI ran the instrumented tests on its API 35
emulator for `1db7f684`: 95 passed. The on-device model rows, bookmarks, history and the dialogs were
not rendered. TalkBack, keyboard focus, landscape, RTL and font scale 1.3 have
not been checked on a device.

## After the first look on a phone (Galaxy A54, 2026-12-24)

- Settings was titled twice, and other pages showed a second title under the
  bar. The bar now has the way back on its own row and the page's one title
  below it; the pages no longer title themselves. "Reading & offline" is a
  group heading.
- Switches and radio buttons take their colours from `appSwitchColors()` and
  `appRadioColors()` (`SettingsParts.kt`): a quiet thumb on a rimmed neutral
  track when off, ink when on. The pack manager's own switch and radios are
  left to its owner.
- No text field takes the keyboard outline; its own rim turns to ink.

## After the second look on a phone (Galaxy A54, 2026-12-24)

- General and Advanced are no longer in the menu: they had nothing to set.
- A hairline appears under the Settings header once a page has scrolled
  (`HeaderEdge`, `AppSurfaces.kt`).
- Dialog titles are 20 sp, so a pack's name fits its line.
- "Colour theme" everywhere (British spelling, as elsewhere in the app).
- Privacy now says the mobile data switch is above the list, not below; the
  model server note no longer mentions the Android emulator.

## After the third device look (Galaxy A54, 2026-12-24)

- **Privacy & Network** said the reader makes no network requests, which is
  false with Work offline off. The page now has one text for each setting, in
  string resources. Checked against the code: live search, articles and their
  images; audio and video; outside links; the pack list and downloads; model
  downloads from Hugging Face; AI servers. **Work offline does not block AI
  requests or finding and testing model servers**, and the page says so;
  whether it should is the owner's decision. Not verified: whether Android
  contacts certificate authorities (the text says "may"), what the system
  WebView does on its own (Safe Browsing), and whether a pack download already
  running stops when Work offline is turned on.
- **Storage:** "Offline data here" sits under the location's name.
- **Switches:** the on and off tracks differ by far more than 3:1 in both
  themes (rendered and tested).

Not seen on the phone.

## After the fourth device look (Galaxy A54 held sideways, 2026-12-24)

- Privacy & Network: list items hang from their bullets and use `bodyMedium`;
  notes stay in the note style. Above font scale 1.3 the bullet stays in the
  line, as a column leaves no width for long addresses. Wording unchanged.
- Group headings lost their 4 dp start padding, so headings, notes and card
  edges share one left edge on every page.
- Storage's explanation is in the note style like the other pages'.
- In a window under 480 dp high the page header is one row (way back, then
  title), wrapping if both do not fit.
