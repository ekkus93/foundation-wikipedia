# Android restyle: the pack manager and Storage (2026-12-24)

Scope: Settings › Wikipedia & Offline Data (the pack manager) and Settings ›
Storage, restyled to the crimson design chosen from the "round six" mock-up.
Nothing here has been seen on a phone or an emulator.

## Layout of the pack manager

One lazy list, with "Import a folder of packs" (near-black) docked under it.
From the top: the page's own header (Work offline), the title "Offline packs"
with "N packs installed · size", the cards for what needs the user, the
All / Installed / Updates filter, "Import a .wpack file", the installed packs
(one card, hairline dividers), the old-format notice, the official packs, and
the page's closing sentence.

The list fades out above the docked button, so no row is ever behind it. Below
480 dp of height (a phone on its side) the button is a row of the list.

## States

The first card below that applies is the dark "hero" card; any others are
plain white cards. While the library upgrade card shows, it is the only dark
card.

| State | Shown as |
| --- | --- |
| Library being upgraded, or no room to upgrade | `LibraryUpgradeCard` under the title, kept composed so the screen stays on |
| Verifying a chosen `.wpack` | Card: "Verifying pack…", a bar without a value, "Not yet checked" |
| Folder import running | Card: "Installing i of n: name…", a bar, "Stop after this pack" |
| Official download | Card: "Downloading id: a of b", a bar, "Cancel download" |
| Search being rebuilt | Card: progress in articles, "Cancel rebuild" |
| Folder import unfinished or with failures | Card: the summary with a warning icon, Retry and Forget |
| Search needs rebuilding | Card: why, and "Rebuild search" |
| Updates in the pack list | Card: "N packs have new versions", size still to download, "Show updates" |
| Nothing needs attention | No card |
| Reading a chosen folder, results of the last action, a damaged `.wpack` | Text under "Import a .wpack file", with the trust badge for a failed check |
| Installed pack: ready | "Ready" with a check; trust badge with its name only |
| Installed pack: failed, missing or damaged | Trust badge with its description, and what to do, with a warning icon |
| Installed pack: images missing | The same lines and buttons as before |
| Official pack: installed | "Installed" with a check |
| Official pack: not installed, update, partly downloaded | "Download", "Update" or "Resume download", with the same details as before |
| No packs, no official list | "No offline packs are installed.", "No official pack list yet." |
| Shared Rust library missing | Title and the same sentence as before; no docked button |

Storage: a title, one card of places (the one in use marked "In use"), and a
dark card while the chosen place is unavailable or data is being moved.

The crimson button is the hero card's key action only: "Show updates",
"Rebuild search", retrying a folder import, or "Start over on phone storage".
On a plain card the same action is near-black. List rows use the tinted button
("Download", "Update", "Move here"). The secondary buttons on the dark card
are `HeroButton`. Accent text
and icons use `onTertiaryContainer`, never `tertiary`.

## Differences from the mock-up

- **No "Update all"** at first (added later the same day, see below). Each pack had its own
  review. The hero card's key action is "Show updates", which selects the
  Updates filter. There is no "Choose" button either.
- **Title "Offline packs"**, not "Offline library", and it sits under the
  page's "Reading & offline" header and Work offline switch.
- **"Import a folder of packs"** is the docked button, not "Add packs": there
  are two ways in, and each keeps its name.
- **Rows are taller** than the mock-up's: installed packs keep their trust
  badge, Remove… and Licence and credits; official packs keep their free-space
  and verification notes. The repeated sentence "Its signature and every file
  are checked after download" now appears once, in the section heading.
- Official entries already installed show "Installed" without the sentence
  that pointed to the installed list, which is now directly above.
- The visible trust description is left out for the two good statuses.
  Screen readers still hear it.

## Behaviour that had to move

- `MainActivity.kt` draws this category outside the Settings scroll column;
  the header and closing text are passed in unchanged and scroll with the
  list. One effect: going back from this page, the Settings menu starts at its
  top.
