# Android restyle: the reader's chrome (2026-12-24)

The owner's "round six" design (crimson accent), applied to everything around
the article. The article page (WebView content, CSS, colours, fonts) is not
changed. Colours come from theme roles only.

## What changed, by surface and state

**Search field** (`ReaderSearchBar.kt`). A card-coloured field with 14 dp
corners and a hairline rim (darker while it has focus). The search button, the
spinner while searching, the placeholders (Wikipedia, packs, opening, library
upgrading, no room to upgrade) and the disabled state are as before.

**Source chip.** A small chip with 10 dp corners, a status dot, "Packs" or
"Wikipedia", and the menu arrow. The dot is filled with the accent for the
packs and is a neutral ring for Wikipedia; the word says which, so colour is not
needed. The menu is unchanged, including "Wikipedia (Work offline is on)"
disabled. With large text on a narrow screen the chip still moves under the
field.

**Search results and errors.** The results read as one card with hairline
dividers; the list is still lazy, with the same keys and contents. The two error
lines above the search field now carry a warning icon beside the words.

**Bottom toolbar** (`ReaderBars.kt`). A floating bar with 22 dp corners, a
hairline rim, a soft shadow and a 92 % opaque card colour, inset 12 dp from the
sides and above the navigation bar. It holds Back, Forward, Bookmark, the menu
and **Ask**. A bookmarked page shows the filled icon, no longer tinted. It is
still the Scaffold's bottom bar, so the article ends above it, and it does not
hide on scroll (it did not before; only the search field does).

**Actions menu.** A card with hairline dividers and the icons in small wells.

**Offline sheet.** The page's ground colour, with the status and the "Work
offline" switch on cards. "Remove saved copy" is a `DangerButton`; "Cancel" is a
`PaperButton`.

**Image viewer and media player.** Close buttons carry an icon. The player's
controls sit on a card; its failure state has a warning icon and a button for
"Open in browser". The player is still black in both themes.

**Image notices.** An opaque card above the foot of the article, instead of a
full-width band.

**Library upgrade card** (`LibraryUpgrade.kt`, shared with the pack manager).
The dark hero card, a thin progress bar, and a warning icon on the no-room
state. Behaviour, state and strings are unchanged. "Try again" is a
`PaperButton` until the theme has a `HeroButton`.

Ask is the `AccentButton`. The shared buttons are flat until the theme adds
their machined face.

## Behaviour change: Ask is always in the toolbar

Before, a floating "Ask about this" button appeared only while text of an
offline article was selected. Now, as in the mock-up and as decided by the lead:

| State | Ask is spoken as | What it does |
| --- | --- | --- |
| Text selected in an offline article | "Ask about selection" | Asks about the selection, as before |
| Offline article, nothing selected | "Ask about this article" | Opens the chat, as ⋮ › Chat does |
| Welcome page or a live Wikipedia page | "Ask, open chat" | Opens the chat, as ⋮ › Chat does |

⋮ › Chat is always offered, so Ask is too. ⋮ › Chat stays. The bar is hidden in
Settings and while chat is open, as before. `MainActivity.kt` changed only to
remove the floating button and to pass the two new values to the bar. The entry
in the text selection menu is unchanged.

## Differences from the mock-up

- No blur behind the toolbar: it is not available on every supported Android
  version, so the surface is nearly opaque instead.
- The article does not run under the toolbar, so nothing shows through it. That
  would need padding inside the article page, which this work does not touch.
- Screen insets are 12 dp, not 20 dp, so the bar fits a 360 dp screen. Under
  300 dp of bar width, Ask drops its icon.
- Ask keeps the speech-bubble icon the app already used.
- The source control says "Packs", not "Offline", which is the app's term, and
  keeps its menu arrow.
- In landscape the toolbar takes about 11 dp more height than the old bar.
- Closing a chat opened with Ask puts keyboard focus on the ⋮ button beside it,
  not on Ask.

## Checked and not checked

