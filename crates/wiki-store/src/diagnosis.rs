//! REM-021.6: what a storage failure was, in words that can be shown on
//! screen and copied into a bug report.
//!
//! A cause names the kind of error and its SQLite or operating-system code.
//! It never holds a directory (a file or directory is named by its base name
//! only), an article title or text, pack contents, or SQLite's own message,
//! which can quote statements and paths.
//!
//! The library also notes which step of an operation it is in. The note is
//! per thread, is never cleared by success, and means something only to a
//! caller that cleared it ([`clear_step`]) before the operation that failed.

use std::cell::Cell;
use std::io;

use rusqlite::ffi;

use crate::library::LibraryError;
use crate::saved_articles::SavedArticleError;
use crate::search_index::SearchError;
use crate::user_state::UserStateError;

thread_local! {
    static STEP: Cell<Option<(&'static str, Option<usize>)>> = const { Cell::new(None) };
}

pub(crate) fn step(name: &'static str) {
    STEP.set(Some((name, None)));
}

pub(crate) fn step_batch(name: &'static str, number: usize) {
    STEP.set(Some((name, Some(number))));
}

/// Forget the step noted on this thread.
pub fn clear_step() {
    STEP.set(None);
}

/// The last step noted on this thread since [`clear_step`].
pub fn current_step() -> Option<String> {
    STEP.get().map(|(name, number)| match number {
        Some(number) => format!("{name} {number}"),
        None => name.to_owned(),
    })
}

/// An operating-system error: its kind and number.
pub fn io_cause(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("I/O error {:?} (os error {code})", error.kind()),
        None => format!("I/O error {:?}", error.kind()),
    }
}

/// A database error: SQLite's extended result code and its name.
pub fn sql_cause(error: &rusqlite::Error) -> String {
    use rusqlite::Error as E;
    match error {
        E::SqliteFailure(error, _) | E::SqlInputError { error, .. } => {
            sqlite_code(error.extended_code)
        }
        E::QueryReturnedNoRows => "database error: no row".into(),
        E::InvalidColumnType(..)
        | E::FromSqlConversionFailure(..)
        | E::IntegralValueOutOfRange(..)
        | E::Utf8Error(_) => "database error: unexpected value".into(),
        _ => "database error".into(),
    }
}

macro_rules! code_name {
    ($code:expr, $($name:ident),+ $(,)?) => {
        match $code {
            $(ffi::$name => Some(stringify!($name)),)+
            _ => None,
        }
    };
}

fn known_name(code: i32) -> Option<&'static str> {
    code_name!(
        code,
        SQLITE_ERROR,
        SQLITE_INTERNAL,
        SQLITE_PERM,
        SQLITE_ABORT,
        SQLITE_BUSY,
        SQLITE_LOCKED,
        SQLITE_NOMEM,
        SQLITE_READONLY,
        SQLITE_INTERRUPT,
        SQLITE_IOERR,
        SQLITE_CORRUPT,
        SQLITE_NOTFOUND,
        SQLITE_FULL,
        SQLITE_CANTOPEN,
        SQLITE_PROTOCOL,
        SQLITE_SCHEMA,
        SQLITE_TOOBIG,
        SQLITE_CONSTRAINT,
        SQLITE_MISMATCH,
        SQLITE_MISUSE,
        SQLITE_NOLFS,
        SQLITE_AUTH,
        SQLITE_RANGE,
        SQLITE_NOTADB,
        SQLITE_IOERR_READ,
        SQLITE_IOERR_SHORT_READ,
        SQLITE_IOERR_WRITE,
        SQLITE_IOERR_FSYNC,
        SQLITE_IOERR_DIR_FSYNC,
        SQLITE_IOERR_TRUNCATE,
        SQLITE_IOERR_FSTAT,
        SQLITE_IOERR_UNLOCK,
        SQLITE_IOERR_RDLOCK,
        SQLITE_IOERR_DELETE,
        SQLITE_IOERR_NOMEM,
        SQLITE_IOERR_ACCESS,
        SQLITE_IOERR_LOCK,
        SQLITE_IOERR_CLOSE,
        SQLITE_IOERR_SEEK,
        SQLITE_IOERR_DELETE_NOENT,
        SQLITE_IOERR_MMAP,
        SQLITE_IOERR_GETTEMPPATH,
        SQLITE_BUSY_RECOVERY,
        SQLITE_BUSY_SNAPSHOT,
        SQLITE_CANTOPEN_ISDIR,
        SQLITE_CANTOPEN_FULLPATH,
        SQLITE_CORRUPT_VTAB,
        SQLITE_CORRUPT_SEQUENCE,
        SQLITE_CORRUPT_INDEX,
        SQLITE_READONLY_RECOVERY,
        SQLITE_READONLY_CANTLOCK,
        SQLITE_READONLY_ROLLBACK,
        SQLITE_READONLY_DBMOVED,
        SQLITE_READONLY_DIRECTORY,
        SQLITE_CONSTRAINT_CHECK,
        SQLITE_CONSTRAINT_FOREIGNKEY,
        SQLITE_CONSTRAINT_NOTNULL,
        SQLITE_CONSTRAINT_PRIMARYKEY,
        SQLITE_CONSTRAINT_TRIGGER,
        SQLITE_CONSTRAINT_UNIQUE,
        SQLITE_CONSTRAINT_ROWID,
    )
}

