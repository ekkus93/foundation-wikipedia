//! REM-021.5: the search index in its own database file, apart from the
//! library it indexes (design:
//! `docs/REM_021_5_DATABASE_LOCATION_2026-12-24.md`).
//!
//! The library database keeps every authoritative table and stays beside the
//! pack files and saved objects. The index, which is rebuilt from the packs
//! alone, is attached as schema `idx` from another directory. The library
//! database then has no `article_fts` of its own, so the statements that name
//! it reach the attached one.
//!
//! SQLite in WAL mode does not commit two files atomically, and the index
//! directory can be lost, restored or belong to another library. Both files
//! therefore record a random binding and a generation that temporary
//! triggers advance with every change to what is indexed. An index whose
//! values differ is emptied, and search needs a rebuild; nothing else in the
//! library depends on it.

use super::*;
use rusqlite::ErrorCode;

/// The index's database file, in the directory the caller names.
const INDEX_FILE: &str = "search-index.sqlite";

/// The advance of both files' generations. Changing SQLite's `temp_store`
/// would drop these triggers, so it must be set before [`attach`].
const TRIGGERS: &str = "
    CREATE TEMP TRIGGER split_article_in AFTER INSERT ON main.articles BEGIN
      UPDATE search_meta SET value=value+1 WHERE key='split_generation';
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0;
      UPDATE search_stamp SET generation=generation+1; END;
    CREATE TEMP TRIGGER split_article_out AFTER DELETE ON main.articles BEGIN
      UPDATE search_meta SET value=value+1 WHERE key='split_generation';
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0;
      UPDATE search_stamp SET generation=generation+1; END;
    CREATE TEMP TRIGGER split_article_entry AFTER UPDATE OF fts_rowid ON main.articles BEGIN
      UPDATE search_meta SET value=value+1 WHERE key='split_generation';
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0;
      UPDATE search_stamp SET generation=generation+1; END;
    CREATE TEMP TRIGGER split_pack_in AFTER INSERT ON main.packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0; END;
    CREATE TEMP TRIGGER split_pack_out AFTER DELETE ON main.packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0; END;
    CREATE TEMP TRIGGER split_pack_state AFTER UPDATE OF state ON main.packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='split_verified' AND value<>0; END;";

impl Library {
    /// [`Library::open`], keeping the search index in `search_dir` (created
    /// if needed) instead of in the library database: for a library on slow
    /// storage, with `search_dir` on fast storage. Nothing but the index is
    /// kept there, and deleting it loses only the index: search then reports
    /// that it needs [`Library::rebuild_search`].
    ///
    /// An index already in the library database is dropped, and must be
    /// rebuilt. Fails, before anything is recovered or removed, if
    /// `search_dir` cannot be used.
    pub fn open_with_search_dir(
        root: &Path,
        keyring: &[TrustedKey],
        search_dir: &Path,
    ) -> Result<Self, LibraryError> {
        Self::open_at(root, keyring, Some(search_dir), &|_, _| {})
    }
}

/// Attach the index in `dir` to `conn`, whose library tables exist, creating
/// it or emptying it if it is not this library's.
pub(super) fn attach(conn: &Connection, dir: &Path) -> Result<(), LibraryError> {
    fs::create_dir_all(dir)?;
    if !fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return Err(LibraryError::UnsafeDirectory(dir.to_path_buf()));
    }
    let file = dir.join(INDEX_FILE);
    if fs::symlink_metadata(&file).is_ok_and(|meta| !meta.is_file()) {
        return Err(LibraryError::UnsafeDirectory(file));
    }
    let name = file
        .to_str()
        .ok_or_else(|| LibraryError::UnsafeDirectory(file.clone()))?;
    if let Err(error) = attach_file(conn, name) {
        if !is_damaged(&error) {
            return Err(error.into());
        }
        // Only the index is here, so a file SQLite cannot read is replaced.
        let _ = conn.execute_batch("DETACH DATABASE idx");
        for suffix in ["", "-wal", "-journal"] {
            match remove_file(Path::new(&format!("{name}{suffix}"))) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        attach_file(conn, name)?;
    }
    bind(conn)?;
    conn.execute_batch(TRIGGERS)?;
    Ok(())
}