- The official packs' work and dialogs are held outside the lazy list
  (`rememberOfficialPacks`), so scrolling does not stop a download.
- `FolderImportRun.State` carries the done and total counts for the bar.

## Unverified

- Nothing is seen on a device or emulator: the fade, the glow, the sliding
  filter, the docked button with system bars, the keyboard and TalkBack order.
- Instrumented tests are compiled, not run. Several were changed to scroll the
  lazy list.
- The behaviour with 49 or more real packs.

## After the first device look

Screenshots from the A54 (font scale 1.1) showed these; the fixes have not yet
been seen on a device.

| Seen | Fix |
| --- | --- |
| List content showed around and above the docked button; the note under "Import a .wpack file" was cut by it | The dock has an opaque background from 12 dp above its button to the bottom, with a hairline at its top; the fade is 12 dp |
| A pack with nine missing image volumes filled the screen with a line for each | One line ("Text installed. 9 image volumes are not installed.") and "Show volumes", which holds the volume lines and their download or import buttons. With one volume absent it reads as before |
| "Offline packs" was larger than the page title | "Reading & offline" and "Offline packs" are both `GroupHeading`; "N packs installed · size" stays under the second |
| An import result was three loose lines | Results and messages sit in a quiet card with one icon: a warning for errors, information otherwise. An unfinished import or update uses the same lines inside its card |

A second run on the phone (the same build, before the fixes above) added:

| Seen | Fix |
| --- | --- |
| A row grew two full-width buttons and a note for every image volume | One card of compact rows: the volume and its state ("Not installed", "Installed", "Downloading 40%"), "Get" when the catalog offers it, and a quiet "Import" or "Restore". The catalog hint appears once. "Remove…" and "Licence and credits" stay outside the disclosure |
| "Hide licence and credits" kept a right-pointing chevron | Disclosures point down while closed and up while open, and are announced as collapsed or expanded |
| "9079 image credits. Showing 50" seemed to have no way to see more | "Show more" was already there, after the fiftieth credit; the count line now says so |
| Rows were cut off under the page title with no edge | A hairline at the top of the list once it is scrolled |
| At font scale 1.3 a pack's title wrapped beside "Ready" | The title takes the width; "Ready" moves below when both do not fit |
| The closing note said the offline choice does not "enable bookmarks" | Removed from the sentence, now a string resource (the desktop app does not share it) |

There is no "Get all" for volumes: downloads run one at a time with no queue
for single volumes, and adding one was not part of this.

"Update all", which the first restyle left out, is described in
`ANDROID_UPDATE_ALL_2026-12-24.md`.

"Download over mobile data" and the update-check choices use the shared
`appSwitchColors` and `appRadioColors`.

## After the third device look (Galaxy A54, 2026-12-24)

- A pack row reads: status and summary, "Show volumes", "Licence and
  credits", then "Remove…" last. In the volume list "Import" is an
  ink-coloured text button, no longer grey.
- The licence panel's credit count is in the quiet note style.
- Dialogs that ask about a named thing no longer put the name in the title:
  "Remove this pack?" (and the model and storage questions) with the name as
  the first line of the body. The install review uses the same dialog.
- The pinned header's edge is the settings pages' `HeaderEdge`.
- The update check's note now says when the installed version is removed:
  only once the new one is in place; a failed update keeps it.

Not seen on the phone.

## After the fourth device look (Galaxy A54 held sideways, 2026-12-24)

- "Show volumes" and "Licence and credits" follow each other with no gap
  between their 48 dp targets; disclosures and links start at the card's
  content edge.
- The licence panel is one entry per image (file, maker and licence, note,
  source) with hairlines between. With Work offline off the source and licence
  addresses are links, under the reader's rules for outside links (network and
  Wi-Fi settings); otherwise the whole address is selectable text. Nothing of a
  credit is left out; "Show more" pages as before. The entries come from the
  structured `PackCredit`, so no export change is needed.
- The pinned button still scrolls with the list under 480 dp of height
  (rendered at 784 by 360 dp).
