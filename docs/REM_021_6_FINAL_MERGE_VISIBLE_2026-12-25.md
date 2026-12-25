# REM-021.6: the merge after a batch is part of the job

25 December 2026, Android. The [49-pack import on the A54](REM_021_6_A54_BOUNDED_MERGE_IMPORT_2026-12-25.md) spent 11.5 minutes and 2.8 GB merging the search index after the screen said the packs were installed and the progress notification had gone. Not run on a phone or emulator. No checklist box is ticked.

## Before (at `4f8d1c27`)

| Question | Answer |
|---|---|
| Where the merge ran | In the library's own coroutine scope (`RustOfflineLibrary.kt:67`, `:77`), started 5 s after the batch ended (`SearchMergeSchedule.kt:28-33`, `:52`). Not in the worker. |
| What had ended by then | The run cleared its record and published "Installed N packs." (`FolderImport.kt:523`, `:531`; Update all `:413-416`), and the worker returned (`:612`), ending the foreground service, its notification and WorkManager's wake lock. The process was an ordinary one: the system could stop it, and the phone could sleep. |
| After a death or a swipe away | Nothing was recorded as owed and no work was queued. The merge went on only when something next opened the library (`RustOfflineLibrary.kt:152`). |
| Stopping it | No way. |
| Search meanwhile | The merge changes no result (`search_merge.rs`, and the export's documentation). On the A54 searches took up to 9.9 s during the import, 0.4–1.1 s after. |
| Told to the user | Nothing. |

## Now

The folder import and Update all run the merge themselves (`SearchMergeSchedule.finish`), inside the worker. The record on disk (`PendingImport`) has a new state: the installs are over and the merge is `FINISHING` or `DEFERRED`. The summary is kept in it and told only when the merge ends.

| Case | What happens |
|---|---|
| Finishes | The card and the notification show the phase until the merge returns. Then the summary, ending "Their articles are now in offline search." Files that could not be installed stay owed, as before. |
| Stop during the installs | As before, stops after the pack; the merge of what was installed then runs, with its own Stop. |
| Stop during the merge | Takes effect before the store's next step. The summary says search is still being prepared. Opening the pack screen again in the same process does not restart it; "Finish preparing search now" does. It goes on as a job when the app next starts (`resumeSearch`). |
| Process killed, phone restarted | The record says `FINISHING`. WorkManager runs the worker again, or the app's start or the pack screen hands it over again. Nothing is installed again. |
| The system stops the work | The state is not left "running"; the worker asks to be run again. |
| Swiped away, other app | The foreground service and notification stay through the merge. If Android kills the process, as above. |
| Merge fails, library closed or card out | Deferred, with the same words as after Stop. |
| Update all | The same, for every way a run ends except one that is going to run again. |

While the job is finishing, import, remove and update buttons stay disabled, as during the installs. Stop frees them. On the A54's figures that is up to 11.5 minutes.

### Progress

The bar is **indeterminate**. `merge_search_index` returns a step count only when it has ended, and calls no progress function. It does ask `is_cancelled` before every step, so the app counts those questions and shows the step number and the time so far. No export or crate changed. A real fraction would need the store to estimate the work left (for example the pages of the segments still to be merged, from the structure record it already reads) and report it through the observer between steps.

### Words

| Where | Text |
|---|---|
| Card title | Finishing: preparing search |
| Notification text | Finishing: preparing search (step N), with a moving bar and a running clock |
| Card | Step N, mm:ss so far. The number of steps is not known. |
| Card | The packs are in place. This is the last part of the job: searches may be slow until it ends. |
| Card | It goes on if you switch to another app. |
| Buttons | Stop for now / Stopping… ; Finish preparing search now |
| System stop | Preparing search will continue shortly. |
| Last line of a deferred summary | Search is still being prepared, so searches may be slow. It continues when the app next starts. |
| Note during a batch | Packs are being installed: searches may be slow, and packs not installed yet are not searched. |
| Note during a merge | Search is still being prepared: results are complete but may be slow. |

The note is above offline search results, and on the pack screen when no job is running. Search is not blocked. It is not shown for Wikipedia results, nor for a deferred merge that is not running.

## Single installs and removals

A single-file install, or a removal, is not a job: the merge starts 5 s later in the app's process, with no notification, and goes on at the next opening if the process dies. The note now appears once such a merge has run 10 steps (500 pages, about 2 MB of index, each), so a settled or nearly settled library says nothing.

**There is no useful upper bound on that merge.** The final merge joins segments of a level two at a time, so one pack can set off a rewrite of a large part of the index, and a removal that takes a segment past 40% deleted rewrites it. The host measurements show a few hundred MB written per single update with its merge, and 526 MB after removing 26 of 32 packs. Silent is reasonable for seconds; at minutes the merge would deserve the foreground job too. That is not done, and how long it takes on a phone is not measured.

## Tests

- `test(rem-021)` first: `theImportIsNotDoneWhileTheFinalMergeRuns` and `theUpdateIsNotDoneWhileTheFinalMergeRuns` failed on the old code.
- `FolderImportFinishingTest`: the step and notification, Stop, Stop before the restored job runs, resumption at app start, restore after process death, a system stop, a failing merge, owed files, the record's round trip, Update all not blocked by an owed merge.
- `UpdateAllRunTest`: Stop while an update finishes.
- `SearchMergeFinishTest`: step counting, stop, changes during a job's merge, what is said to searches and when, library closing and cancellation.
- `SearchPreparationUiTest`: the finishing card and the notes.

No instrumented test was added or removed.

## To check on a phone

1. Import a few large packs: the notification and card stay through the finishing phase, the clock runs, and the step number moves. How many steps and how long a step takes.
2. Stop during finishing: how long until it takes effect. Then "Finish preparing search now", and a restart of the app.
3. Swipe the app away, and separately `am kill`, during finishing: the merge goes on or comes back, with its notification.
4. Screen off and app in the background through a long finishing phase: whether it keeps going, and whether Android 15's limit on `dataSync` services matters.
5. The note above results during an import and during finishing; searches stay usable.
6. A single install and a removal at full library size: how long the silent merge runs, to decide whether it needs the job.
7. TalkBack: the finishing title is announced once.
