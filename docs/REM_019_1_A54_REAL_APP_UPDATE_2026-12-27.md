# REM-019.1: real app update and version 3 import on the A54

27 December 2026. One run on the owner's Samsung A54, on the real app `org.foundationlibrary.reader`. The update, conversion and import of 49 version 3 packs completed, in two parts: the import was stopped after 39 packs because the owner needed the phone, and finished the same evening. One fault was seen once (below). No checklist box is ticked.

Build: signed release APK `release-bd24bf44.apk`, SHA-256 `51a23e9478018996498de2828a653e14140a12e1acc8de63c9ae1f9bb2ead82e`, certificate SHA-256 `4b4687ed9f1766dddffaf167b8380512589f29beeaf0cd462098808382ec8889`. The database, its log and the saved objects had been backed up before the run.

## Method

Screen captures with OCR, file sizes on the card, `dumpsys` and logcat. Call state and the focused window were read before each input. `uiautomator dump` was used only to move through the system folder picker; an article was loaded in the reader behind the Settings screen at the time.

## Results (measured unless marked)

| Step | Result |
|---|---|
| Install over the old app (`install -r`) | Pass. `firstInstallTime` unchanged (2026-12-04 00:28:48); updated 14:16:51. |
| Library conversion | Pass. 745 s (app log), no error. |
| After conversion | Pass. 49 article packs (233,145 articles), 26 image volumes, `library.lock` present, no `-shm`; a search for "DNA" returned 20 results and the article showed its picture. |
| Old paused import | The Packs screen showed no card for it, and nothing was resumed or forgotten. |
| Version 3 import | Pass. 39 packs, stopped, then the other 10. |
| Final checks | Pass, except that an article once would not scroll. |

Conversion: `library.sqlite` 1,779,216,384 bytes with a 351,835,672 byte `-wal` became 1,163,845,632 bytes. The new file was built as `library.sqlite.new` beside the old one. The screen said "Upgrading your library... Your packs are safe. Keep the app open." with "This can take ten minutes or more, and the bar can stop for a while."

Import: the review screen said "Install 49 packs?" and gave no count of updates. `Install` was tapped at 14:33:32. The app's `Stop after this pack` was tapped at 15:27:33 during pack 39, which finished at about 15:28:15: about 55 minutes for 39 packs. The app then showed "Finishing: preparing search" with "The packs are in place. This is the last part of the job: searches may be slow until it ends. It goes on if you switch to another app." It was at step 129, 3 min 54 s, at the last reading (15:32:14), and was left running.

Peak app memory (`VmHWM`) 399 MiB. Highest battery temperature 31.7 °C. No `AndroidRuntime` or fatal entry in the log captured up to 15:32.

## Second part (19:04 to 19:44)

The app's process had been ended by the system for low memory at 16:14:19, while in the background. `library.sqlite` was then 1,314,144,256 bytes, down from 1,728,753,664, last written 16:00:29. So the first finishing took about 32 minutes at most (inferred: nothing watched its end).

Opened again, the app showed the Packs screen with "Updated 39 packs. Stopped; 10 packs were not tried. Their articles are now in offline search." and `Dismiss`. It offered no way to continue, so the same folder was imported again. The review screen said "Install 49 packs?". `Install` was tapped at 19:08:42; the 39 installed packs were passed over within about 16 s, and the other 10 were in by about 19:22. Finishing took about 3 minutes (about 19:22:06 to 19:25). The summary, left on screen: "Updated 10 packs. 39 were already installed. Their articles are now in offline search."

| Check | Result |
|---|---|
| Article packs | 49, each read as version 3 from the list (two scroll passes, OCR) |
| Image volumes | 26 files; the screen said 75 packs installed |
| "Pythagoras theorem" | 20 results, 1,202 ms, "Pythagorean theorem" first |
| "Muriatic acid" | 20 results, 224 ms, "Hydrochloric acid" first |
| "DNA" | 20 results, 408 ms, "DNA" first |
| Article with picture | "DNA" showed its pictures |
| Footnote `[9]`, then Back | The footnote jumped to its reference and stayed. Back went to the search results, not to the citing place. |

`library.sqlite` ended at 1,460,748,288 bytes, `-wal` 50,832,592; 16 GB free on the card. Peak app memory 407 MiB, highest temperature 32.7 °C, no `AndroidRuntime`, fatal or out-of-memory entry in the logs captured.

## Fault: an article would not scroll

After the second import and a return from the Packs screen, "DNA" was on screen and three swipes (two starting on the picture, one on the text) moved nothing. Search and the ⋮ menu worked, and no ANR was reported. After the menu was opened and closed (Back), it scrolled. Two attempts to repeat it, by opening "DNA" again from search results, scrolled normally.

The article had been read again about once a pack during the imports while hidden behind Settings, and those reads logged "Opened an article" with no "Showed the page". That this left the view stuck is inferred and not tested.

## Also observed

During the first import each of those re-reads took 0.1 to 7.7 s.

## Test conduct

- A tap meant for the menu opened the system folder picker, because the app had reopened on the Packs screen, and one capture was taken of it. It showed the pack folder. It was deleted.
- The second time, the picker was operated by button positions, not a window dump, because an article was loaded behind it.
- The searches and article opens of the checks are now in the app's history, with one further article opened by a mistaken tap.

## Not covered

Chats, bookmarks and history were not examined. The official pack check was not used. One run on one phone.
