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
