# REM-022: memory on many article opens, and the persisted result cards, on the A54

26 December 2026, 18:16 to 19:31. Follows the `OutOfMemoryError` in [the reads during writes checks](REM_022_A54_READS_DURING_WRITES_2026-12-26.md), and first sight on a device of `67928502` (import summary and removal result kept until dismissed). Test app (`org.foundationlibrary.reader.remtest`) only; the real app was not opened or changed. No code changed and no checklist box is ticked.

## Result

- **Ordinary use did not leak in this run.** 60 distinct large articles in one process, driven by `input` only: Java heap after GC stayed between 10.2 and 17.0 MB.
- **The crash run's pattern does grow the heap: a `uiautomator dump` in each search-and-open.** 14.9 MB to 161.8 MB in 18 opens (about 9 MB per open), the same rate as the crash run. It was stopped there for a heap dump; it was not run to the crash.
- **Repeating the dump on one unchanged page does not grow it:** one step from 22 to 40 MB, then flat over 13 more dumps. A short page: flat.
- **With TalkBack on it grows too:** 8.4 MB to 133.3 MB over 17 articles (about 6 MB each), in the same node cache; nothing tried released it. A crash at about 38 articles is extrapolated, not observed.
- The persisted removal result and import summary passed every check made.
- **What holds it: WebView's accessibility node cache.** At loop 18, 147.4 MB of the 169.9 MB reachable was held only through one cache of 172,112 nodes in Chromium's `WebContentsAccessibilityImpl`. The app held one WebView and one page.

## Build, phone and method

- `16c39445bf50aa88bb57c7dbbe26eb1146298785`; test APK SHA-256 starting `2e61a81f32a2d279563270ce7565e371`; package name checked with `aapt`; `install -r` over the 49-pack version 3 library on the SD card.
- Battery temperature 32.7 to 35.9 °C, thermal status 0 at every reading (the crash run: 39 to 44 °C, status 2 to 3). Battery about 75% at the start, on USB power. Screen on, no call.
- No accessibility service enabled for series 1 to 4 and the result cards (TalkBack was tried later, below). No phone-wide setting changed.
- **Each series is one run.** Each heap reading: `run-as … kill -10 <pid>` (the log then shows `SIGUSR1 forcing GC` and an explicit GC), 2 s, then "Java Heap" and "TOTAL PSS" from `dumpsys meminfo`. The process id did not change within a series.
- Scripts, readings, logs and the heap dump: `tmp/rem022-mem/` (not committed).

## Heap series

### 1. Ordinary use, no accessibility

A new process; search, open the first result at a fixed point, 60 times. Coordinates were found with one dump in an earlier process, which was then killed. The measured run's log has no `UiTestAutomationService` registration. 60 `Opened an article` lines, 60 different lengths, 119,504 to 1,242,050 characters (mean 583,700). Screenshots every 5 opens.

| Opens | 0 | 5 | 10 | 15 | 20 | 25 | 30 | 35 | 40 | 45 | 50 | 55 | 60 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Java heap, MB | 17.0 | 10.2 | 14.2 | 12.6 | 13.2 | 16.5 | 16.1 | 13.4 | 13.6 | 15.0 | 15.6 | 12.8 | 14.9 |
| Total PSS, MB | 233 | 237 | 308 | 251 | 301 | 311 | 406 | 286 | 260 | 322 | 323 | 265 | 262 |

**Flat** (fitted slope 0.01 MB per open).

### 2. Dumps of one large page, no navigation

A new process, "Periodic table" (1,163,568 characters), 15 dumps.

| Dumps | 0 | 1 | 2 | 3 | 4 | 5 | 6–7 | 8–15 |
|---|---|---|---|---|---|---|---|---|
| Java heap, MB | 22.2 | 22.2 | 40.2 | 40.9 | 40.8 | 40.8 | 40.1 | 39.8–39.9 |

