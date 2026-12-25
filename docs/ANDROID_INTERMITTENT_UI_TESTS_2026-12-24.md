# Intermittent Android screen tests, 2026-12-24

Three instrumented tests each failed once on the "Android FFI bridge" workflow
(API 35 emulator) and passed on a re-run or on the next commit. Two different
causes were found: one defect in the app, one in how the tests ran it.

## 1. `ReaderRestoreUiTest.recreationKeepsTheOpenChatAndItsQuestion`

**App defect. Reproduced on the JVM.**

Seen in run 51670499974 attempt 1 (`c0d79ff3`) and run 51204682113 attempt 1
(`ab892df9`). The first one's screen dump shows the chat restored with an empty
question:

```
java.lang.AssertionError: Waited 30000 ms for the chat and its question after recreation.
On screen: … Ask about “Moon” · … [field: ] · <Question> · Question · Review request
Busy in the library: nothing
  at org.foundationlibrary.reader.ReaderRestoreUiTest.recreationKeepsTheOpenChatAndItsQuestion(ReaderRestoreUiTest.kt:254)
```

The question lives in `ChatSession` (a ViewModel), written from the field's
`onValueChange`, so it was not a saved-state race. In both failing runs, and in
neither of two passing runs compared, the keyboard restarted its input on the
focused question field shortly before the activity was relaunched. An app does
that when a field's text is changed other than by the keyboard.

Cause: `OutlinedTextField(value: String)` keeps its own `TextFieldValue` beside
the hoisted string. The chat sheet is inside a `BoxWithConstraints`
(`ChatSheetFrame.kt`), a subcomposition that is composed again during layout in
every frame while the keyboard slides in. A layout pass between a keystroke and
the next frame composed the field with the new internal value but the old
string, and put the old text back in the field's buffer. The next frame would
have repaired it; a focus loss before that frame (the activity being destroyed)
wrote the old text over the question.

`ChatQuestionKeptTest` does this in one turn of the main thread (text, smaller
window, focus cleared) and failed with `expected:<[How far is it?]> but was:<[]>`.
Without the layout pass, or with the `TextFieldValue` overload, the text stays.

Fix: `ChatDraft` holds each field's `TextFieldValue` (`ChatSession.kt`), and the
question and hosted-model fields are given it whole (`ArticleChatSheet.kt`). The
cursor position now survives recreation too.

A person could lose the question the same way, but only if the activity was
recreated or the field lost focus within one frame of a keystroke made while
the sheet was being laid out again. The question is still deliberately not put
in saved instance state or on disk.

## 2. `PackSaveUiTest.aPackArticleIsSavedWithWorkOfflineOn`

**Test-setup defect.** Run 51686826987 (`526403a4`):

```
java.lang.IllegalArgumentException: Detected multithreaded access to SnapshotStateObserver:
previousThreadId=51), currentThread={id=2, name=main}. …
  at androidx.compose.runtime.snapshots.SnapshotStateObserver.observeReads(SnapshotStateObserver.kt:772)
  at androidx.compose.ui.node.LayoutNode.calculateSemanticsConfiguration(LayoutNode.kt:1677)
  at androidx.compose.ui.node.LayoutNode.invalidateSemantics(LayoutNode.kt:442)
  …
  at androidx.compose.ui.platform.GlobalSnapshotManager$ensureStarted$1.invokeSuspend
```

## 3. `StorageSectionUiTest.locationsAreListedWhileTheLibrarySizeIsStillBeingCounted`

**Test-setup defect.** Run 51698139101 (`28c94c0d`), process crash:

```
java.lang.ArrayIndexOutOfBoundsException: length=640; index=-101
  at androidx.compose.runtime.composer.gapbuffer.SlotWriter.moveSlotGapTo(SlotTable.kt:4489)
  at androidx.compose.runtime.composer.gapbuffer.SlotWriter.removeSlots(SlotTable.kt:3162)
  at androidx.compose.runtime.composer.gapbuffer.SlotTable.clear(SlotTable.kt:181)
  at androidx.compose.runtime.CompositionImpl.dispose(Composition.kt:983)
  at androidx.compose.ui.platform.WrappedComposition.dispose(Wrapper.android.kt:140)
```

The 640-element array is Compose's slot table; app code indexes no such array.

## Cause of 2 and 3

The tests used `androidx.compose.ui.test.junit4.createComposeRule` and
`createAndroidComposeRule`. Those run the app's coroutines on an
`UnconfinedTestDispatcher`, so a screen effect that returns from
`withContext(Dispatchers.IO)` carries on **on the I/O thread**, writes state and
sends snapshot notifications from there. In the app the same code always
carries on on the main thread. A JVM probe recorded the thread after
`withContext(Dispatchers.IO)` in a `LaunchedEffect`:

| Rule | Effect resumed on |
| --- | --- |
| `junit4.createAndroidComposeRule` | `DefaultDispatcher-worker-1` |
| `junit4.v2.createAndroidComposeRule` | the main thread |

Fix: the instrumented tests use the `junit4.v2` rules, and
`scripts/test_android_compose_test_rules.py` keeps them there.

