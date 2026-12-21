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

Exact head `7a843d62ee4337f43a5e99a4bee6dc72b192f88c` (test `0f7a5cef`, fix): Android FFI bridge 50925421540 (instrumented tests on the API 35 emulator, including `SavedContentUiTest`), Android install smoke 50925421508, Rust workspace 50925421488 and Platform shells 50925421498, all succeeded.
