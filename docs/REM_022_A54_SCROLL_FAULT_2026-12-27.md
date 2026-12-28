# REM-022: the article that would not scroll on the A54

27 December 2026. An attempt to reproduce the fault recorded in `REM_019_1_A54_REAL_APP_UPDATE_2026-12-27.md`. **It did not reproduce (0 of 25 trials). The cause is not known and no code was changed.** No checklist box is ticked.

## Setup

Test app `org.foundationlibrary.reader.remtest` on the A54, a debug build of `4828e8ef` with two temporary additions that are not in the branch:

- logging of the article view's touches, scroll offset, content height, height, visibility, cover, loads, page-finished and draw callbacks;
- a broadcast that made the reader read its article again. It could keep the document the same, change it (so the WebView loaded it again), or make the article briefly absent (so the view was replaced).

The library had 49 article packs and no image volumes, so articles showed no pictures. Articles were DNA articles of 57,000 to 137,000 CSS px. Both additions were removed afterwards and a clean build of `4828e8ef` was installed.

## Trials

Each trial covered an open article with Settings, did what the row says, returned with system Back, swiped up twice with `adb shell input swipe`, and compared screen captures and the logged scroll offset.

| Trials | While covered | Result |
|---|---|---|
| 1 | Nothing | Scrolled |
| 8 | 1 to 10 re-reads, 0.05 to 3 s apart; document changed, unchanged, or article briefly absent; some with no pause before the swipe | All scrolled |
| 5 | From the Packs screen; four of them after the process was killed in the background and restored, so the article view was made and loaded while hidden | All scrolled |
| 1 | Process killed and restored under Settings, no re-read | Scrolled |
| 4 | Article freshly opened and near its top; three with the process restore | All scrolled |
| 3 | Re-reads while the app was in the background, one after a 45 s wait | All scrolled |
| 3 | Return immediately after a re-read (0.1 to 0.3 s); one 90 s wait after a restore | All scrolled |

No new entry for the app appeared in the crash log.

## Measured

- A re-read that gave the same document did not load the WebView: it logged "Opened an article" and no "Showed the page".
- A re-read that gave a changed document did load it while hidden, and usually logged "Showed the page" while the view was still invisible. With re-reads 0.1 s apart, the last load finished only after the return.
- A hidden load finished with the view at offset 0. The saved place was back by the swipe.

## Inferred, not measured

- The hidden re-reads in the real run logged "Opened an article" with no "Showed the page". By the first measurement and the code (`view.tag != loaded`), those did not load the WebView. That makes the earlier suspicion, that hidden reloads left the view stuck, less likely. It does not clear whatever else changed during the real imports.
- A cover stuck over the view is unlikely: a re-read of the same article makes no new view, and a cover is removed after 2 s at the latest.

## Not covered

- Real pack installs or removals, the import service, the system folder picker, or their memory and processor load.
- Image volumes and pictures (two of the three failed swipes started on a picture).
- Screen off and on, half an hour or more in the background, thermal or memory pressure.
- The release build. A finger rather than `adb` swipes. Three swipes (each trial used two).

## If it happens again

Before opening the menu, capture without touching the app:

1. `adb shell dumpsys activity top` for the app: the view tree shows each view's visibility and bounds, including a second WebView or a cover over the article.
2. A screen capture, one swipe, and another capture.
3. `adb logcat -d` for the app.

The release build logs nothing about touch or scroll. One log line at each touch down and up in the reader (scroll offset, content height, view height, visibility, covered) would separate the cases:

| Log after a swipe | Points to |
|---|---|
| No touch reaches the article view | Something above it took the touch (cover, overlay, Compose) |
| Touch arrives, offset unchanged | The WebView or its renderer did not act on input |
| Offset changes, picture does not | A stale frame (drawing, not input) |
