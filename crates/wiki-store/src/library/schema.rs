//! The library database's schema (version 8, REM-021.4) and the migration of
//! older libraries to it.
//!
//! Version 8 refers to a pack by `packs.id`, a small integer, everywhere;
//! versions up to 7 used the pack's 64-character hex digest, repeated in
//! every article, title and image row and in their indexes.
//!
//! **Migration.** The new database is written whole beside the old one,
//! which is only read, then takes its name:
//!
//! 1. Any older database is brought to the version 6 tables (as before).
//! 2. The old write-ahead log is folded into the database
//!    (`journal_mode=DELETE`), so no log file belongs to the old database.
//! 3. `library.sqlite.new` is written: the version 8 tables, every row, and
//!    the full-text index's own tables byte for byte, so rowids, segments
//!    and merge settings are kept and no pack is read again. It has
//!    `auto_vacuum=INCREMENTAL` and no free pages.
//! 4. It is synced, and only then given `user_version` 8, which marks it
//!    complete.
//! 5. The old database is renamed to `library.sqlite.old`, the new one to
//!    `library.sqlite`, and the old one is deleted.
//!
//! A crash or power loss at any point leaves a complete database under one
//! of those names, and [`recover_upgrade`] puts it in place on the next
//! open: the old one (the migration runs again) or the new one. Two renames
//! rather than one over the old database, because replacing a file is not
//! atomic on every file system a library is kept on (exFAT).

use super::*;
use rusqlite::{ErrorCode, OptionalExtension};

pub(super) const SCHEMA_VERSION: i64 = 8;

/// The database being written by a migration.
pub(super) const NEW_DATABASE: &str = "library.sqlite.new";
/// The migrated-from database, between the two renames.
pub(super) const OLD_DATABASE: &str = "library.sqlite.old";

/// Free space a migration asks for beyond the size of the old database's
/// used pages.
const UPGRADE_MARGIN_BYTES: u64 = 64 << 20;
/// Search index segment pages copied between two progress reports.
const COPY_PAGES: i64 = 2_048;

