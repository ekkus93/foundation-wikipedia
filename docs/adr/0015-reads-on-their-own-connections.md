# ADR 0015 — Reads have their own connections and do not wait for writes

**Status:** Accepted for the v0.1 release, implemented on 2026-12-26. Not yet measured on a device.  
**Date:** 2026-12-26  
**Requirements:** R-022 (REM-022), R-021  
**Amends:** [ADR 0012](0012-library-store-and-pack-format-v2.md) §2 and [ADR 0013](0013-library-ingest-path-and-schema-8.md) §2: `locking_mode=EXCLUSIVE` and the single connection. The schema, the pack format, the durability settings and what a commit flushes are unchanged.

## Context

Every read of the library waited for the one connection that pack installs, removals, search merge steps and checkpoints used. On the owner's A54 with the library on an SD card (49 packs, 233,000 articles) a search took 0.3–0.8 s when nothing was writing and 2.7–18.4 s during installs; opening an article took 0.1–0.3 s and 1.9–16.9 s. A full install takes 54–126 minutes.

`locking_mode=EXCLUSIVE` was chosen so that no shared-memory file has to be mapped through Android's FUSE layer (ADR 0012 §2: the library can be on an exFAT card). In that mode, set before the first access, SQLite keeps the log's index in one connection's memory and no other connection can read. The single connection followed from it. ADR 0012's planned A54 comparison with a rollback journal was never recorded.

## Decision

One connection writes, as before. Three more only read.

- **Unix, so Android, Linux and macOS:** every connection is opened with the [`unix-excl`](https://www.sqlite.org/vfs.html) VFS, which "obtains and holds an exclusive lock on database files, preventing other processes from accessing the database" and "keeps the wal-index in heap rather than in shared memory". The connections of one process share that index. No `-shm` file is made or mapped, and the lock is one `fcntl` write lock, the kind the old mode already took through FUSE. The locking mode is `NORMAL`.
- **Windows,** which has no such VFS: the default VFS, `NORMAL` locking mode, and a mapped `library.sqlite-shm`.
- **Where that cannot be had** (the shared-memory file cannot be mapped, the log cannot be turned on, or the search index is in a second file): one connection in `EXCLUSIVE` mode, as before. Reads wait.
- **Readers are not opened read-only.** `unix-excl` gives a read-only connection ordinary file locks (`unixFileLock` in `os_unix.c`), which in the process holding the exclusive lock would replace it. They are opened read-write with `query_only`.
- **A read is one transaction.** What one hold of the old connection read, one read transaction reads: one committed state, never an uncommitted one.
- **One owner.** A second `Library` on a directory, in this process or another, would treat a running install as a crash's leftover. An open exclusive transaction on an empty database, `library.lock`, refuses it on every platform.
- **Files follow the database.** A removal commits, waits for the reads already running, and only then deletes the pack's file.
- **The log stays bounded.** Overlapping reads can keep every checkpoint from starting the log again ([checkpoint starvation](https://www.sqlite.org/wal.html)). When the log is over 128 MiB, the writer holds new reads back, waits up to 2 s for the running ones, and truncates it.
- **Memory:** each reader has an 8 MiB page cache; the writer keeps 32 MiB.

The `wiki-ffi` API is unchanged.

## A second fault this removes

`Library::open` read the database's header with an ordinary file handle before connecting. Closing any handle to a file drops all of the process's POSIX locks on it, so a second, refused, open in one process left the first library unlocked, and another process could then open it. `library.lock` is now taken first, and only SQLite opens that file.

## Rejected

- **`NORMAL` locking with a mapped `-shm` file everywhere:** needs a shared, coherent mapping on every file system a library is kept on. FUSE over exFAT does not promise one, and we cannot test every card and phone.
- **A rollback journal with several connections:** a writer's commit excludes readers, so reads would still wait through commits and their syncs, and it writes more.
- **Readers only when the library is on internal storage:** leaves the measured case, the SD card, as it is.
- **Keeping one connection and yielding it between steps:** already done between transactions (ADR 0014); the waits above are what is left, because a commit, a checkpoint or a large merge step on a card takes seconds.
- **A second database, or a copy, for readers:** doubles the storage and the writing.
- **A search index in its own file** (REM-021.5): does not stop reads waiting, and SQLite does not commit two WAL files atomically.
- **`SQLITE_OPEN_READONLY` or `immutable` readers:** the first as above; the second is wrong for a database that changes.

## Consequences

- Reads no longer wait for the writer. They still share the storage with it, so a read is slower during an install than when idle.
- A reader's page cache is emptied by each commit from the writer, so reads during an install come from the operating system's cache or the storage.
- A replacement is still two commits (publish, then remove the old). A read between them sees both; listings and lookups already choose the new one.
- An article read between the two commits of a search can have gone, as it could before.
- The directory gains `library.lock`; on Windows, `library.sqlite-shm` while open.
- Writes are unchanged; the measurements are in the [evidence](../REM_022_READS_DURING_WRITES_2026-12-26.md).
