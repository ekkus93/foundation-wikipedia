# REM-021.6: the cause of a storage error now reaches the screen and the log (2026-12-24)

Follows [REM_021_6_V3_UPDATE_STORAGE_ERROR_2026-12-24.md](REM_021_6_V3_UPDATE_STORAGE_ERROR_2026-12-24.md). Requirement: [R-021](WIKIPEDIA_AI_READER_REMEDIATION_SPEC.md#r-021). No checklist box is ticked.

**This does not explain the two failed updates on the phone.** Their cause is still unknown. It is what a next failure needs to be explained.

## What was lost before

- `From<wiki_store::LibraryError>` in `wiki-ffi` turned every database error, I/O error and unsafe directory into `LibraryError::Storage`, which carried nothing.
- Other places dropped their error the same way: creating and resolving the data and holding directories, removing the old pack store, article vectors, saved-article directories and images, the stored official catalog, the partial download file, and saved-article I/O errors.
- A database or I/O error inside the search index was reported as `VerificationFailed` ("damaged or was modified"), which was wrong as well as silent.
- History, bookmarks, chat and on-device model storage errors dropped their cause too.
- Nothing was logged, and Android showed "Storage error. Check free space and try again."

## What is carried now

`LibraryError::Storage { detail }`, one line: the operation, the step the library was in where it notes one, and the cause. For example:

```
opening the library, opening the database: SQLITE_NOTADB (26)
installing a pack, creating the pack's copy: I/O error PermissionDenied (os error 13)
installing a pack, staging title rows: SQLITE_CONSTRAINT_TRIGGER (1811)
installing a pack, staging article batch 3: SQLITE_IOERR_WRITE (778)
downloading a pack, publishing: SQLITE_FULL (13)
removing a pack: SQLITE_CORRUPT (11)
searching: unsafe file or directory library.sqlite
```

The first three are what the tests in `crates/wiki-ffi/tests/storage_detail.rs` provoke; the others show the form.

- SQLite: the extended result code and its name (`wiki_store::diagnosis`). Its primary code is the low byte. A code without a name of its own there is shown with its primary name and number.
- I/O: the Rust `ErrorKind` and the operating system's error number.
- Steps: checking the library's folders, opening or setting up the database, migrating, recovering; and in an install, preparing, checking, recording, copying, staging title rows, staging article batch N, staging images or the image map, flushing, moving into place, publishing, restoring, removing the replaced version. A step is where the library was, not proof of which statement failed.

**Screen.** Android keeps the plain sentence and puts "Details: …" under it, quiet and selectable, in pack results, folder import and Update all summaries, the pause of an Update all, the reader's library and search problems, the save sheet and the pack's licence view. The snackbar and the import notification show it as plain text. Desktop does the same in its pack, saved-article, pack builder and reader messages.

**Log.** Android writes each detail to logcat at error level under the tag `FoundationStorage`; elsewhere it goes to standard error. The Android logger is used directly and not installed, so nothing else is logged by it.

**No new variant.** A full disk during an install stays `Storage` and reads `SQLITE_FULL (13)` or `os error 28`: the only existing no-space variant, `NoRoomToUpgrade`, is about upgrading the library and states sizes an install does not have. Damage reads `SQLITE_CORRUPT` or `SQLITE_NOTADB`.

History, bookmarks, chat and model storage errors keep their exported shape: their cause is logged, not shown.

## Deliberately not included

So that the line can be shown and pasted into a report: no directory (a file or directory is named by its base name only), no article title or text, no search query, no pack name or contents, and none of SQLite's own messages, which can quote statements and paths.

## Still unknown or not covered

- The cause of the phone failure. A retry there would now name a code; SQLite's operating-system `errno` behind an `IOERR` is not available through `rusqlite` without unsafe code, so a FUSE fault would show as, for example, `SQLITE_IOERR_WRITE` without the underlying number.
- Errors the code ignores on purpose (merging the search index after an import, moving old saves) are still not shown.
- Not checked on a device: the logcat line and how the details look on a phone.
