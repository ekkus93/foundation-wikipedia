//! REM-022 (ADR 0015): the library's connections. One writes; a few others
//! only read, so a read never waits for an install, a removal, a search
//! merge step or a checkpoint.
//!
//! **No shared-memory file where it may not work.** The library can be on a
//! card behind Android's FUSE layer. On Unix every connection is opened with
//! SQLite's `unix-excl` VFS, which locks the database against other
//! processes and keeps the write-ahead log's index in this process's memory:
//! connections of one process share it and no `-shm` file is made or mapped.
//! Windows has no such VFS and maps `library.sqlite-shm`. Where the readers
//! cannot be had (the file cannot be mapped, or the search index is in its
//! own file), the writer is the only connection, in exclusive locking mode,
//! and reads wait for it.
//!
//! **A read is one transaction** ([`Library::reader`]): what was read under
//! one hold of the single connection is read from one committed state, and
//! never from a transaction still being written.
//!
//! **Files follow the database.** A removal commits and then deletes the
//! pack's file; a read that began before the commit still names it. The file
//! is deleted only once every such read has ended ([`Readers::wait`]).
//!
//! **The log stays bounded.** A checkpoint cannot start the log again while
//! any read is using it, and reads that overlap without a gap would let it
//! grow without end. Past [`LOG_BOUND_BYTES`] the writer holds new reads
//! back until those running have ended and checkpoints the log away
//! ([`Library::bound_log`]).

use super::*;
use rusqlite::OpenFlags;
use std::ops::Deref;
use std::sync::Condvar;
use std::time::{Duration, Instant};

/// Connections that only read: one for a search, one for the article being
/// opened, one for its images.
pub(super) const READERS: usize = 3;
/// Each reader's page cache, in KiB. A search of the full science library
/// reads some 4 MB of length records; a reader's cache is emptied by every
/// commit, so a larger one would help only an idle library.
pub(super) const READER_CACHE_KIB: i64 = 8 << 10;
/// The log size at which reads are held back to checkpoint it: four times
/// the automatic checkpoint, so only a checkpoint that reads keep from
/// finishing, or one very large transaction, gets there.
pub(super) const LOG_BOUND_BYTES: u64 = 128 << 20;
/// The longest the writer waits for running reads before it gives the
/// checkpoint up (until it is next asked): new reads wait meanwhile.
const DRAIN_PATIENCE: Duration = Duration::from_secs(2);
/// How long an open waits for the library's other owner to close it.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
/// The file whose lock says which `Library` owns the directory. It holds
/// nothing.
const OWNER_FILE: &str = "library.lock";

/// The SQLite VFS that shares the log's index in memory (module docs).
const UNIX_VFS: &str = "unix-excl";

/// Holds the library for one `Library` in one process: a second one, here or
/// in another process, would take an install still running for one a crash
/// left and remove it. Held by an open exclusive transaction on an empty
/// database of its own, so SQLite's locking does it on every platform and
/// the operating system lets go if the process dies.
pub(super) struct Owner(#[allow(dead_code)] Mutex<Connection>);

impl Owner {
    pub(super) fn claim(root: &Path) -> Result<Self, LibraryError> {
        let path = root.join(OWNER_FILE);
        if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_file()) {
            return Err(LibraryError::UnsafeDirectory(path));
        }
        let conn = Connection::open(&path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // Nothing is written, so no journal file is wanted beside it.
        conn.pragma_update(None, "journal_mode", "MEMORY")?;
        conn.execute_batch("BEGIN EXCLUSIVE")?;
        Ok(Self(Mutex::new(conn)))
    }
}

fn open_connection(database: &Path, flags: OpenFlags) -> Result<Connection, LibraryError> {
    let conn = if cfg!(unix) {
        Connection::open_with_flags_and_vfs(database, flags, UNIX_VFS)?
    } else {
        Connection::open_with_flags(database, flags)?
    };
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(conn)
}

/// The writer's connection, after its first look at the database. With
/// `shared`, readers may join it. Returns the database's `user_version`;
/// nothing of a database a later version wrote has been changed (UPD-004).
pub(super) fn open_writer(
    database: &Path,
    shared: bool,
) -> Result<(Connection, i64), LibraryError> {
    let conn = open_connection(database, OpenFlags::default())?;
    if !shared {
        // Before the first access, so no shared-memory file is ever used.
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    }
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version <= SCHEMA_VERSION && !schema::is_old(&conn)? {
        // Takes effect only on a new, empty database, and only before the
        // log is turned on.
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        if shared && mode != "wal" {
            // A rollback journal would have readers and the writer in each
            // other's way.
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
                None,
            )
            .into());
        }
        // The log is in use, so its index has been had.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| {
            row.get::<_, i64>(0)
        })?;
    }
    Ok((conn, version))
}

/// Flush settings of every connection: whichever closes last checkpoints.
pub(super) fn set_durability(conn: &Connection) -> Result<(), LibraryError> {
    conn.pragma_update(None, "synchronous", "FULL")?;
    // macOS: a plain fsync stops at the drive's cache. Ignored elsewhere.
    conn.pragma_update(None, "fullfsync", "ON")?;
    Ok(())
}

fn open_reader(database: &Path) -> Result<Connection, LibraryError> {
    // Read-write, though it never writes: `unix-excl` gives a read-only
    // connection ordinary file locks, which in the process that holds the
    // exclusive one would replace it.
    let flags = OpenFlags::default() - OpenFlags::SQLITE_OPEN_CREATE;
    let conn = open_connection(database, flags)?;
    set_durability(&conn)?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "cache_size", -READER_CACHE_KIB)?;
    conn.pragma_update(None, "journal_size_limit", LOG_LIMIT_BYTES)?;
    conn.pragma_update(None, "query_only", "ON")?;
    Ok(conn)
}

