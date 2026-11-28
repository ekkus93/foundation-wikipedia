# MOB-004 — Settings return, real process death and a cold-start drawing fix (2026-11-28)

Code: `f8b7b86d`.

## Leaving Settings

New instrumented test `ReaderRestoreUiTest.leavingSettingsReturnsToTheSameArticleAtTheSameScrollPosition`:
- It opens *Moon*, scrolls half way, opens Settings from the action button, then goes Back.
- The reader is the same WebView object, never reloaded, showing *Moon* within 2% of the same place.
- The open chat surviving Settings was already covered by `StreamedDraftUiTest.leavingSettingsReturnsToTheOpenChatWithItsQuestionAndHeight`.
- It passed on the A54 (`ReaderRestoreUiTest` `OK (3 tests)`) and in CI.

## Real process death on the A54

`recreationReturnsToTheSameArticleAtTheSameScrollPosition` recreates the activity inside the test process. This run killed the process the way Android does under memory pressure:
- In the app, the offline pack was searched for "tide", *Tide* (revision 7002) was opened, and its link opened *Moon* (revision 7001), which was then scrolled down.
- Home was pressed; `am kill org.foundation.wikipedia` then left no process, while the task stayed in Recents with its saved state (`mHaveState=true`, about 2.5 KB).
- The app was reopened from Recents, in a new process.
- Result:
  - *Moon* was shown at the same paragraphs.
  - The screenshot matched the one taken before the kill except for a new notification icon in the status bar.
  - The search text was kept.
  - Back went to *Tide*.
- Each step was checked from the accessibility tree by a script (`tmp/pd.sh`, not committed). Screenshots that showed the owner's home screen were deleted.
- Relaunching with `monkey` instead of Recents starts a fresh activity and shows the welcome page. That is how the launcher intent behaves, not lost state.

## Cold-start drawing fix

- **The bug.** On the A54, after every cold start (also on the build before online reading, `afe63840`), the source chips and search box were not drawn: their area showed the page background. The accessibility tree had them in place, and taps on them worked. They appeared only after the WebView next redrew, for example on a scroll. Logcat shows Samsung renders this app with Vulkan.
- **The fix.** The reader asks its WebView to redraw once a page has finished loading (`postInvalidateOnAnimation`, then again after 300 ms).
- **Checked.** Three cold starts in a row then showed the chips and search box, as did the Recents relaunch above.

## CI

On `f8b7b86d` all four workflows passed:
- [Android FFI bridge 46167570249](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46167570249) (`OK (52 tests)`)
- [Rust workspace 46167570274](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46167570274)
- [Android install smoke 46167570269](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46167570269)
- [Platform shells 46167570270](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46167570270)

The full suite also passed on the A54 (`OK (52 tests)`).

## Not covered

- **Live pages.** A live Wikipedia page after process death is re-fetched; that was not tried on the device.
- **Bookmarks and history.** Live pages still have no bookmarks or history.
