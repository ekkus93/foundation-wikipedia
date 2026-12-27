# REM-022: A54 check of the reading fixes

27 December 2026. One run on the owner's Samsung A54 (R5CW31AX4FL), test app `org.foundationlibrary.reader.remtest`, build `1733d542` (APK SHA-256 `9b4898c39b49ab6526c97b9c7c6cc425339ab2b124b3a4b2463191bf3bee26f1`, installed with `install -r`; data kept). No TalkBack and no accessibility service. No code changed. No checklist box is ticked.

## Verdict

| Check | Fix | Result |
|---|---|---|
| A. In-page jumps | `e83d1bfd` | Pass |
| B. Section links | `0424ef68` | Pass, two links |
| C. Article change | `767a07a3` | Pass, two recordings |
| D. Space after removals | `990b776e` | Pass |

Results are measured from screen captures, screen recordings, the app's log and file sizes unless marked inferred. Each case was tried once.

## Method

Input by `input tap` and `input swipe`; call state and the focused window were read in the same shell before each input. Positions were compared by pixels between captures with the status bar cropped. Recordings used `screenrecord --bugreport`; videos were deleted from the phone afterwards. Text was located by OCR (tesseract) on captures of the app.

`uiautomator dump` was used in one place only: to move through the system folder picker in check D, which must not be screenshotted. A dump attaches a short-lived accessibility connection to the phone. No accessibility service was enabled. It was not used during checks A to C.

## A. In-page jumps

"Early life of Isaac Newton" and "Isaac Newton", from search.

- Citation `[1]`: one tap, one change of the page, to References; no difference between captures 0.6 s and 3.8 s after.
- Note 2's `^`: one tap, one change, back to the citing place; still there after 3 s.
- Contents link "5 Newton's poverty": one change, stayed.
- Contents link "7 See also", then "Newton's laws of motion" from that list, then Back: 0 differing pixels against the capture taken after the jump.

## B. Section links

- "Bacteria", Morphology, "Bacterial cell structure § Cell morphology": the recording has one changed frame from the old page to the new one, which is already at the heading "Cell morphology". No frame shows the top of the article. The page was shown 123 ms after the tap (app log).
- Scroll on, Back, Forward: Back returned to Bacteria and Forward to the scrolled place, not the heading. In both, the text is 204 px lower than in the capture before leaving, with 0 differing pixels once offset. The search bar was hidden before leaving and shown after; the offset is its height.
- "Virus", Origins, "subviral agents": one changed frame, straight to the heading "Subviral agents". Back returned to the same place (204 px lower for the same reason, 0 differing pixels).
- The destination article titles were not scrolled into view; they are taken from the link targets.

## C. Article change

Both section-link taps in B were made with the search bar hidden. In both recordings the old page does not move (the only earlier change is the link highlight), and one frame replaces it with the new article and the search bar together. No frame shows the new article without the bar.

`Showed the article without a report that it was drawn` does not appear in the `FoundationLibrary` log captured over the run.

## D. Space after removals

Removed in the app: `enwiki-cs-01`, `enwiki-earthspace-01`, `enwiki-maths-01`, `enwiki-physics-03`, `enwiki-physics-04` (13 to 37 s each; 49 to 44 packs). Page counts are from the database header and its log. The process (pid 10825) was not restarted between the two readings.

| Reading | `library.sqlite` bytes | `-wal` bytes | Pages | Free pages | Free | Threshold |
|---|---|---|---|---|---|---|
| Before (12:54:51) | 1,226,067,968 | 64,589,272 | 299,333 | 2,803 | 10.9 MiB | 73.1 MiB |
| After (13:15:18) | 1,164,255,232 | 64,589,272 | 284,242 | 17,765 | 69.4 MiB | 69.4 MiB |

The file shrank by 61,812,736 bytes (15,091 pages) with the app open, leaving free exactly the larger of 64 MiB and a sixteenth of the file. So free space had been above the threshold (inferred: about 128 MiB). The `-wal` file kept its size.

`wchar` in `/proc/<pid>/io` never stayed still for 60 s: after the last large write (13:13:10) it went on rising by about 2.5 KB every 5 s. The second reading was taken two minutes after that last large write. What writes the small amount was not determined.

The same five packs were then reinstalled by batch import from `Download/foundation-v3-2026-12-25` (read only).

`Install` was tapped at 13:16. There were 49 packs at 13:22:45 and finishing ended at 13:25:34. The result card read "Installed 5 packs. 44 were already installed. Their articles are now in offline search." Dismiss removed the card and its file.

Afterwards: `library.sqlite` 1,221,414,912 bytes, 298,197 pages, 1,519 free (5.9 MiB), `-wal` unchanged. There are 49 pack files. OCR read the headings of 46 of the 49 packs, all version 3, including the five reinstalled; the other three, untouched by this run, were not read. A search for "Turing machine" found 20 results (1,440 ms) and the article opened.

## Phone state

Battery 32.0 °C at the start and 34.2 °C at the end, thermal status 0. Night mode, font scale 1.1, stay-on 15, rotation settings 0 and 0, no accessibility service, and the real app at 0.1.0 (updated 2026-12-22 06:54:39) were as before. The reinstall raised the notification prompt; the answer was "Don't allow" and the permission's user-set flag was cleared afterwards. Left on the launcher. No `OutOfMemoryError` or `FATAL EXCEPTION` from the app was in the crash log.

First input 12:41:51, last about 13:30:50: about 49 minutes, over the 45 allowed, to finish restoring the library.

## Faults in the test script

None of these is an app fault.

- One tap meant for a "See also" link missed it, and the Back that followed left the article. That step was redone.
- A call-state watcher process was left running on this computer after a script timeout (13:10); it was stopped at the end.
- The removal script twice failed to find or confirm a removal (the button's text and OCR did not match what it expected). The "Remove this pack?" dialog for `enwiki-maths-01` stayed open for about three minutes. The removals were therefore spread over 13:01 to 13:10, not made back to back.

## Not covered

TalkBack and font scales other than the phone's 1.1. Jumps from a citation passage and links from Ask answers (`2445d519`). Section links whose section is missing. Rotation. Checks were single tries on one phone.