#[derive(Default)]
struct Pool {
    /// For each reader, the number of the read using it.
    busy: Vec<Option<u64>>,
    next: u64,
    /// New reads wait while this is not zero: how many callers are
    /// checkpointing.
    held_back: u32,
}

/// The read connections; none when reads use the writer's.
#[derive(Default)]
pub(super) struct Readers {
    connections: Vec<Mutex<Connection>>,
    pool: Mutex<Pool>,
    freed: Condvar,
}

impl Readers {
    pub(super) fn open(database: &Path) -> Result<Self, LibraryError> {
        let connections = (0..READERS)
            .map(|_| open_reader(database).map(Mutex::new))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            pool: Mutex::new(Pool {
                busy: vec![None; connections.len()],
                ..Pool::default()
            }),
            connections,
            freed: Condvar::new(),
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.connections.is_empty()
    }

    fn wait_on<'a>(
        &self,
        pool: MutexGuard<'a, Pool>,
        deadline: Option<Instant>,
    ) -> Option<MutexGuard<'a, Pool>> {
        match deadline {
            None => Some(
                self.freed
                    .wait(pool)
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            ),
            Some(deadline) => {
                let left = deadline.checked_duration_since(Instant::now())?;
                Some(
                    self.freed
                        .wait_timeout(pool, left)
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .0,
                )
            }
        }
    }

    /// Wait for every read running now to end (not for later ones). False if
    /// `deadline` passed first.
    fn wait_until(&self, deadline: Option<Instant>) -> bool {
        let mut pool = lock(&self.pool);
        let running: Vec<u64> = pool.busy.iter().flatten().copied().collect();
        while pool
            .busy
            .iter()
            .flatten()
            .any(|read| running.contains(read))
        {
            match self.wait_on(pool, deadline) {
                Some(waited) => pool = waited,
                None => return false,
            }
        }
        true
    }

    /// Wait until no read that began before this call is still running. The
    /// caller holds no read of its own.
    pub(super) fn wait(&self) {
        self.wait_until(None);
    }

    /// Run `work` with no read running and none starting, unless those
    /// running take longer than [`DRAIN_PATIENCE`].
    fn alone<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        lock(&self.pool).held_back += 1;
        let done = self
            .wait_until(Some(Instant::now() + DRAIN_PATIENCE))
            .then(work);
        lock(&self.pool).held_back -= 1;
        self.freed.notify_all();
        done
    }

    /// The first free reader, so reads one after another use one cache.
    fn take(&self) -> (usize, MutexGuard<'_, Connection>) {
        let mut pool = lock(&self.pool);
        loop {
            if pool.held_back == 0 {
                if let Some(slot) = pool.busy.iter().position(Option::is_none) {
                    pool.next += 1;
                    pool.busy[slot] = Some(pool.next);
                    drop(pool);
                    return (slot, lock(&self.connections[slot]));
                }
            }
            pool = self
                .freed
                .wait(pool)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn give_back(&self, slot: usize) {
        lock(&self.pool).busy[slot] = None;
        self.freed.notify_all();
    }
}

// A thread that took a second read while holding one could wait for itself:
// every reader taken, or the writer's one connection held.
#[cfg(test)]
thread_local! {
    static READING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A connection to read with, in one transaction until dropped.
pub(super) struct Reader<'a> {
    /// `None` when this is the writer's connection, held as it always was.
    slot: Option<(&'a Readers, usize)>,
    conn: Option<MutexGuard<'a, Connection>>,
}

impl Deref for Reader<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.conn.as_ref().expect("held until dropped")
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        #[cfg(test)]
        READING.set(false);
        if let Some((readers, slot)) = self.slot {
            if let Some(conn) = self.conn.take() {
                // Nothing to keep; if it cannot end cleanly it is undone.
                if conn.execute_batch("COMMIT").is_err() {
                    let _ = conn.execute_batch("ROLLBACK");
                }
            }
            readers.give_back(slot);
        }
    }
}

impl Library {
    /// A connection for one read: every statement made with it sees the same
    /// committed state. Holds no other read meanwhile.
    pub(super) fn reader(&self) -> Result<Reader<'_>, LibraryError> {
        #[cfg(test)]
        assert!(!READING.replace(true), "a read inside a read");
        if self.readers.is_empty() {
            return Ok(Reader {
                slot: None,
                conn: Some(lock(&self.conn)),
            });
        }
        let (slot, conn) = self.readers.take();
        let reader = Reader {
            slot: Some((&self.readers, slot)),
            conn: Some(conn),
        };
        reader.execute_batch("BEGIN DEFERRED")?;
        Ok(reader)
    }

    /// Keep the log from growing without end under overlapping reads (module
    /// docs). The writer calls it between its transactions, holding neither
    /// its connection nor a read. A checkpoint that fails is tried again the
    /// next time: the log is only larger meanwhile.
    pub(super) fn bound_log(&self) {
        if self.readers.is_empty() {
            return;
        }
        let log = self.root.join(format!("{DATABASE}-wal"));
        if fs::metadata(log).map_or(0, |meta| meta.len()) <= self.log_bound() {
            return;
        }
        self.readers.alone(|| {
            let _ = lock(&self.conn).query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        });
    }

    fn log_bound(&self) -> u64 {
        #[cfg(test)]
        if let Some(bound) = LOG_BOUND.get() {
            return bound;
        }
        LOG_BOUND_BYTES
    }
}

#[cfg(test)]
thread_local! {
    /// A smaller bound for the writes made on this thread.
    pub(super) static LOG_BOUND: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}
