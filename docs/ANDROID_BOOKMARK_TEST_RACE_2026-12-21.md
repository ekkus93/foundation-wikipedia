# Android: Bookmark could be pressed before an article was shown (2026-12-21)

## Symptom

`SavedContentUiTest.bookmarkingAndOpeningHistoryReturnToTheReader` failed 2 of
3 runs of the Android FFI bridge workflow (API 35 emulator) on 2026-12-21:
`ComposeTimeoutException` while waiting 30 s for "Bookmarked “Tide”.".

## Cause

From reading the code. The test's `open()` waited only for the search results
to close and for "Open reader actions", which the bottom bar always shows. The
article loads after that, and `MainActivity` learns of it through
`ArticleReader`'s `onPageShown`. A Bookmark press in between had no page: it
answered "Open an article to bookmark it." and saved nothing. A user could hit
the same gap.

## Fix

- The bar's Bookmark button is disabled while no article is shown (as Back and
  Forward are when they have nowhere to go). The unreachable message is gone.
- The test asserts the button is disabled on the welcome page, and `open()`
  waits for it to be enabled. No timeout was lengthened.

While one article replaces another, the earlier one stays on screen and the
button acts on it.

## Local results

`:app:assembleDebug :app:testDebugUnitTest :app:lintDebug
:app:assembleDebugAndroidTest` (arm64-v8a, JDK 17). Instrumented tests were not
run locally (no device or emulator used).

## CI

To be recorded after push.