/// `SQLITE_IOERR_WRITE (778)`; a code without a name of its own here keeps
/// its primary code's, and always its number.
fn sqlite_code(extended: i32) -> String {
    if let Some(name) = known_name(extended) {
        return format!("{name} ({extended})");
    }
    match known_name(extended & 0xff) {
        Some(primary) => format!("{primary} (extended code {extended})"),
        None => format!("SQLite error {extended}"),
    }
}

impl LibraryError {
    /// The cause, if this is a failure of the storage itself (a file, a
    /// directory or the database) rather than of what was asked for.
    pub fn storage_cause(&self) -> Option<String> {
        match self {
            Self::Io(error) | Self::Search(SearchError::Io(error)) => Some(io_cause(error)),
            Self::Sql(error) | Self::Search(SearchError::Sql(error)) => Some(sql_cause(error)),
            Self::UnsafeDirectory(path) => Some(format!(
                "unsafe file or directory {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
            _ => None,
        }
    }
}

impl SavedArticleError {
    /// [`LibraryError::storage_cause`] for saved articles.
    pub fn storage_cause(&self) -> Option<String> {
        match self {
            Self::Io(error) => Some(io_cause(error)),
            Self::UnsafeRoot => Some("unsafe saved-article directory".into()),
            Self::TooMany => Some("too many saved articles".into()),
            _ => None,
        }
    }
}

impl UserStateError {
    /// The cause of a failure to read or write history, bookmarks or chats.
    pub fn cause(&self) -> String {
        match self {
            Self::Sql(error) => sql_cause(error),
            Self::Io(error) => io_cause(error),
            Self::UnsupportedSchema(version) => format!("unsupported schema {version}"),
            Self::InvalidValue => "invalid value".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sqlite(code: i32) -> rusqlite::Error {
        rusqlite::Error::SqliteFailure(
            ffi::Error::new(code),
            Some("/data/user/0/secret/library.sqlite: a title".into()),
        )
    }

    #[test]
    fn a_cause_names_the_code_and_never_the_message() {
        for (code, expected) in [
            (ffi::SQLITE_IOERR_WRITE, "SQLITE_IOERR_WRITE (778)"),
            (ffi::SQLITE_CORRUPT, "SQLITE_CORRUPT (11)"),
            (ffi::SQLITE_FULL, "SQLITE_FULL (13)"),
            (ffi::SQLITE_NOTADB, "SQLITE_NOTADB (26)"),
            (
                ffi::SQLITE_IOERR | (99 << 8),
                "SQLITE_IOERR (extended code 25354)",
            ),
        ] {
            assert_eq!(sql_cause(&sqlite(code)), expected);
        }
    }

    #[test]
    fn a_directory_is_named_by_its_base_name_only() {
        let error = LibraryError::UnsafeDirectory("/data/user/0/secret/packs".into());
        assert_eq!(
            error.storage_cause().as_deref(),
            Some("unsafe file or directory packs")
        );
        let error = io::Error::new(io::ErrorKind::PermissionDenied, "/data/secret");
        assert_eq!(io_cause(&error), "I/O error PermissionDenied");
    }
}
