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
are `PaperButton` until `HeroButton` exists (marked with a TODO). Accent text
and icons use `onTertiaryContainer`, never `tertiary`.

## Differences from the mock-up

- **No "Update all".** The app updates one pack at a time, each with its own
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