Not reproduced: neither exception itself. A 90-second JVM stress of effects
returning from `Dispatchers.IO` under the old rule raised nothing (under
Robolectric the test thread and the main thread are one). The attribution of
both exceptions to off-main resumption rests on the probe above, on the
messages (concurrent snapshot observation; a slot table changed under its own
disposal) and on the audit finding no place where the shipped app composes off
the main thread.

The JVM screen tests under `android/app/src/test` keep the old rules: none has
failed this way; four test classes (`ChatDraftTest`, `MenuFocusTest`,
`SettingsLargeTextTest`, `SettingsTitleTest`) failed when moved to the new
rules and were put back unexamined.

## Audit: state written off the main thread

Compose snapshot state and `MutableStateFlow` may be written from any thread;
what is not allowed is composing, measuring or reading semantics on two
threads. None of the writes below does that.

| Where | Written from | State | Verdict |
| --- | --- | --- | --- |
| `rust/RustOfflineLibrary.kt` upgrade observer → `LibraryUpgrade.kt:85` | Rust, I/O thread | `StateFlow` | safe |
| `FolderImport.kt:454`, `:485` and its other `update` calls | worker / I/O | `StateFlow.update` | safe |
| `OfflineArticleSheet.kt:190` `downloaded` | Rust download observer | snapshot state | safe |
| `OfficialPacksSection.kt:219` `progress` | Rust download observer | snapshot state | safe |
| `OfflinePacksSection.kt:540` `rebuildProgress` | Rust rebuild observer | snapshot state | safe |
| `StorageSection.kt:109` `progress` | copy loop, I/O | snapshot state | safe |
| `ArticleChatSheet.kt:408` `progress` | Rust chat progress | snapshot state | safe |
| `OnDeviceModelSection.kt:221`, `:309` `progress` | Rust model observer | snapshot state | safe |
| `OfflinePacksSection.kt:347-348`, `OfficialPacksSection.kt:214-215` review dialog | Rust install reviewer, inside `runBlocking` | snapshot state | writes safe; **the wait was not** (below) |
| `ArticleReader.kt` `shouldInterceptRequest`, `ImageViewer.kt` | WebView thread | reads atomics only, writes nothing | safe |
| `AskSelectionActivity.kt`, `AvPlayer.kt` listeners, WebView callbacks | main thread | — | main |

Progress is reported synchronously from inside the native call, so no report
arrives after the call has returned and order is kept. There are no
`@JavascriptInterface` methods, broadcast receivers or network callbacks.

## Found by the audit: a pack review could hold the library for good

The install reviewer waits on a Rust thread (`runBlocking`) for the person's
answer while the library is held for the change. The wait was not tied to the
screen: an activity recreated with the review open (font size change) dropped
the dialog and its `CompletableDeferred`, and the thread waited for ever.
`RustOfflineLibrary.awaitDecision` now ends the wait as a refusal when the
asking coroutine is cancelled (`PackReviewWaitTest`, which failed before). The
screen path itself was not exercised on a device.

## Found by the repeated runs

On `6325f9cf` two of the first three attempts of run 51722366488 failed.

### `FontScaleRestoreUiTest.aFontSizeChangeKeepsTheArticleAndItsPlace`

A test added the same day, which also failed on `80b16d55` (run 51721448199,
under the old rule): the article came back after the font size change, but not
at its place.

Likely cause, **not reproduced**: the reader ignores scroll events while a
document is loading (`ArticleReader.kt`, the scroll listener), and nothing
looked at where the view was when the load ended. The test could scroll as soon
as the title and height were there, which can be before `onPageFinished`; in
the failing run on `80b16d55` the activity was destroyed 241 ms
after the page finished, against 336 to 555 ms in passing runs. A reader who
scrolls a slowly loading page and then changes the font size would lose the
place the same way.

Fixes, made independently: `5cf299c2` makes the test scroll again until the
reader has stored the place; in the app, a load that ends with no stored place
now records where the view is (`ReaderPlace.loaded`, `ReaderPlaceTest`). A
recreation before `onPageFinished` still loses such a scroll.

### `PackImagesUiTest` (two tests) and `VolumeArrivesLaterUiTest`

**Test environment, not the app.** The figure was drawn, but the screen was
dimmed (white read `#606060`), so the pixel counts failed. The window with
focus was `Application Not Responding: com.google.android.apps.nexuslauncher`
(run 51733164207 attempt 1): the emulator's launcher had hung and its dialog
covered the app. The same colours appear on 2026-12-23 (run 51307318641).
`hide_error_dialogs` was already set, but only after boot, which leaves a
dialog already up. The workflow now also stops the launcher, which closes it.
The hang is random, so this has not been seen to work against a live dialog.

### The stored-place wait in `FontScaleRestoreUiTest`

`5cf299c2` failed every time (five attempts of run 51733164207, both tests,
"The reader never stored the scrolled place"): the app sets the history switch
from its own preference, which undid the test turning it on. `c1a3c4df` reads
the place through a bookmark instead and passed (run 51734953979). This was a
test defect.

## What remains unproven

- That 2 and 3 cannot recur; each failed once in many runs.
- Other `String`-valued text fields (search bar, AI settings) keep Compose's
  second copy. None holds text that must survive recreation through a
  ViewModel, and they were not changed.