The first dump returned 37 nodes (the page's content not yet in it) and added nothing; the second and later returned 23,585 nodes (8.9 MB of XML). **A single step of about 18 MB, no growth per dump.**

### 3. Dumps of a short page

"Pythagoras number" (27,260 characters), 10 dumps, 733 nodes: 15.7 MB at 0 and 1, then 16.4 MB to the end. **Flat.**

### 4. The crash pattern: a dump in each search-and-open

A new process. The queries and order of the crash run's script (`tmp/rem022-a54/m.py`: 16 queries, repeating), one dump on the results screen, then a tap on the first result. Reading every 2 opens.

| Loop | 0 | 2 | 4 | 6 | 8 | 10 | 12 | 14 | 16 | 18 |
|---|---|---|---|---|---|---|---|---|---|---|
| Java heap, MB | 14.9 | 16.9 | 34.6 | 51.3 | 65.3 | 87.7 | 116.3 | 138.5 | 148.0 | 161.8 |
| Total PSS, MB | 240 | 273 | 340 | 362 | 371 | 391 | 425 | 378 | 393 | 407 |

**Climbing, 9 MB per loop.** Loop 1 opened nothing (its dump had only 37 nodes and no result row), so 18 loops are 17 opens. The dumps held 766 to 25,472 nodes and took 3 to 60 s. The dumps of a results screen include the article behind it. The crash run read 150 MB at 14 opens and 237 MB at 24, with no forced GC.

## Heap dump at loop 18

Taken with `am dumpheap` at 161.8 MB, pulled, deleted from the phone, converted with `hprof-conv` and read with a short Python parser (`tmp/rem022-mem/hp.py`, `an2.py`, `an3.py`). Weak, soft and phantom referents were not followed. WebView is `com.google.android.webview` 159.0.8154.107.

| Class (reachable, shallow) | Count | MB |
|---|---|---|
| `android.view.accessibility.AccessibilityNodeInfo` | 172,113 | 40.9 |
| `java.lang.Object[]` | 526,711 | 29.0 |
| `byte[]` | 477,061 | 19.7 |
| `android.graphics.Rect` | 517,057 | 11.8 |
| `int[]` | 182,091 | 11.5 |
| `java.lang.Integer` | 781,703 | 8.9 |

One shortest chain from a GC root; 300 of 301 sampled nodes are reached by it:

```
JNI global: org.chromium…DevicePosturePlatformProviderAndroid
  -> b: org.chromium.content.browser.webcontents.WebContentsImpl
  -> e: …webcontents.WebContentsObserverProxy
  -> b: WV.xm1 -> a: java.util.ArrayList -> elementData[]
  -> []: WV.ly2
  -> b: org.chromium.content.browser.accessibility.WebContentsAccessibilityImpl
  -> B: android.util.SparseArray (mSize 172112) -> mValues[]
  -> []: androidx.core.view.accessibility.AccessibilityNodeInfoCompat
  -> a: android.view.accessibility.AccessibilityNodeInfo
```

(`B`, `b`, `e` and the `WV.` classes are WebView's shortened names.)

- **Retained:** with field `B` cut, 147.4 MB (4,027,885 objects) becomes unreachable.
- **One page, one view:** one `AwContents`, one `SelectionWebView`, one `uniffi.wiki_ffi.ReaderPage`, one `ReaderContent$Article`. No earlier page's document is held by the app.
- **The count matches the dumps:** the 17 dumps after the first returned 174,132 nodes between them (app controls included), against 172,112 cached. So the cache kept the nodes of earlier pages after they were replaced (inferred from the count; which page each node came from was not read).

`am dumpheap` did not restart or visibly disturb the process. The forced GCs did not either.

## TalkBack check

27 December, 04:03 to 04:29 (26.5 minutes with TalkBack on), one run, one process (pid 5970). Same build. TalkBack 17.2 (`com.google.android.marvin.talkback`), turned on through the secure settings with the owner's approval, test app only. No `uiautomator dump` was run.

**How it was driven.** `input tap` and `input swipe` bypass TalkBack, so a temporary virtual touchscreen (`uinput`) made the gestures: explore by touch, next-item swipes and double-taps. Text was typed with `input text`. Per article: search, open the first result, touch inside the article, then 15 next-item swipes. The heap was read after a forced GC, as in series 1.

| Distinct articles opened | Java heap after GC, MB | TOTAL PSS, MB | Battery, °C |
|---|---|---|---|
| 0 | 8.4 | 208.1 | |
| 1 | 38.2 | 286.8 | 30.8 |
| 3 | 57.6 | 301.9 | 31.3 |
| 4 | 69.3 | 308.4 | 31.7 |
| 6 | 71.5 | 301.0 | 32.2 |
| 8 | 87.4 | 312.6 | 33.1 |
| 10 | 95.2 | 320.5 | 33.4 |
| 12 | 113.6 | 349.1 | 33.8 |
| 14 | 127.4 | 367.8 | 34.4 |
| 16 | 129.9 | 346.9 | 34.8 |
| 17 | 133.3 | 322.9 | 34.9 |

- **The heap climbs with TalkBack on: about 5.9 MB per article** from 1 to 17 articles (measured).
- **Extrapolation, not measured:** at that rate the 256 MB limit would be reached at about article 38 (roughly 35 to 40). The run was not taken to a crash.
- 17 articles, not the 40 planned: the 30-minute limit ran out. The 150 MB mark was not reached. The one-article series (T2) was not run.
- **The reading was shallow.** In the screenshots sampled, TalkBack's focus was mostly near the top of the article, and on some it stayed on the whole page. A person reading further may grow the cache faster or no faster; this run does not say.
- Some searches failed in the script (focus did not reach the search field or the first result) and opened nothing; they are not counted. The script was corrected twice during the run.
- No crash: the pid stayed 5970, and logcat from 04:00, as far as its buffer still held it, had no `OutOfMemoryError` or `FATAL EXCEPTION` line.

**What held it.** A heap dump at 133 MB (deleted from the phone and, after analysis, from the computer): 144.7 MB reachable, of which **121.8 MB is held only through `WebContentsAccessibilityImpl`'s node cache**, the same field as in series 4, with 139,576 entries. One `SelectionWebView`, one `AwContents`, one `ReaderPage`.

**Nothing tried released it** (a few MB at most), all in the same process:

| After | Java heap after GC, MB |
|---|---|
| Opening and closing the `Offline copy` sheet, 60 s idle (TalkBack on) | 137.3 |
| TalkBack turned off | 132.2 |
| Settings screen | 132.4 |
| Back to the article, 60 s idle | 132.4 |

The `Offline copy` sheet was opened by a tap meant for `Settings`; nothing in it was pressed.

**Earlier attempts** (26 December 20:09 to 27 December 00:38) gave no series: an incoming call ended the first, TalkBack's notification permission prompt the second, the harness's own focus check the third, and the session's permission control blocked a fourth until the owner approved again. In the first, a scripted tap near the top of the screen may have hit the call banner as the call was answered; later attempts watched call state and focus continuously and kept taps lower.

**Start of this run.** The test app came up with a system file picker it had opened earlier still on top. The app was relaunched with a cleared task; nothing was tapped in the picker. The script's one Back on TalkBack's permission dialog closed it, with nothing allowed or denied.

Scripts and logs: `tmp/rem022-tb2/` (not committed).

## What this says about the crash

Inferred from series 1, 2, 4 and the heap dump: the two crashes came from the measurement script's `uiautomator dump` before each tap, not from the app keeping pages. Each dump makes WebView build and cache a node for every element of the article; the cache is not emptied when the reader loads the next article.

This is not only a test matter. **With TalkBack on, the same cache grew by about 6 MB per article** (see the TalkBack check), so a TalkBack user reading long articles in one session would be expected to run out of Java heap after roughly 35 to 40 of them. That figure is an extrapolation from 17. Whether the app can have the cache dropped (a new WebView per article, for one) was not investigated.

## Persisted results (`67928502`)

Screenshots with an `INDEX.md`: `tmp/restyle-shots/device-r6/` (not committed).

| Check | Result | Seen |
|---|---|---|
| Remove `enwiki-cs-01`, leave and return while removing | Pass | `Removing enwiki-cs-01…` card back; both import buttons disabled; the pressed button read `Removing…`, disabled |
| Removal ends while another screen is up (`enwiki-cs-02`) | Pass | On return `Removed enwiki-cs-02.` with `Dismiss`; 47 packs |
| Result after the process is killed | Pass | `Removed enwiki-cs-01.` and `Dismiss` shown, already while the library was still opening |
| Dismiss, kill, reopen | Pass | No card |
| Folder import, Home, job ends, process killed unopened, reopen | Pass | `Installed 2 packs.` / `47 were already installed.` / `Their articles are now in offline search.` with `Dismiss` |
| Dismiss, kill, reopen | Pass | No card |
| Update all | Skipped | Nothing to update was offered |
| State at the end | Pass | 49 rows read on the Packs screen, all version 3; the merge had ended (result record written, no note); searches returned results |

**Where the card sits.** The removal card lies over the bottom of the list, just above `Import a folder of packs`: no scrolling is needed, and it covers the rows behind it. The import summary is in the list, below `Import a .wpack file`, and was visible without scrolling at the top of the list. Returning to the Packs screen starts at the top of the list.

`Dismiss` on the import summary was seen only after the merge had ended: the app was not opened while search was still being prepared, so the no-`Dismiss` state was **not observed**.

## Anomalies

- A first attempt, 17:37 to 17:53, stopped without input: another app was in front. At 18:16 Home was pressed once to leave it, with the owner's approval.
- Tapping `Install` brought up the system notification permission prompt for the test app. `Allow` was tapped; the permission was revoked at the end and the `USER_SET` flag cleared.
- `Search is still being prepared: results are complete but may be slow.` was on the pack screen during the first removal (the earlier record had not observed it then).
- The first dump of a new process returns a short tree (37 nodes).
- No `OutOfMemoryError` or `FATAL` line in the logs of series 1 to 4.

## State left

49 packs, version 3, merge ended. Night mode yes, font scale 1.1, stay-on 15, both rotation settings 0, no accessibility service, notification permission revoked. Launcher in front. Real app 0.1.0, last updated 2026-12-22 06:54:39. No log buffer was cleared.

## Not covered

- A TalkBack run to the crash, a second TalkBack run, deeper reading of each article, or any other accessibility service.
- A run of series 4 to the crash; a second run of any series; a control on the older build.
- Whether the cache is ever released over a long idle, or when a memory warning arrives.
- The import summary after a killed job, after Stop, with a failed pack, and Update all's summary.
- A removal that fails; light theme; the real app.

## After the fix

27 December, 08:08 to 08:45, one run. Build `ad083548`, which includes `a9d1961e`, `181ff69e` and `60493219` (each article in a WebView of its own, the one before destroyed). Test APK SHA-256 `88c42cee41baec44c99cde0f122ca6349981a2266930ba2a6f5bd9b2b1c696d7`, package checked with `aapt`, installed with `install -r`. Test app only; 49 packs; no TalkBack or other accessibility service.

**Verdict: the growth is gone under `uiautomator dump`** (measured). TalkBack itself was not tried after the fix.

### The series 4 method had to change

Series 4's one dump on the results screen no longer reaches any article: those dumps returned 70 or 71 nodes, against thousands before. With a view per article, the first dump against a view that has not been asked yet returns a short tree (38 nodes on an article screen), and the second returns the whole article (measured on one page: 38, then 3,782 twice). A first attempt with the old method (11 loops) was stopped as it tested nothing.

So each loop was: search, open the first result, **two dumps on the article screen**, and the second one's node count checked. A heap reading after a forced GC every 2 loops. 40 loops, one process (pid 13545), 16 queries repeating. Every loop's second dump returned the full tree: 2,155 to 25,441 nodes, mean 10,604.

| Loops | Java heap, MB | Native heap, MB | TOTAL PSS, MB | WebViews | Battery, °C |
|---|---|---|---|---|---|
| 0 | 14.0 | 41.8 | 245.6 | 1 | 28.7 |
| 2 | 20.1 | 41.8 | 269.5 | 1 | 29.2 |
| 4 | 24.2 | 36.6 | 255.2 | 1 | 29.7 |
| 6 | 30.2 | 37.0 | 269.1 | 1 | 30.1 |
| 8 | 24.1 | 36.9 | 252.8 | 1 | 30.5 |
| 10 | 25.7 | 30.4 | 250.8 | 1 | 31.0 |
| 12 | 36.0 | 32.0 | 278.5 | 1 | 31.6 |
| 14 | 14.0 | 27.9 | 235.2 | 1 | 31.9 |
| 16 | 16.5 | 32.5 | 240.5 | 1 | 32.0 |
| 18 | 16.4 | 33.8 | 242.2 | 1 | 32.3 |
| 20 | 23.5 | 34.2 | 254.7 | 1 | 32.7 |
| 22 | 27.8 | 15.8 | 208.7 | 1 | 32.9 |
| 24 | 23.4 | 22.6 | 261.7 | 1 | 33.3 |
| 26 | 25.2 | 27.3 | 265.6 | 1 | 33.6 |
| 28 | 35.3 | 29.6 | 285.7 | 1 | 34.2 |
| 30 | 13.6 | 30.7 | 241.7 | 1 | 34.4 |
| 32 | 16.2 | 28.6 | 243.8 | 1 | 34.4 |
| 34 | 16.0 | 27.3 | 245.9 | 1 | 34.7 |
| 36 | 23.0 | 28.9 | 259.6 | 1 | 34.9 |
| 38 | 29.2 | 31.0 | 272.4 | 1 | 35.0 |
| 40 | 23.2 | 31.3 | 261.6 | 1 | 35.2 |

| Criterion | Result | |
|---|---|---|
| 40 loops in one process | Pass | pid 13545 throughout |
| No reading above 60 MB | Pass | highest 36.0 MB |
| Mean of loops 32-40 at most 10 MB above mean of loops 4-12 | Pass | 21.5 against 28.0 MB |
| 1 or 2 WebViews | Pass | 1 at every reading |

Native heap and PSS did not climb either: means 34.6 and 261.3 MB in loops 4-12, 29.4 and 256.7 MB in loops 32-40. Before the fix, series 4 was at 161.8 MB of Java heap at loop 18. The two methods differ, so the figures are not a like-for-like pair; this one walks the whole article after every open.

### Ordinary use and open times

20 distinct articles in a fresh process, `input` only. Times from just before the tap to `Showed the page`, as in [the old and new build reads](REM_022_A54_OLD_VS_NEW_READS_2026-12-27.md).

| Opens | Java heap, MB | Native heap, MB | TOTAL PSS, MB |
|---|---|---|---|
| 0 | 15.3 | 43.2 | 248.1 |
| 5 | 16.4 | 124.2 | 340.3 |
| 10 | 15.2 | 123.1 | 338.9 |
| 15 | 14.2 | 63.8 | 276.8 |
| 20 | 14.0 | 132.5 | 330.0 |

- Native heap and PSS move up and down without a trend. Series 1, before the fix, swung similarly (46 to 193 MB native, 233 to 406 MB PSS).
- **Open time: median 0.81 s, 90th percentile 1.56 s, worst 1.67 s** (20 opens). Idle opens before the fix: median 1.03 s, worst 1.68 s (12 opens of six queries). No slowdown seen. The query sets differ; for the six in common the single new opens were 1.67, 0.52, 1.41, 1.56, 0.99 and 0.77 s. The slowest was the first open of the process.

### Following a link, and Back

"Photosynthesis", scrolled, the link "carbohydrates", then system Back, recorded once with `screenrecord` (video deleted; cropped frames in `tmp/restyle-shots/device-r6/view-fix-link-and-back.png`, not committed). Times are from frame timestamps.

- **Back returned to the same article at the same place:** no pixel differed in the article area between the screenshots before the link and after Back.
- **No white flash.**
- **A blank between articles:** the reader's background, then a near-black panel, then the new page. About **0.17 s** following the link and **0.28 s** going Back.
- **On Back the article showed at its top for about 0.1 s** before jumping to the saved place.
- The old build was not recorded, so whether the blank or the jump is new with the fix is not known.

### Not covered

- **TalkBack after the fix.** It stays connected, so it may load a new view's tree differently from a dump; where its focus lands after a link or Back was not seen either.
- The other ways a page is laid out again (theme, images notice, a volume installed), online articles, chat citations, "Ask about this", image zoom.
- Light theme, a second run, the real app.

## After the old article is kept until the new one is drawn

27 December, 09:27 to 10:03, one run. Build `bf181e83`, test APK SHA-256 `2acb0392518375151f8f9b8d8976a0326295c173cf929e1536e5b9c2d4020eed`, package checked with `aapt`, installed with `install -r`. Test app only, 49 packs, night mode, no accessibility service.

| Check | Result |
|---|---|
| A covered WebView reports that it is drawn | Pass |
| No blank or near-black frame between articles | Pass |
| Quick link and Back sequences | Pass, with taps on a covered page ignored |
| An in-page (citation) link jumps to its place | **Fail**: it jumps, then snaps back (no 2 s wait) |
| Memory, 40 loops | Pass |

### The draw report and open times

`Showed the article without a report that it was drawn` did **not** appear: 0 lines in the log of the whole run (88 `Showed the page` lines).

Times for 14 opens by search, link and Back, while `screenrecord` was running:

| From just before the input to | Median | Worst |
|---|---|---|
| The new article on screen (from frame clock stamps) | 1.01 s | 1.67 s |
| `Showed the page` in the log | 0.91 s | 1.62 s |

The run before had a median of 0.81 s and a worst of 1.67 s (log line, 20 search opens, nothing recording). The mix of opens and the recording differ, so no difference in speed is claimed either way.

### Frames

Recordings with `screenrecord` (deleted; frame strips in `tmp/restyle-shots/device-r6/article-change-*.png`, not committed). No frame of the article-change recordings had an empty or near-black page area.

- **Link and Back** ("Photosynthesis", scrolled, "carbohydrates", system Back): each was one change from one article to the next. Photosynthesis never showed at its top on Back.
- **First open after restarting the process:** the welcome page stayed until Photosynthesis appeared; no near-black panel. The app's launch itself was not recorded.
- **After tapping a search result**, the article that was open before shows under the closing keyboard for up to about a second, then the new one.
- **When the search bar is hidden**, a link tap brings it back and the old article drops 204 px for about 0.35 s before the new one replaces it.

### Quick navigation

Each input was checked for call state and focus on the phone first, which makes the real gaps 0.4 s or more.

| Sequence | Ended on | WebViews after |
|---|---|---|
| Link, Back before the new page was seen | Photosynthesis | 1 |
| Link, Back, link, Back (1.6 s apart) | Photosynthesis | 1 |
| Link "carbohydrates", then link "phytoplankton" 0.4 s later | Carbohydrate: the second tap was ignored | 1 |
| Back, then link "phytoplankton" | Phytoplankton | 1 |

A tap on a covered page does nothing, while Back still works. In a first sequence (link, Back, link, Back, link, from an article opened from search results) the middle tap was ignored in this way, so the second Back went to the results list and the last tap opened the row under the finger. WebViews read 2 after that sequence, with no forced collection.

### Fail: the first jump to an in-page anchor is undone

"Early life of Isaac Newton", opened from search and scrolled by one swipe.

1. Tap the citation `[1]`: the references appear, and about 0.2 s later the page is back where it was.
2. Tap `[1]` again: it jumps and stays.
3. Tap note 2's `^` (another anchor): the page jumps to `[2]`, and about 0.08 s later is back at the references.

**Cause, inferred from the code, not proven:** the jump fires `onPageFinished` again for the same document, which finds the saved scroll position and restores it (`ArticleReader.kt`, `val saved = article?.takeIf { it.fragment == null }`). A second jump to the same anchor does not fire it. The same restore is in `16c39445` and `cef4a034`, so the fault is probably older than the change checked here; neither was run for this. Contents-list links are the same kind of link and were not tapped.

### Memory

Method of the check above (two dumps on each article screen), one process (pid 21201), 40 loops, every second dump a full tree (2,155 to 25,441 nodes).

Java heap after GC, MB, by loop: 0: 14.0, 2: 20.4, 4: 25.4, 6: 31.8, 8: 25.5, 10: 25.2, 12: 34.3, 14: 12.7, 16: 15.1, 18: 15.0, 20: 21.8, 22: 27.9, 24: 22.0, 26: 23.8, 28: 34.2, 30: 12.3, 32: 14.8, 34: 14.6, 36: 21.5, 38: 27.5, 40: 21.6.

| Criterion | Result |
|---|---|
| One process | Pass |
| No reading above 60 MB | Pass, highest 34.3 MB |
| Mean of loops 32-40 at most 10 MB above mean of loops 4-12 | Pass, 20.0 against 28.4 MB |
| 1 or 2 WebViews at every reading | Pass, 1 |

Native heap means went from 50.1 to 32.9 MB and PSS from 281.0 to 253.6 MB over the same windows.

### Not covered

TalkBack or any accessibility service (including touches and focus while a page is covered), light theme, theme change or a volume installed, online articles, chat citations, "Ask about this", image zoom, contents-list links, a second run, the real app.
