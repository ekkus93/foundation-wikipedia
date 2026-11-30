# MOB-003: select text, ask a local model, tap the citation — on the A54 (2026-11-28)

Scope: the MOB-003 acceptance flow ("select text → ask local/remote model → tap
citation → correct paragraph highlight") on a physical phone, the owner's
Samsung Galaxy A54 (One UI, Android 14+). Earlier runs were on an API 35
emulator only.

## Setup

- App: debug build of `3402c1af`, active pack `android-sample`.
- Model: Ollama on the development computer, `qwen35-32k:latest`, reached from
  the phone through `adb reverse tcp:11434 tcp:11434`, so the app sees
  `http://127.0.0.1:11434` and labels it "a server on this device". The model
  really runs on the computer; the request path in the app is the same as for
  a LAN server.

## What the phone showed (two bugs, both fixed)

1. **"Ask about this" never appeared.** Samsung leaves every app's text action
   (`PROCESS_TEXT`) out of selection menus until the user switches it on in the
   menu's own **Manage apps** sheet, and all apps are off by default. The
   WebView's menu on the A54 held only Copy, Select all, Share and Manage apps
   (logged from the action mode). Our item cannot be re-shown, and the reader
   cannot read the selection itself (it runs no JavaScript and must not use
   the clipboard). Fix (owner chose "own menu item, falling back to a hint"):
   the reader's WebView (`SelectionWebView`) adds **Ask about this** when the
   phone hides ours but offers Manage apps; choosing it opens that sheet with a
   short note — "Turn on Foundation Library here, then select the text again."
   Where the WebView shows our action (the emulator, and Samsung once it is
   switched on) the menu is unchanged.
2. **A citation of the article already open was not highlighted.** The reader
   loaded the same URL with `#foundation-cited` added, which the WebView treats
   as an in-page jump: the old document stayed on screen. The existing
   instrumented test checked only the document the app served and the URL, so
   it passed. Fix: when only the fragment would change, the page itself is
   loaded first, then the reader jumps to the cited passage once it has loaded.
   New test `aCitationOfTheArticleAlreadyOpenIsDrawnHighlighted` draws the
   WebView and counts highlight-colour pixels; it failed before the fix
   (`the highlight was not drawn (citation 1)`) and passes after, including a
   second tap from the cited page.

Also fixed: after **Ask about this** the selection menu stayed floating over
the chat sheet (the WebView keeps it open awaiting a reply that never comes);
it now closes. `SelectionMenuTest` (3 tests, real Android menus) covers the
menu rules.

## The flow on the A54 (after the fixes)

With Foundation Library switched on in Manage apps (owner allowed it for the
test; switched off again afterwards):

1. Tide (revision 7002) from the pack; long-press "gravity".
2. Overflow ⋮ → **Ask about this**: the menu closed and the chat sheet opened
   with "Asking about: “gravity”".
3. **Review request** showed the destination (`http://127.0.0.1:11434`, model
   `qwen35-32k:latest`), the question and the one passage containing the
   selection; **Send**.
4. A checked answer with citation **[1] Introduction** arrived in about 6 s.
5. Tapping **[1] Introduction** lowered the sheet to peek and the reader showed
   "Tides follow the Moon's gravity." highlighted (background and left bar)
   and scrolled into view.

Before switching it on, the added **Ask about this** opened Samsung's Manage
apps sheet with the note, as intended.

## Tests

- A54 full instrumented suite: `OK (58 tests)` (live tests not opted in).
- Android unit tests and lint pass.
- CI expectation raised from 54 to 58 instrumented tests. All four workflows
  passed on `3402c1af`: [Android FFI bridge 46196857328](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46196857328)
  (`OK (58 tests)`), [Android install smoke 46196857345](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46196857345),
  [Rust workspace 46196857544](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46196857544),
  [Platform shells 46196857292](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46196857292).

## Rerun after the app id rename (2026-11-30)

App `org.foundationlibrary.reader` at `4e91243c`, a fresh install (the old
`org.foundation.wikipedia` app was removed at the owner's request), pack
`android-sample`, same model and `adb reverse` setup as above.

1. Before Foundation Library was switched on, long-press "gravity" → ⋮ showed
   our fallback **Ask about this** beside **Manage apps**; **Manage apps**
   opened Samsung's sheet, where Foundation Library is listed with the FL icon
   as "Ask about this". It was switched on (the only app on in that list) and
   left on for the owner's checks.
2. Long-press "gravity" → ⋮ → **Ask about this** (now Samsung's own entry for
   our text action): the menu closed and the chat sheet opened with
   "Asking about: “gravity”".
3. **Review request** listed 1 passage from “Tide”, revision 7002
   (Introduction); **Send**. A checked answer with **[1] Introduction**
   arrived in a few seconds.
4. Tapping **[1] Introduction** lowered the sheet and the reader showed
   "Tides follow the Moon's gravity." highlighted with the left bar.

Input was still injected with `adb shell input`; the finger, TalkBack, dynamic
colour and reduced-motion checks remain the owner's.

## Reduced motion, dynamic colour and TalkBack on the A54 (2026-11-30)

The owner asked for all three to be tried and switched back afterwards. The
phone's settings were saved first and compared after: all identical.

- **Reduced motion: works.** With Android's animation scales at 0 ("Remove
  animations"), a screen recording at 60 fps showed the chat sheet moving
  between sizes in 1 frame, both ways (`ChatSheetFrame` reads
  `ANIMATOR_DURATION_SCALE`). With the scales at 1.0 the same move took about
  10 frames.
- **Dynamic colour: works.** A red system palette (set through
  `theme_customization_overlay_packages`) turned the app's top bar, buttons,
  search field and Actions button red; the article keeps its own reading
  colours. One UI's own palette was off before the test. Emptying the setting
  did not undo the overlay, so the three generated `com.android.systemui`
  palette overlays were switched off again, which brought back the original
  colours.
- **TalkBack: not qualified.** TalkBack ran over the app, and the article
  WebView and its text are in the accessibility tree. But input injected with
  `adb shell input` is not handled the way a finger is: swipes did not move
  TalkBack's focus, and some single taps activated controls (a link, the
  Actions button) instead of focusing them. TalkBack still needs a person.

Seen once, not reproduced: after the system colours changed several times
within about a second (each change rebuilds the activity), the reader showed
"Something went wrong with the offline pack." (`packErrorMessage`'s fallback,
used for exceptions that are not pack errors). Four repeats of the same
trigger, with Tide open, and an instrumented test that restarted page loads
mid-way did not show it again. The fallback does not log the exception, so
its type is unknown.

## Not covered here

TalkBack and touch by finger (input here was injected with `adb shell input`)
remain for the owner's by-hand check. A live hosted answer still needs the owner's API key (AI-003).