/// Every version 8 table. `IF NOT EXISTS`, so creation cut short is
/// completed by the next open.
pub(super) const TABLES_SQL: &str = "
    CREATE TABLE IF NOT EXISTS packs (
      -- What every other table refers to a pack by.
      id INTEGER PRIMARY KEY,
      digest TEXT NOT NULL UNIQUE,
      kind TEXT NOT NULL CHECK (kind IN ('articles','images')),
      pack_id TEXT NOT NULL,
      project TEXT NOT NULL,
      snapshot TEXT NOT NULL,
      lineage TEXT NOT NULL,
      version INTEGER NOT NULL,
      publisher TEXT,
      key_id TEXT,
      articles INTEGER NOT NULL,
      images INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      image_volumes TEXT NOT NULL,
      text_license TEXT NOT NULL,
      -- staging: being installed, never read; ready; missing: its file has
      -- gone; untrusted: its header no longer verifies under the current
      -- keyring; damaged: full validation failed. Only ready packs are
      -- read; the others are restored by importing the same pack again
      -- (REM-005).
      state TEXT NOT NULL
        CHECK (state IN ('staging','ready','missing','untrusted','damaged')),
      -- REM-004: 'official:<publisher>' or 'custom'. A family is
      -- (project, kind, authority, lineage).
      authority TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS articles (
      pack INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      title TEXT NOT NULL,
      revision_id INTEGER NOT NULL,
      wikidata_id TEXT,
      frame_offset INTEGER NOT NULL,
      frame_bytes INTEGER NOT NULL,
      frame_sha256 BLOB NOT NULL,
      fts_rowid INTEGER UNIQUE,
      PRIMARY KEY (project, page_id, pack)
    );
    -- An explicit or official replacement, recorded before the new pack is
    -- published so recovery can finish it after a crash.
    CREATE TABLE IF NOT EXISTS replacements (
      new INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      old INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      PRIMARY KEY (new, old)
    ) WITHOUT ROWID;
    -- A title is looked up by (project, normalized), which the table is
    -- kept in; titles_by_pack finds a pack's (and one page's) titles.
    CREATE TABLE IF NOT EXISTS titles (
      pack INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      project TEXT NOT NULL,
      normalized TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      PRIMARY KEY (project, normalized, pack)
    ) WITHOUT ROWID;
    -- Kept in (pack, sha256) order: an install appends, a removal takes one
    -- run; images_by_sha finds an image.
    CREATE TABLE IF NOT EXISTS images (
      pack INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      sha256 BLOB NOT NULL,
      mime TEXT NOT NULL,
      offset INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      PRIMARY KEY (pack, sha256)
    ) WITHOUT ROWID;
    -- REM-014: which of an article pack's volumes holds each image it uses,
    -- from its optional image-volume map; `volume` indexes the pack's
    -- `image_volumes`. A pack without a map has no rows.
    CREATE TABLE IF NOT EXISTS image_volume_of (
      pack INTEGER NOT NULL REFERENCES packs(id) ON DELETE CASCADE,
      sha256 BLOB NOT NULL,
      volume INTEGER NOT NULL,
      PRIMARY KEY (pack, sha256)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS search_meta (
      key TEXT PRIMARY KEY,
      value INTEGER NOT NULL
    );";

/// The indexes and triggers of version 8, apart from [`TABLES_SQL`] so a
/// migration can build them after its rows.
pub(super) const INDEXES_SQL: &str = "
    -- One version per official family; custom packs are claims and may
    -- share a lineage and version.
    CREATE UNIQUE INDEX IF NOT EXISTS official_versions
      ON packs(project, kind, authority, lineage, version)
      WHERE authority <> 'custom';
    CREATE INDEX IF NOT EXISTS packs_by_family
      ON packs(project, kind, authority, lineage);
    CREATE INDEX IF NOT EXISTS replacements_by_old ON replacements(old);
    CREATE INDEX IF NOT EXISTS articles_by_pack ON articles(pack);
    CREATE INDEX IF NOT EXISTS titles_by_pack ON titles(pack, page_id);
    CREATE INDEX IF NOT EXISTS images_by_sha ON images(sha256);
    -- REM-017: a change to articles or packs clears the record that search
    -- coverage was counted.
    CREATE TRIGGER IF NOT EXISTS search_unverified_article_in
      AFTER INSERT ON articles BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;
    CREATE TRIGGER IF NOT EXISTS search_unverified_article_out
      AFTER DELETE ON articles BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;
    CREATE TRIGGER IF NOT EXISTS search_unverified_article_entry
      AFTER UPDATE OF fts_rowid ON articles BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;
    CREATE TRIGGER IF NOT EXISTS search_unverified_pack_in
      AFTER INSERT ON packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;
    CREATE TRIGGER IF NOT EXISTS search_unverified_pack_out
      AFTER DELETE ON packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;
    CREATE TRIGGER IF NOT EXISTS search_unverified_pack_state
      AFTER UPDATE OF state ON packs BEGIN
      UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0; END;";

/// The version 6 tables, for completing an older library before it is
/// copied: what such a library lacks is created empty.
const V6_SQL: &str = "
    CREATE TABLE IF NOT EXISTS packs (
      digest TEXT PRIMARY KEY,
      kind TEXT NOT NULL CHECK (kind IN ('articles','images')),
      pack_id TEXT NOT NULL,
      project TEXT NOT NULL,
      snapshot TEXT NOT NULL,
      lineage TEXT NOT NULL,
      version INTEGER NOT NULL,
      publisher TEXT,
      key_id TEXT,
      articles INTEGER NOT NULL,
      images INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      image_volumes TEXT NOT NULL,
      text_license TEXT NOT NULL,
      state TEXT NOT NULL
        CHECK (state IN ('staging','ready','missing','untrusted','damaged')),
      authority TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS articles (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      title TEXT NOT NULL,
      revision_id INTEGER NOT NULL,
      wikidata_id TEXT,
      frame_offset INTEGER NOT NULL,
      frame_bytes INTEGER NOT NULL,
      frame_sha256 BLOB NOT NULL,
      fts_rowid INTEGER UNIQUE,
      PRIMARY KEY (project, page_id, pack)
    );
    CREATE TABLE IF NOT EXISTS replacements (
      new TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      old TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      PRIMARY KEY (new, old)
    );
    CREATE TABLE IF NOT EXISTS titles (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      project TEXT NOT NULL,
      normalized TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      PRIMARY KEY (project, normalized, pack)
    );
    CREATE TABLE IF NOT EXISTS images (
      sha256 BLOB NOT NULL,
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      mime TEXT NOT NULL,
      offset INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      PRIMARY KEY (sha256, pack)
    );
    CREATE INDEX IF NOT EXISTS images_by_pack ON images(pack);
    CREATE TABLE IF NOT EXISTS image_volume_of (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      sha256 BLOB NOT NULL,
      volume INTEGER NOT NULL,
      PRIMARY KEY (pack, sha256)
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS search_meta (
      key TEXT PRIMARY KEY,
      value INTEGER NOT NULL
    );";

/// Whether `conn` holds tables of a version before 8. Judged by the tables,
/// not `user_version`, which a creation cut short never set.
pub(super) fn is_old(conn: &Connection) -> Result<bool, LibraryError> {
    Ok(conn
        .query_row(
            "SELECT count(*) > 0 AND sum(name='id') = 0 FROM pragma_table_info('packs')",
            [],
            |row| row.get::<_, Option<bool>>(0),
        )?
        .unwrap_or(false))
}

/// The `user_version` in a database file's header, without opening it.
fn header_version(path: &Path) -> Option<i64> {
    let mut header = [0u8; 100];
    File::open(path).ok()?.read_exact(&mut header).ok()?;
    let version = header.get(60..64)?.try_into().ok()?;
    header
        .starts_with(b"SQLite format 3\0")
        .then(|| i64::from(u32::from_be_bytes(version)))
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    if exists(path)? {
        remove_file(path)?;
    }
    Ok(())
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Finish or discard a migration a crash interrupted (module docs). Runs
/// before the database is opened: without this, a library between the two
/// renames would look like no library at all.
pub(super) fn recover_upgrade(root: &Path) -> Result<(), LibraryError> {
    let database = root.join(DATABASE);
    let new = root.join(NEW_DATABASE);
    let old = root.join(OLD_DATABASE);
    // Nothing is touched beside a database that will be refused: a link or
    // a directory, or a later version's library (UPD-004).
    if fs::symlink_metadata(&database).is_ok_and(|meta| !meta.is_file())
        || header_version(&database).is_some_and(|version| version > SCHEMA_VERSION)
    {
        return Ok(());
    }
    if !exists(&database)? {
        let from = if header_version(&new) == Some(SCHEMA_VERSION) {
            Some(&new)
        } else {
            exists(&old)?.then_some(&old)
        };
        if let Some(from) = from {
            // No log of another file may be read into it.
            for suffix in ["-wal", "-journal"] {
                remove_if_present(&beside(&database, suffix))?;
            }
            rename(from, &database)?;
            sync_dir(root)?;
        }
    }
    // Only once the database is in place are these leftovers.
    if exists(&database)? {
        for path in [&new, &old] {
            remove_if_present(path)?;
            remove_if_present(&beside(path, "-journal"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// The free space a migration on this thread is told there is.
    pub(super) static FREE_BYTES: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}

/// The bytes a user may still write to the file system holding `path`;
/// `None` where it cannot be asked (the write then fails if it is full).
fn free_bytes(path: &Path) -> io::Result<Option<u64>> {
    #[cfg(test)]
    if let Some(bytes) = FREE_BYTES.get() {
        return Ok(Some(bytes));
    }
    #[cfg(unix)]
    {
        let stat = rustix::fs::statvfs(path)?;
        Ok(Some(stat.f_bavail.saturating_mul(stat.f_frsize)))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(None)
    }
}

/// Migrate the old library `conn` has open at `root` to version 8 (module
/// docs). `progress` gets (work done, work in all), first (0, 0) while the
/// work is not yet counted. The connection is
/// closed; the caller opens the new database.
pub(super) fn upgrade(
    conn: Connection,
    root: &Path,
    progress: &dyn Fn(u64, u64),
) -> Result<(), LibraryError> {
    complete_v6(&conn)?;
    let pragma = |name: &str| -> Result<u64, LibraryError> {
        let value: i64 = conn.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?;
        Ok(value as u64)
    };
    let used = pragma("page_count")?.saturating_sub(pragma("freelist_count")?);
    let needed = used
        .saturating_mul(pragma("page_size")?)
        .saturating_add(UPGRADE_MARGIN_BYTES);
    let new = root.join(NEW_DATABASE);
    remove_if_present(&new)?;
    remove_if_present(&beside(&new, "-journal"))?;
    if let Some(free) = free_bytes(root)? {
        if free < needed {
            return Err(LibraryError::NoRoomToUpgrade { needed, free });
        }
    }
    // The upgrade is on; folding in the log and counting the rows come
    // before there is a total to report.
    progress(0, 0);
    // Fold the log in and remove it: the database is renamed below.
    let mode: String = conn.query_row("PRAGMA journal_mode = DELETE", [], |row| row.get(0))?;
    if mode != "delete" {
        return Err(LibraryError::Corrupt(format!(
            "the library's log could not be folded in ({mode})"
        )));
    }
    conn.close().map_err(|(_, error)| error)?;
    let database = root.join(DATABASE);
    let written = write_new(&database, &new, progress);
    if let Err(error) = written {
        let _ = fs::remove_file(&new);
        return Err(match error {
            LibraryError::Sql(error) if error.sqlite_error_code() == Some(ErrorCode::DiskFull) => {
                LibraryError::NoRoomToUpgrade {
                    needed,
                    free: free_bytes(root)?.unwrap_or(0),
                }
            }
            error => error,
        });
    }
    let old = root.join(OLD_DATABASE);
    rename(&database, &old)?;
    sync_dir(root)?;
    rename(&new, &database)?;
    sync_dir(root)?;
    // Left for the next open if it cannot be removed now.
    let _ = remove_file(&old);
    Ok(())
}

/// Bring a library of any earlier version to the version 6 tables.
fn complete_v6(conn: &Connection) -> Result<(), LibraryError> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if (1..=3).contains(&version) {
        migrate_packs_table(conn)?;
    }
    conn.execute_batch(V6_SQL)?;
    conn.execute_batch(saved::SAVED_SCHEMA_SQL)?;
    saved::add_text_license_column(conn)
}

/// Version 1 had no `untrusted` state (REM-003), versions before 4 no
/// `damaged` state (REM-005); versions 1 and 2 made
/// `(lineage, version)` unique across every authority and had no
/// `authority` (REM-004). SQLite cannot change constraints in place, so
/// the packs table is rebuilt, keeping every row: each pack's authority
/// comes from the publisher it recorded. Nothing is deleted, so data an
/// older version let collide stays side by side.
fn migrate_packs_table(conn: &Connection) -> Result<(), LibraryError> {
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let migrated = conn.execute_batch(
        "BEGIN IMMEDIATE;
         CREATE TABLE packs_v3 (
           digest TEXT PRIMARY KEY,
           kind TEXT NOT NULL CHECK (kind IN ('articles','images')),
           pack_id TEXT NOT NULL,
           project TEXT NOT NULL,
           snapshot TEXT NOT NULL,
           lineage TEXT NOT NULL,
           version INTEGER NOT NULL,
           publisher TEXT,
           key_id TEXT,
           articles INTEGER NOT NULL,
           images INTEGER NOT NULL,
           bytes INTEGER NOT NULL,
           image_volumes TEXT NOT NULL,
           text_license TEXT NOT NULL,
           state TEXT NOT NULL
             CHECK (state IN ('staging','ready','missing','untrusted','damaged')),
           -- REM-004: 'official:<publisher>' or 'custom'. A family is
           -- (project, kind, authority, lineage).
           authority TEXT NOT NULL
         );
         INSERT INTO packs_v3 (digest,kind,pack_id,project,snapshot,lineage,version,
                               publisher,key_id,articles,images,bytes,image_volumes,
                               text_license,state,authority)
           SELECT digest,kind,pack_id,project,snapshot,lineage,version,publisher,key_id,
                  articles,images,bytes,image_volumes,text_license,state,
                  CASE WHEN publisher IS NULL THEN 'custom'
                       ELSE 'official:' || publisher END
           FROM packs;
         DROP TABLE packs;
         ALTER TABLE packs_v3 RENAME TO packs;
         PRAGMA user_version = 4;
         COMMIT;",
    );
    if migrated.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    let broken: Option<String> = conn
        .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
        .optional()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrated?;
    if let Some(table) = broken {
        return Err(LibraryError::Corrupt(format!(
            "library migration left a dangling reference in {table}"
        )));
    }
    Ok(())
}

/// Flush a file written through another handle. Windows flushes only
/// through a handle that may write.
fn sync_written(path: &Path) -> io::Result<()> {
    sync_file(&OpenOptions::new().write(true).open(path)?)
}

/// Write the version 8 database at `new` from the version 6 one at `old`,
/// complete and synced, `user_version` last.
fn write_new(old: &Path, new: &Path, progress: &dyn Fn(u64, u64)) -> Result<(), LibraryError> {
    // An old index that cannot be read must not keep the library shut: it
    // is left out, and search then asks to be rebuilt.
    match copy_into(old, new, true, progress) {
        Err(LibraryError::Sql(error))
            if matches!(
                error.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ) =>
        {
            remove_if_present(new)?;
            copy_into(old, new, false, progress)?;
        }
        result => result?,
    }
    sync_written(new)?;
    let conn = Connection::open(new)?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "fullfsync", "ON")?;
    fault::hit(Op::Commit)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    conn.close().map_err(|(_, error)| error)?;
    sync_written(new)?;
    Ok(())
}

fn copy_into(
    old: &Path,
    new: &Path,
    index: bool,
    progress: &dyn Fn(u64, u64),
) -> Result<(), LibraryError> {
    let name = old
        .to_str()
        .ok_or_else(|| LibraryError::UnsafeDirectory(old.to_path_buf()))?;
    let mut conn = Connection::open(new)?;
    // Set while the file is empty; nothing in it is kept until it is synced
    // whole, so no journal and no flushing.
    conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    conn.pragma_update(None, "journal_mode", "OFF")?;
    conn.pragma_update(None, "synchronous", "OFF")?;
    conn.pragma_update(None, "cache_size", -CACHE_KIB)?;
    // Where the indexes are sorted: in memory, as on Android, whose SQLite
    // keeps temporary data there whatever this says.
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    conn.execute("ATTACH DATABASE ?1 AS old", params![name])?;
    // `None` if the index is in another file (REM-021.5).
    let fts: Option<String> = conn
        .query_row(
            "SELECT sql FROM old.sqlite_master WHERE name='article_fts'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    // Left out: no article may then claim an entry in it.
    let lost = fts.is_some() && !index;
    let fts = fts.filter(|_| index);
    let count = |table: &str| -> Result<u64, LibraryError> {
        let rows: i64 = conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })?;
        Ok(rows as u64)
    };
    let mut total = count("old.articles")? + count("old.titles")? + count("old.images")?;
    if fts.is_some() {
        total += count("old.article_fts_data")?;
    }
    let mut done = 0u64;
    progress(done, total);
    let tx = conn.transaction()?;
    tx.execute_batch(TABLES_SQL)?;
    tx.execute_batch(saved::SAVED_SCHEMA_SQL)?;
    // A pack keeps its rowid as its id, so packs listed in the order they
    // were added stay so.
    tx.execute_batch(
        "INSERT INTO packs (id,digest,kind,pack_id,project,snapshot,lineage,version,publisher,
             key_id,articles,images,bytes,image_volumes,text_license,state,authority)
           SELECT rowid,digest,kind,pack_id,project,snapshot,lineage,version,publisher,key_id,
             articles,images,bytes,image_volumes,text_license,state,authority
           FROM old.packs ORDER BY rowid;
         INSERT INTO replacements (new, old)
           SELECT n.id, o.id FROM old.replacements r
           JOIN packs n ON n.digest=r.new JOIN packs o ON o.digest=r.old;",
    )?;
    done += tx.execute(
        "INSERT INTO articles (rowid,pack,project,page_id,title,revision_id,wikidata_id,
             frame_offset,frame_bytes,frame_sha256,fts_rowid)
         SELECT a.rowid,p.id,a.project,a.page_id,a.title,a.revision_id,a.wikidata_id,
             a.frame_offset,a.frame_bytes,a.frame_sha256,a.fts_rowid
         FROM old.articles a JOIN packs p ON p.digest=a.pack ORDER BY a.rowid",
        [],
    )? as u64;
    progress(done, total);
    // In the new table's own order, so it is written as it will be kept.
    done += tx.execute(
        "INSERT INTO titles (pack,project,normalized,page_id)
         SELECT p.id,t.project,t.normalized,t.page_id
         FROM old.titles t CROSS JOIN packs p ON p.digest=t.pack
         ORDER BY t.project,t.normalized",
        [],
    )? as u64;
    progress(done, total);
    let packs: Vec<(i64, String)> = {
        let mut stmt = tx.prepare("SELECT id, digest FROM packs ORDER BY id")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (id, digest) in &packs {
        done += tx.execute(
            "INSERT INTO images (pack,sha256,mime,offset,bytes)
             SELECT ?1,sha256,mime,offset,bytes FROM old.images WHERE pack=?2 ORDER BY sha256",
            params![id, digest],
        )? as u64;
        tx.execute(
            "INSERT INTO image_volume_of (pack,sha256,volume)
             SELECT ?1,sha256,volume FROM old.image_volume_of WHERE pack=?2 ORDER BY sha256",
            params![id, digest],
        )?;
        progress(done, total);
    }
    if lost {
        tx.execute("UPDATE articles SET fts_rowid=NULL", [])?;
    }
    tx.execute_batch(INDEXES_SQL)?;
    // Coverage is counted again on the migrated library.
    tx.execute_batch(
        "INSERT INTO search_meta (key, value)
           SELECT key, value FROM old.search_meta
           WHERE key NOT IN ('verified','split_verified');
         INSERT INTO search_meta (key, value) VALUES ('verified', 0);
         INSERT INTO saved (project,page_id,revision_id,title,saved_at,record_sha256,
             record_bytes,text_license)
           SELECT project,page_id,revision_id,title,saved_at,record_sha256,record_bytes,
             text_license FROM old.saved;
         INSERT INTO saved_objects (sha256,mime,bytes)
           SELECT sha256,mime,bytes FROM old.saved_objects;
         INSERT INTO saved_images (project,page_id,sha256)
           SELECT project,page_id,sha256 FROM old.saved_images;
         INSERT INTO saved_files (sha256,state) SELECT sha256,state FROM old.saved_files;",
    )?;
    // The index's own tables, as they are: the same entries under the same
    // rowids, without tokenizing anything again.
    if let Some(sql) = fts {
        tx.execute_batch(&sql)?;
        tx.execute_batch(
            "DELETE FROM article_fts_data; DELETE FROM article_fts_config;
             INSERT INTO article_fts_config SELECT * FROM old.article_fts_config;
             INSERT INTO article_fts_idx SELECT * FROM old.article_fts_idx;
             INSERT INTO article_fts_docsize SELECT * FROM old.article_fts_docsize;",
        )?;
        let mut after = i64::MIN;
        loop {
            let last: Option<i64> = tx.query_row(
                "SELECT max(id) FROM
                   (SELECT id FROM old.article_fts_data WHERE id > ?1 ORDER BY id LIMIT ?2)",
                params![after, COPY_PAGES],
                |row| row.get(0),
            )?;
            let Some(last) = last else {
                break;
            };
            done += tx.execute(
                "INSERT INTO article_fts_data SELECT * FROM old.article_fts_data
                 WHERE id > ?1 AND id <= ?2",
                params![after, last],
            )? as u64;
            progress(done.min(total), total);
            after = last;
        }
    }
    // Every row arrived: the joins above would drop a row whose pack is
    // unknown.
    for table in [
        "packs",
        "articles",
        "titles",
        "images",
        "image_volume_of",
        "replacements",
    ] {
        let same: bool = tx.query_row(
            &format!(
                "SELECT (SELECT count(*) FROM old.{table}) = (SELECT count(*) FROM main.{table})"
            ),
            [],
            |row| row.get(0),
        )?;
        if !same {
            return Err(LibraryError::Corrupt(format!(
                "library migration lost rows of {table}"
            )));
        }
    }
    commit(tx)?;
    conn.execute_batch("DETACH DATABASE old")?;
    conn.close().map_err(|(_, error)| error)?;
    progress(total, total);
    Ok(())
}

/// Free pages the database may keep, however small it is: they are reused by
/// the next install, and releasing them only to grow again is wasted writing.
const KEEP_FREE_BYTES: i64 = 64 << 20;
/// …or this fraction of the file, if that is more.
const KEEP_FREE_FRACTION: i64 = 16;
/// Pages released by one step (2 MB), each step its own transaction.
const RECLAIM_STEP_PAGES: i64 = 512;
/// The pause between steps, with no lock held (see the merge's).
const RECLAIM_PAUSE: std::time::Duration = std::time::Duration::from_millis(4);

impl Library {
    /// Give free pages beyond what is worth keeping back to the storage, in
    /// bounded steps (`auto_vacuum=INCREMENTAL`), so removals, updates and
    /// rebuilds do not leave the library larger for good. Run at the end of
    /// [`Library::merge_search_index`], which the apps call after an install
    /// or a removal and when they open.
    ///
    /// A step only commits to the log; the file gets shorter when a
    /// checkpoint has copied the whole log into it. The last steps write far
    /// less than starts one, and an app may be killed without ever closing
    /// the library, so what released anything ends with a checkpoint. It is
    /// a passive one, which holds back no read: if a read that began before
    /// the last step is still running, or the checkpoint fails, the file
    /// gets shorter at a later one.
    pub(super) fn reclaim_free_pages(
        &self,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), LibraryError> {
        self.reclaim_beyond(KEEP_FREE_BYTES, cancelled)
    }

    /// [`Self::reclaim_free_pages`], keeping `keep_bytes` (or the fraction).
    pub(super) fn reclaim_beyond(
        &self,
        keep_bytes: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), LibraryError> {
        let index = self.split.then_some("idx");
        let mut released = false;
        for schema in std::iter::once("main").chain(index) {
            while !cancelled() {
                let _writer = lock(&self.writer);
                let mut guard = lock(&self.conn);
                let pragma =
                    |name: &str| -> Result<i64, LibraryError> {
                        Ok(guard
                            .query_row(&format!("PRAGMA {schema}.{name}"), [], |row| row.get(0))?)
                    };
                // A database made without it cannot give pages back.
                if pragma("auto_vacuum")? != 2 {
                    break;
                }
                let free = pragma("freelist_count")?;
                let keep = (keep_bytes / pragma("page_size")?)
                    .max(pragma("page_count")? / KEEP_FREE_FRACTION);
                if free <= keep {
                    break;
                }
                let pages = (free - keep).min(RECLAIM_STEP_PAGES);
                fault::hit(Op::Commit)?;
                // A lost step is only pages still free.
                let conn = Unflushed::new(&mut guard)?;
                let mut stmt = conn
                    .0
                    .prepare(&format!("PRAGMA {schema}.incremental_vacuum({pages})"))?;
                // One page is released by each step of the statement.
                let mut rows = stmt.query([])?;
                while rows.next()?.is_some() {}
                drop(rows);
                drop(stmt);
                drop(conn);
                drop(guard);
                released = true;
                self.bound_log();
                drop(_writer);
                std::thread::sleep(RECLAIM_PAUSE);
            }
        }
        if released {
            let _writer = lock(&self.writer);
            let _ = lock(&self.conn).query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()));
        }
        Ok(())
    }
}
