# REM-021: continuing a stopped folder import

27 December 2026. **Not tried on a phone.** No checklist box is ticked.

## Gap

On the A54 a 49-pack import was stopped after 39 packs ([REM-019.1](REM_019_1_A54_REAL_APP_UPDATE_2026-12-27.md)). The summary offered only `Dismiss`, so the folder had to be chosen again, and the review asked about all 49.

## Behaviour

- The stopped summary has `Continue` beside `Dismiss`. `Continue` installs the packs not tried, without the folder picker or the review.
- `Dismiss` gives the offer up and releases the folder permission. If the search merge was left for later, it stays owed.
- If some packs failed before the stop, the import is shown as unfinished, with `Continue` (failed and untried packs) and `Forget this import`.
- If the folder cannot be read, or a file is no longer in it, the summary says so and also offers `Choose the folder again`.
- Starting an Update all or another folder import gives the offer up. Cancelling the folder review does not.

## Storage

The existing record, `pending-folder-import.txt`, keeps the untried file names, a `stopped` line and a `choose again` line. The folder's read permission is kept while names are owed. `Continue` is the existing `FolderImportRun.retry`. A stopped import is never run by itself.

## Tested (JVM and Robolectric only)

`ContinueStoppedImportTest` and `a11y/ContinueImportButtonsTest`: stop then continue installs only the rest; a new process between the two; a process killed while finishing; finishing runs after a stop; permission refused, folder unlisted and file gone; `Dismiss`, also with the merge left for later; a second stop; a failed pack before the stop; a stop after the last pack; Update all.

The fakes stand in for the library, the document provider and WorkManager. The instrumented tests were compiled, not run.

## Not tested

- Anything on a phone or emulator: the look of the two buttons, a real folder permission surviving the app being ended, a real card removed.
- The whole Packs screen with `Continue` tapped (it needs the native library); the buttons are tested on their own.

## Limits

- `Continue` takes only the file names owed. Files added to the folder since are not installed; a file replaced under the same name is checked and installed like any other.
- Unchanged from before: the Stop itself is not recorded until the pack being installed is done, so a process ended in between resumes the whole import by itself.
- Unchanged from before: `Stop` pressed after `Continue` (or after a restart) but before the job has started drops what is owed, offering nothing.

## The review's counts

The review still says `Install N packs?`. Telling installed packs apart means reading each file's header through the library. The import does that now, and on the A54 passing over 39 installed packs took about 16 s (REM-019.1), which is too long to hold the question back. `Continue` skips the review, so it does not arise there.