Checked: the Gradle build, unit tests (Robolectric, including names and 48 dp
targets of the reader's controls and both cases of Ask), lint, and that the
instrumented tests compile.

Not checked: nothing was seen on a device or emulator, and no instrumented test
was run. Appearance in both themes, landscape, right-to-left layout, font scale
1.3 on a 360 dp screen, TalkBack order, D-pad focus and the keyboard over the
toolbar are all unverified.

## After the first look on a phone (Galaxy A54, 2026-12-24)

- **Pale rectangle in the toolbar.** The bar was 92 % opaque with an elevation
  shadow. Android draws that shadow under the surface, where it showed through
  as an uneven rectangle. The bar is now opaque.
- **Seam between chrome and page.** On the reader, everything behind the search
  field, the toolbar and the system bars is now the article page's colour
  (`ReaderBackground`). The page runs on under the toolbar, down to the
  phone's navigation bar; this replaces "the article does not run under the
  toolbar" above. The article style already had 96 px of bottom padding; the
  welcome page was given the same. Search results, image notices and the
  upgrade card stay above the toolbar.
- **Images notice.** One short card: a sentence with the image and volume
  counts, "Manage image volumes", "Show volumes" for the names, and a close
  button that hides it for that article until the app is left.
- **"Image not installed" box.** A hairline box in the page's own colours,
  added by the app after the page's style (`withAppStyle`); the Rust
  stylesheet, which the desktop app shares, is unchanged.
- **Search field focus.** While the field has focus its rim is 2 dp ink, and
  the keyboard outline is not drawn round any text field (`typingFocus`).
  Buttons and other controls are outlined as before.
- **Source menu.** Card surface, 14 dp corners, hairline rim.

## After the second look on a phone (Galaxy A54, 2026-12-24)

Those screenshots are of the build before the changes above.

- **Images notice is now part of the page**, under the title, and scrolls with
  it, so it covers nothing and the end of an article is reachable
  (`PageAdditions.kt`; this replaces the card described above). "Manage image
  volumes" and "Dismiss" are links the app answers; "Show volumes" is a
  `details` element. The pages still run no scripts.
- **Page padding** follows the measured toolbar: at least the style sheet's
  96 px, or the toolbar plus 12 if that is more.
- **Snackbars** sit above the toolbar; with no notice card they cover nothing
  but the page.
- **Menu.** "Offline" is now "Offline copy", as is the title of its sheet.
- **Text selected:** Ask shows a selection glyph. Selected page text has a
  neutral highlight, and the selection handles take the theme's ink
  (`themes.xml`; the handles are unverified).
- **Chat** shows only "Checking AI models…" until it knows what can answer.

## After the third device look (Galaxy A54, 2026-12-24)

- **Article lost after a font size change: a regression from today.** The
  second-look fixes (`34d66fe4`) gave each Settings page its own scroll state
  with `key(shell.settingsCategory) { rememberScrollState() }`. That put
  everything composed after it under the category's key: opening a Settings
  page rebuilt the whole screen, the reader and its WebView included, and a
  recreation while a page was open restored the rebuilt, empty reader. Dark and
  light did not show it because `uiMode` is in `android:configChanges` and
  never recreates. The scroll state is now keyed on the category alone.
  Robolectric tests recreate at font scale 1.3 with the article in front, with
  a Settings page and with the pack manager over it; instrumented
  `FontScaleRestoreUiTest` changes the system setting on CI's emulator.
- **Images notice.** One row of actions that wraps: "Manage image volumes",
  "Show volumes" / "Hide volumes" with a chevron drawn in CSS, "Dismiss". The
  open list is volume names only, with a state where they differ. No script.
  Checked in headless Chromium 156, light and dark, normal and large text; not
  in the phone's WebView.
- **"Manage image volumes"** opens the pack manager at the article's own pack
  with its volumes open, and Back returns to the article (as does "Manage
  packs" on the offline copy sheet). The page does not say which pack it came
  from, so the app finds it by searching for the title, or else by the volumes
  the article lacks; if neither names one pack, the manager opens at the top.
- **Back on the chat** closes it at any height, keeps the typed question for
  next time, and returns keyboard focus to Ask when Ask opened it (to ⋮ when
  the menu did). The lowered sheet remains where it is deliberate: dragging
  it down, and following a citation. Close still drops the question. This
  supersedes the note above about focus going to ⋮.
- **Source menu** marks the chosen source with a check, and says "selected".

Possible follow-up, not done: after the process is killed, the chat's open
state and height are not restored (the question and answers are deliberately
never saved).

## After the fourth device look (Galaxy A54 held sideways, 2026-12-24)

- **Welcome page.** Its words now follow the state (`WelcomePage.kt`, wording
  in `strings.xml`): packs selected (how many packs and articles search
  covers), none installed (how to install them, with a link to the pack
  manager that the app answers), Wikipedia selected, and Work offline, which
  offers nothing online.
- **Images notice.** Dismissal is per article and set of missing volumes, kept
  in the app's preferences across restarts and updates (the newest 300). The
  volume list's open state survives a theme or font change. To do that it is
  no longer a `details` element: "Show volumes" is a link the app answers,
  which reloads the page at the same pixel. TalkBack's place on the notice
  after that reload is unchecked.
- **Image placeholders** are rounded like the notice and say "Image not
  installed · biology 03". The app shortens Rust's sentence; the notice has
  the full volume names.
- **Short windows.** The chat sheet's half height takes all the space under
  480 dp, its handle steps between that and lowered, "AI settings" moves beside
  "Close" and the setup message scrolls. Ask keeps inside the compact bar. The
  toolbar and settings headers also avoid the display cutout. The toolbar does
  not hide on scroll (the search bar does, as before).