fn attach_file(conn: &Connection, name: &str) -> rusqlite::Result<()> {
    conn.execute("ATTACH DATABASE ?1 AS idx", params![name])?;
    // A new index file can give pages back (REM-021.4).
    conn.pragma_update(
        Some(rusqlite::DatabaseName::Attached("idx")),
        "auto_vacuum",
        "INCREMENTAL",
    )?;
    conn.pragma_update(
        Some(rusqlite::DatabaseName::Attached("idx")),
        "journal_mode",
        "WAL",
    )?;
    conn.pragma_update(
        Some(rusqlite::DatabaseName::Attached("idx")),
        "synchronous",
        "FULL",
    )?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS idx.search_stamp (
           binding INTEGER NOT NULL,
           generation INTEGER NOT NULL
         )",
    )?;
    conn.query_row("SELECT count(*) FROM idx.search_stamp", [], |row| {
        row.get::<_, i64>(0)
    })?;
    Ok(())
}

fn is_damaged(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

fn has_table(conn: &Connection, schema: &str) -> Result<bool, LibraryError> {
    Ok(conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {schema}.sqlite_master WHERE name='article_fts')"),
        [],
        |row| row.get(0),
    )?)
}

/// Keep the attached index if it is this library's as of its last change;
/// otherwise empty it, so no article claims an entry in it. A crash part of
/// the way through leaves values that differ, and this runs again.
fn bind(conn: &Connection) -> Result<(), LibraryError> {
    let library: Option<(i64, i64)> = conn
        .query_row(
            "SELECT b.value, g.value FROM search_meta b, search_meta g
             WHERE b.key='split_binding' AND g.key='split_generation'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let index: Option<(i64, i64)> = conn
        .query_row(
            "SELECT binding, generation FROM idx.search_stamp",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    // A table in the library database would hide the attached one.
    if !has_table(conn, "main")? && has_table(conn, "idx")? && library.is_some() && library == index
    {
        conn.execute_batch("DROP TABLE IF EXISTS idx.article_fts_rebuild")?;
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(&format!(
        "DROP TABLE IF EXISTS main.article_fts;
         DROP TABLE IF EXISTS idx.article_fts;
         DROP TABLE IF EXISTS idx.article_fts_rebuild;
         {};
         UPDATE articles SET fts_rowid=NULL WHERE fts_rowid IS NOT NULL;
         INSERT OR REPLACE INTO search_meta (key, value) VALUES
           ('split_binding', random()), ('split_generation', 0),
           ('split_verified', 0), ('verified', 0), ('format', {SEARCH_FORMAT});
         DELETE FROM idx.search_stamp;
         INSERT INTO idx.search_stamp
           SELECT b.value, g.value FROM search_meta b, search_meta g
           WHERE b.key='split_binding' AND g.key='split_generation';",
        fts_definition("idx.article_fts")
    ))?;
    commit(tx)?;
    Ok(())
}

/// An open without the split, of a library that had it: the entries its
/// articles name are in the other file, so forget them (search then reports
/// that it needs a rebuild).
pub(super) fn forget(conn: &Connection) -> Result<(), LibraryError> {
    let split: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM search_meta WHERE key='split_binding')",
        [],
        |row| row.get(0),
    )?;
    if split {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "UPDATE articles SET fts_rowid=NULL WHERE fts_rowid IS NOT NULL;
             DELETE FROM search_meta WHERE key IN
               ('split_binding','split_generation','split_verified','verified','format');
             INSERT INTO search_meta (key, value) VALUES ('verified', 0);",
        )?;
        commit(tx)?;
    }
    Ok(())
}
