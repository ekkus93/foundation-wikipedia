//! Durable ownership accounting for deduplicated media bytes (partial STORE-002).
//!
//! The caller must separately persist and reverify content-addressed bytes.
//! This registry records verified byte identity and attribution notices; it
//! does not certify an object as installed or authorize deletion of its bytes.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::path::Path;
use wiki_pack_format::filesystem::safe_ancestor_dir;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub enum MediaRegistryError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    UnsafePath,
    MissingSchema,
    UnboundRoot,
    RootMismatch,
    InvalidInput,
    ConflictingSize,
    ConflictingInventory,
    ConflictingMime,
    UnknownObject,
    TooManyCandidates,
    TooManyNotices,
    TooManyOwners,
}

impl From<rusqlite::Error> for MediaRegistryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl From<std::io::Error> for MediaRegistryError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Enforce one declared MIME per content digest at the write boundary.
/// Call only inside the same SQLite write transaction that inserts notices:
/// separate read-before-write checks would race another installer.
fn require_consistent_mime(
    tx: &rusqlite::Transaction<'_>,
    digest: &str,
    mime: &str,
) -> Result<(), MediaRegistryError> {
    let conflict: bool = tx.query_row(
        "SELECT EXISTS(
           SELECT 1 FROM media_notices WHERE digest=?1 AND mime<>?2
         )",
        params![digest, mime],
        |row| row.get(0),
    )?;
    if conflict {
        return Err(MediaRegistryError::ConflictingMime);
    }
    Ok(())
}

/// Keep the write-side notice ceiling aligned with reader and audit limits.
/// Duplicate registration remains idempotent at the ceiling; a new distinct
/// notice is rejected inside the same write transaction as the insertion.
fn require_notice_capacity(
    tx: &rusqlite::Transaction<'_>,
    digest: &str,
    notice: &MediaNotice,
) -> Result<(), MediaRegistryError> {
    const MAX_NOTICES: i64 = 1024;
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM media_notices WHERE digest=?1",
        params![digest],
        |row| row.get(0),
    )?;
    if !(0..=MAX_NOTICES).contains(&count) {
        return Err(MediaRegistryError::TooManyNotices);
    }
    if count == MAX_NOTICES {
        let already_registered: bool = tx.query_row(
            "SELECT EXISTS(
               SELECT 1 FROM media_notices
               WHERE digest=?1 AND mime=?2 AND source_url=?3
                 AND creator=?4 AND license=?5
             )",
            params![
                digest,
                notice.mime,
                notice.source_url,
                notice.creator,
                notice.license
            ],
            |row| row.get(0),
        )?;
        if !already_registered {
            return Err(MediaRegistryError::TooManyNotices);
        }
    }
    Ok(())
}

/// Match the 1,024-owner ceiling enforced by integrity audits. A repeated
/// ownership claim is valid at the ceiling; a new owner must be refused.
/// Call inside the same SQLite write transaction as the eventual insertion.
fn require_owner_capacity(
    tx: &rusqlite::Transaction<'_>,
    digest: &str,
    kind: OwnerKind,
    owner_id: &str,
) -> Result<(), MediaRegistryError> {
    const MAX_OWNERS: i64 = 1024;
    let count: i64 = tx.query_row(
        "SELECT COUNT(*) FROM media_owners WHERE digest=?1",
        params![digest],
        |row| row.get(0),
    )?;
    if !(0..=MAX_OWNERS).contains(&count) {
        return Err(MediaRegistryError::TooManyOwners);
    }
    if count == MAX_OWNERS {
        let already_owned: bool = tx.query_row(
            "SELECT EXISTS(
               SELECT 1 FROM media_owners
               WHERE digest=?1 AND kind=?2 AND owner_id=?3
             )",
            params![digest, kind.as_str(), owner_id],
            |row| row.get(0),
        )?;
        if !already_owned {
            return Err(MediaRegistryError::TooManyOwners);
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerKind {
    Pack,
    Cache,
    UserPin,
}

impl OwnerKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pack => "pack",
            Self::Cache => "cache",
            Self::UserPin => "pin",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaNotice {
    pub mime: String,
    pub source_url: String,
    pub creator: String,
    pub license: String,
}

impl MediaNotice {
    pub(crate) fn validate(&self) -> bool {
        safe_media_mime(&self.mime)
            && safe_media_source_url(&self.source_url)
            && safe_media_notice_text(&self.creator)
            && safe_media_notice_text(&self.license)
            && self.mime.len() <= 255
            && self.source_url.len() <= 4096
    }
}

/// Attribution text is untrusted display metadata, not HTML. Reject control
/// characters and bidi direction overrides/isolates that can spoof creators or
/// licenses in a future offline notice UI. The UI still must escape the text.
fn safe_media_notice_text(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 4096
        && !value.chars().any(|character| {
            character.is_control()
                || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Strict MIME type/subtype syntax keeps renderer and export metadata free
/// of parameters, whitespace, or injected HTTP header delimiters. This does
/// not validate the actual media bytes or decide whether a type is safe to render.
fn safe_media_mime(value: &str) -> bool {
    let Some((major, subtype)) = value.split_once('/') else {
        return false;
    };
    !major.is_empty()
        && !subtype.is_empty()
        && major
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && subtype
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'+'))
}

/// Attribution links must be absolute web URLs, never executable schemes,
/// whitespace-bearing browser ambiguities, or credential-bearing authorities.
fn safe_media_source_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    if url
        .chars()
        .any(|character| character.is_whitespace() || character.is_control() || character == '\\')
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return false;
    }
    let port = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((address, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        if suffix.is_empty() {
            None
        } else {
            let Some(port) = suffix.strip_prefix(':') else {
                return false;
            };
            Some(port)
        }
    } else {
        let (hostname, port) = match authority.rsplit_once(':') {
            Some((hostname, port)) => (hostname, Some(port)),
            None => (authority, None),
        };
        if hostname.len() > 253
            || !hostname.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && label.as_bytes()[0].is_ascii_alphanumeric()
                    && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            })
        {
            return false;
        }
        port
    };
    port.is_none_or(|port| {
        !port.is_empty()
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|number| number > 0)
    })
}

pub struct MediaRegistry {
    conn: Connection,
}

/// Nested result distinguishes SQLite transaction failure from a caller's
/// failed media-byte verification, both of which must leave the transaction uncommitted.
type VerifiedUnownedCommit<T, E> = Result<Result<(T, Vec<(String, u64)>), E>, MediaRegistryError>;

/// Fail closed on registry aliases before SQLite opens a mutable ownership
/// database. This is a pathname preflight, not a defense against concurrent
/// directory replacement by an untrusted process.
pub(crate) fn prepare_registry_path(path: &Path) -> Result<(), MediaRegistryError> {
    if path
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(MediaRegistryError::UnsafePath);
    }
    let parent = path
        .parent()
        .filter(|part| !part.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    for ancestor in parent.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let metadata = fs::symlink_metadata(ancestor)?;
        if !safe_ancestor_dir(ancestor, &metadata) {
            return Err(MediaRegistryError::UnsafePath);
        }
    }
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
                return Err(MediaRegistryError::UnsafePath);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt, PermissionsExt};
                // A group/world-writable ownership database lets an
                // uncooperative local writer forge ownership or root binding
                // despite the media lease. Fail closed before opening SQLite.
                // Read-only access by others is a separate privacy concern.
                // A card without permission bits (MOBPACK-004) cannot say.
                if metadata.nlink() != 1
                    || wiki_pack_format::filesystem::writable_by_others(
                        metadata.permissions().mode(),
                        path,
                    )
                {
                    return Err(MediaRegistryError::UnsafePath);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // SQLite's default file creation may be world-readable under a
            // permissive umask. Reserve a private inode before opening it.
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(path) {
                Ok(file) => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        if file.metadata()?.nlink() != 1 {
                            return Err(MediaRegistryError::UnsafePath);
                        }
                    }
                    drop(file);
                }
                // Another process created a new file after the preflight.
                // Refuse the race rather than opening an unexamined inode.
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    return Err(MediaRegistryError::UnsafePath);
                }
                Err(error) => return Err(MediaRegistryError::Io(error)),
            }
        }
        Err(error) => return Err(MediaRegistryError::Io(error)),
    }
    Ok(())
}

/// Stable operator-facing media-root identity. A renamed root or replaced
/// directory inode is a different store and requires deliberate re-binding.
/// This is an accident guard, not authentication against a malicious writer.
fn media_root_identity(root: &Path) -> Result<String, MediaRegistryError> {
    let canonical = fs::canonicalize(root)?;
    let metadata = fs::metadata(&canonical)?;
    if !metadata.is_dir() {
        return Err(MediaRegistryError::UnsafePath);
    }
    let path = canonical.to_str().ok_or(MediaRegistryError::UnsafePath)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{}|{}|{}", path, metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        Ok(path.to_owned())
    }
}

impl MediaRegistry {
    pub fn open(path: &Path) -> Result<Self, MediaRegistryError> {
        prepare_registry_path(path)?;
        Self::initialize(Connection::open(path)?)
    }

    /// Open an existing, initialized ownership database without creating a
    /// missing file. Maintenance must never mistake a wrong or empty registry
    /// for permission to reclaim every published media object.
    ///
    /// This prevents accidental path mistakes, not hostile path replacement.
    pub fn open_existing(path: &Path) -> Result<Self, MediaRegistryError> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.file_type().is_file() && !meta.file_type().is_symlink() => {}
            _ => return Err(MediaRegistryError::UnsafePath),
        }
        prepare_registry_path(path)?;
        // No SQLITE_OPEN_CREATE: refuse missing or replaced databases.
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type='table' AND name IN ('media_objects', 'media_notices', 'media_owners')",
            [],
            |row| row.get(0),
        )?;
        if count != 3 {
            return Err(MediaRegistryError::MissingSchema);
        }
        Self::initialize(conn)
    }

    pub fn in_memory() -> Result<Self, MediaRegistryError> {
        Self::initialize(Connection::open_in_memory()?)
    }

    fn initialize(conn: Connection) -> Result<Self, MediaRegistryError> {
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS media_objects (
               digest TEXT PRIMARY KEY,
               bytes INTEGER NOT NULL CHECK(bytes > 0)
             );
             CREATE TABLE IF NOT EXISTS media_notices (
               digest TEXT NOT NULL REFERENCES media_objects(digest) ON DELETE CASCADE,
               mime TEXT NOT NULL,
               source_url TEXT NOT NULL,
               creator TEXT NOT NULL,
               license TEXT NOT NULL,
               PRIMARY KEY(digest,mime,source_url,creator,license)
             );
             CREATE TABLE IF NOT EXISTS media_owners (
               digest TEXT NOT NULL REFERENCES media_objects(digest) ON DELETE CASCADE,
               kind TEXT NOT NULL CHECK(kind IN ('pack','cache','pin')),
               owner_id TEXT NOT NULL,
               PRIMARY KEY(digest,kind,owner_id)
             );",
        )?;
        Ok(Self { conn })
    }

    /// Explicitly bind a registry to the canonical media directory and
    /// underlying directory inode. Call only after a full media-integrity
    /// preflight and an operator's separate binding confirmation. Rebinding
    /// to a different root is never implicit, even if the registry is empty.
    pub fn bind_media_root(&mut self, root: &Path) -> Result<(), MediaRegistryError> {
        let identity = media_root_identity(root)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS media_registry_binding (
                singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                root_identity TEXT NOT NULL
            );",
        )?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT root_identity FROM media_registry_binding WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match existing {
            Some(bound) if bound != identity => return Err(MediaRegistryError::RootMismatch),
            Some(_) => {}
            None => {
                tx.execute(
                    "INSERT INTO media_registry_binding(singleton,root_identity) VALUES (1,?1)",
                    params![identity],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Fail closed on unbound or mismatched registries before any maintenance
    /// preflight or deletion. Never create binding tables on this read path.
    pub fn require_media_root_binding(&self, root: &Path) -> Result<(), MediaRegistryError> {
        let identity = media_root_identity(root)?;
        let table_exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master
             WHERE type='table' AND name='media_registry_binding')",
            [],
            |row| row.get(0),
        )?;
        if !table_exists {
            return Err(MediaRegistryError::UnboundRoot);
        }
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT root_identity FROM media_registry_binding WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match existing {
            None => Err(MediaRegistryError::UnboundRoot),
            Some(bound) if bound != identity => Err(MediaRegistryError::RootMismatch),
            Some(_) => Ok(()),
        }
    }

    /// Last fully successful, scheduled, bound media maintenance pass.
    /// Missing schedule metadata means no pass has yet succeeded. A malformed
    /// timestamp fails closed instead of permitting accidental early GC.
    pub(crate) fn media_maintenance_last_success(&self) -> Result<Option<u64>, MediaRegistryError> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master
             WHERE type='table' AND name='media_maintenance_schedule')",
            [],
            |row| row.get(0),
        )?;
        if !exists {
            return Ok(None);
        }
        let last: Option<i64> = self
            .conn
            .query_row(
                "SELECT last_success FROM media_maintenance_schedule WHERE singleton=1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match last {
            Some(value) if value >= 0 => Ok(Some(value as u64)),
            None => Ok(None),
            _ => Err(MediaRegistryError::InvalidInput),
        }
    }

    /// Called only after both GC phases succeed while holding the EXCLUSIVE
    /// media lease. Persist the success watermark in the ownership registry,
    /// not an unauthenticated file inside the media-object tree.
    pub(crate) fn mark_media_maintenance_success(
        &mut self,
        now_epoch_seconds: u64,
    ) -> Result<(), MediaRegistryError> {
        let timestamp =
            i64::try_from(now_epoch_seconds).map_err(|_| MediaRegistryError::InvalidInput)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS media_maintenance_schedule (
                singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                last_success INTEGER NOT NULL CHECK(last_success >= 0)
            );",
        )?;
        tx.execute(
            "INSERT INTO media_maintenance_schedule(singleton,last_success)
             VALUES (1,?1)
             ON CONFLICT(singleton) DO UPDATE
             SET last_success=MAX(last_success,excluded.last_success)",
            params![timestamp],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Register a digest derived from actual supplied bytes, never from a
    /// caller-provided hash. Identical bytes may have multiple attribution
    /// notices without duplicating object ownership.
    pub fn register_verified_bytes(
        &mut self,
        content: &[u8],
        notice: &MediaNotice,
    ) -> Result<String, MediaRegistryError> {
        if content.is_empty() || content.len() > 64 * 1024 * 1024 || !notice.validate() {
            return Err(MediaRegistryError::InvalidInput);
        }
        let bytes = i64::try_from(content.len()).map_err(|_| MediaRegistryError::InvalidInput)?;
        let digest = format!("{:x}", Sha256::digest(content));
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO media_objects(digest,bytes) VALUES (?1,?2)",
            params![digest, bytes],
        )?;
        let actual: i64 = tx.query_row(
            "SELECT bytes FROM media_objects WHERE digest=?1",
            params![digest],
            |row| row.get(0),
        )?;
        if actual != bytes {
            return Err(MediaRegistryError::ConflictingSize);
        }
        require_consistent_mime(&tx, &digest, &notice.mime)?;
        require_notice_capacity(&tx, &digest, notice)?;
        tx.execute(
            "INSERT OR IGNORE INTO media_notices(digest,mime,source_url,creator,license)
             VALUES (?1,?2,?3,?4,?5)",
            params![
                digest,
                notice.mime,
                notice.source_url,
                notice.creator,
                notice.license
            ],
        )?;
        tx.commit()?;
        Ok(digest)
    }
    /// Atomically register a verified object's identity, attribution and
    /// ownership under one SQLite IMMEDIATE transaction. A failed owner insert
    /// must not leave newly registered, unowned metadata behind.
    /// Unlike immutable batch registration, single installs are incremental.
    pub fn register_verified_owned_single(
        &mut self,
        content: &[u8],
        notice: &MediaNotice,
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<String, MediaRegistryError> {
        if !valid_owner_id(owner_id)
            || content.is_empty()
            || content.len() > 64 * 1024 * 1024
            || !notice.validate()
        {
            return Err(MediaRegistryError::InvalidInput);
        }
        let bytes = i64::try_from(content.len()).map_err(|_| MediaRegistryError::InvalidInput)?;
        let digest = format!("{:x}", Sha256::digest(content));
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT OR IGNORE INTO media_objects(digest,bytes) VALUES (?1,?2)",
            params![digest, bytes],
        )?;
        let actual: i64 = tx.query_row(
            "SELECT bytes FROM media_objects WHERE digest=?1",
            params![digest],
            |row| row.get(0),
        )?;
        if actual != bytes {
            return Err(MediaRegistryError::ConflictingSize);
        }
        require_consistent_mime(&tx, &digest, &notice.mime)?;
        require_notice_capacity(&tx, &digest, notice)?;
        tx.execute(
            "INSERT OR IGNORE INTO media_notices(digest,mime,source_url,creator,license)
             VALUES (?1,?2,?3,?4,?5)",
            params![
                digest,
                notice.mime,
                notice.source_url,
                notice.creator,
                notice.license
            ],
        )?;
        require_owner_capacity(&tx, &digest, kind, owner_id)?;
        tx.execute(
            "INSERT OR IGNORE INTO media_owners(digest,kind,owner_id) VALUES (?1,?2,?3)",
            params![digest, kind.as_str(), owner_id],
        )?;
        tx.commit()?;
        Ok(digest)
    }

    /// Register staged media with an exact, immutable inventory for this owner.
    /// Reinstalling the same inventory is idempotent; a different inventory
    /// must be rejected, never silently appended. An IMMEDIATE transaction
    /// serializes competing batch installers before the ownership comparison.
    /// The caller must persist and verify every object before this operation.
    pub fn register_verified_owned_batch(
        &mut self,
        assets: &[(&[u8], &MediaNotice)],
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<Vec<String>, MediaRegistryError> {
        if !valid_owner_id(owner_id)
            || assets.is_empty()
            || assets.len() > 100_000
            || assets.iter().any(|(bytes, notice)| {
                bytes.is_empty() || bytes.len() > 64 * 1024 * 1024 || !notice.validate()
            })
        {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut expected = BTreeMap::new();
        for &(content, _) in assets {
            expected.insert(
                format!("{:x}", Sha256::digest(content)),
                content.len() as u64,
            );
        }
        // Acquire SQLite's writer reservation before inspecting the owner.
        // A second connection cannot both observe the old inventory and
        // append a different one while this transaction is in progress.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = {
            let mut stmt = tx.prepare(
                "SELECT o.digest, o.bytes FROM media_owners r
                 JOIN media_objects o ON o.digest=r.digest
                 WHERE r.kind=?1 AND r.owner_id=?2 ORDER BY o.digest",
            )?;
            let rows = stmt.query_map(params![kind.as_str(), owner_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut existing = BTreeMap::new();
            for row in rows {
                let (digest, size) = row?;
                existing.insert(
                    digest,
                    u64::try_from(size).map_err(|_| MediaRegistryError::InvalidInput)?,
                );
            }
            existing
        };
        if !existing.is_empty() && existing != expected {
            return Err(MediaRegistryError::ConflictingInventory);
        }
        let mut digests = Vec::with_capacity(assets.len());
        for &(content, notice) in assets {
            let bytes =
                i64::try_from(content.len()).map_err(|_| MediaRegistryError::InvalidInput)?;
            let digest = format!("{:x}", Sha256::digest(content));
            tx.execute(
                "INSERT OR IGNORE INTO media_objects(digest,bytes) VALUES (?1,?2)",
                params![digest, bytes],
            )?;
            let actual: i64 = tx.query_row(
                "SELECT bytes FROM media_objects WHERE digest=?1",
                params![digest],
                |row| row.get(0),
            )?;
            if actual != bytes {
                return Err(MediaRegistryError::ConflictingSize);
            }
            require_consistent_mime(&tx, &digest, &notice.mime)?;
            require_notice_capacity(&tx, &digest, notice)?;
            tx.execute(
                "INSERT OR IGNORE INTO media_notices(digest,mime,source_url,creator,license)
                 VALUES (?1,?2,?3,?4,?5)",
                params![
                    digest,
                    notice.mime,
                    notice.source_url,
                    notice.creator,
                    notice.license
                ],
            )?;
            require_owner_capacity(&tx, &digest, kind, owner_id)?;
            tx.execute(
                "INSERT OR IGNORE INTO media_owners(digest,kind,owner_id) VALUES (?1,?2,?3)",
                params![digest, kind.as_str(), owner_id],
            )?;
            digests.push(digest);
        }
        tx.commit()?;
        Ok(digests)
    }

    pub fn add_owner(
        &self,
        digest: &str,
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<(), MediaRegistryError> {
        if !valid_digest(digest) || !valid_owner_id(owner_id) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let count: Option<i64> = self
            .conn
            .query_row(
                "SELECT bytes FROM media_objects WHERE digest=?1",
                params![digest],
                |row| row.get(0),
            )
            .optional()?;
        if count.is_none() {
            return Err(MediaRegistryError::UnknownObject);
        }
        // The count predicate and insertion run in one SQLite write
        // statement. A separate count-then-insert would let two connections
        // independently observe 1,023 owners and both exceed the audit limit.
        let current: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM media_owners WHERE digest=?1",
            params![digest],
            |row| row.get(0),
        )?;
        if !(0..=1024).contains(&current) {
            return Err(MediaRegistryError::TooManyOwners);
        }
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO media_owners(digest,kind,owner_id)
             SELECT ?1,?2,?3
             WHERE (SELECT COUNT(*) FROM media_owners WHERE digest=?1) < 1024",
            params![digest, kind.as_str(), owner_id],
        )?;
        if inserted == 0 {
            let already_owned: bool = self.conn.query_row(
                "SELECT EXISTS(
                   SELECT 1 FROM media_owners
                   WHERE digest=?1 AND kind=?2 AND owner_id=?3
                 )",
                params![digest, kind.as_str(), owner_id],
                |row| row.get(0),
            )?;
            if !already_owned {
                return Err(MediaRegistryError::TooManyOwners);
            }
        }
        Ok(())
    }

    pub fn remove_owner(
        &self,
        digest: &str,
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<(), MediaRegistryError> {
        if !valid_digest(digest) || !valid_owner_id(owner_id) {
            return Err(MediaRegistryError::InvalidInput);
        }
        self.conn.execute(
            "DELETE FROM media_owners WHERE digest=?1 AND kind=?2 AND owner_id=?3",
            params![digest, kind.as_str(), owner_id],
        )?;
        Ok(())
    }

    /// Release one owner's references in a bounded, IMMEDIATE transaction.
    /// This acquires SQLite's writer reservation before enumerating the owner:
    /// another installer cannot append a new claim between the inventory
    /// snapshot and the DELETE. Refuse oversized/corrupt inventories without
    /// deleting even a subset of the owner's claims.
    ///
    /// Returned digests are advisory only, NEVER filesystem deletion authority:
    /// another pack, cache or user pin may still own them, and byte GC must
    /// coordinate with concurrent installers and readers separately.
    pub fn remove_all_for_owner(
        &mut self,
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<Vec<String>, MediaRegistryError> {
        self.remove_all_for_owner_bounded(kind, owner_id, 100_000)
    }

    fn remove_all_for_owner_bounded(
        &mut self,
        kind: OwnerKind,
        owner_id: &str,
        limit: usize,
    ) -> Result<Vec<String>, MediaRegistryError> {
        if !valid_owner_id(owner_id) || !(1..=100_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let digests = {
            let mut stmt = tx.prepare(
                "SELECT digest FROM media_owners
                 WHERE kind=?1 AND owner_id=?2 ORDER BY digest LIMIT ?3",
            )?;
            let rows = stmt.query_map(
                params![kind.as_str(), owner_id, (limit + 1) as i64],
                |row| row.get::<_, String>(0),
            )?;
            let mut digests = Vec::new();
            for row in rows {
                let digest = row?;
                if !valid_digest(&digest) {
                    return Err(MediaRegistryError::InvalidInput);
                }
                digests.push(digest);
                if digests.len() > limit {
                    return Err(MediaRegistryError::TooManyCandidates);
                }
            }
            digests
        };
        tx.execute(
            "DELETE FROM media_owners WHERE kind=?1 AND owner_id=?2",
            params![kind.as_str(), owner_id],
        )?;
        tx.commit()?;
        Ok(digests)
    }

    /// Candidate digests for a separate, crash-safe byte GC transaction.
    /// This query never deletes objects or their attribution records.
    pub fn unowned_digests(&self) -> Result<Vec<String>, MediaRegistryError> {
        let mut stmt = self.conn.prepare(
            "SELECT o.digest FROM media_objects o
             WHERE NOT EXISTS (
               SELECT 1 FROM media_owners r WHERE r.digest=o.digest
             ) ORDER BY o.digest",
        )?;
        let hashes = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(hashes)
    }

    /// Bounded, read-only snapshot of registered objects with no pack, cache,
    /// or user-pin owners. This is advisory GC input, never deletion authority:
    /// ownership can change immediately after the query, and an interrupted
    /// installer may have stored bytes without creating a registry row.
    pub fn unowned_media_candidates(
        &self,
        limit: usize,
    ) -> Result<Vec<(String, u64)>, MediaRegistryError> {
        if !(1..=10_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut stmt = self.conn.prepare(
            "SELECT o.digest, o.bytes FROM media_objects o
             WHERE NOT EXISTS (
               SELECT 1 FROM media_owners r WHERE r.digest=o.digest
             ) ORDER BY o.digest LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![(limit + 1) as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut candidates = Vec::new();
        for row in rows {
            let (digest, bytes) = row?;
            if !valid_digest(&digest) || !(1..=64 * 1024 * 1024).contains(&bytes) {
                return Err(MediaRegistryError::InvalidInput);
            }
            candidates.push((digest, bytes as u64));
            if candidates.len() > limit {
                return Err(MediaRegistryError::TooManyCandidates);
            }
        }
        Ok(candidates)
    }

    /// Inspect a bounded list of unowned registered media while holding a
    /// SQLite IMMEDIATE write reservation. Competing registry writers cannot
    /// add a new owner until the callback returns and the reservation drops.
    /// Read connections remain free to inspect their existing snapshots.
    ///
    /// This is a registry-side building block, NOT filesystem deletion
    /// authority: installers may publish bytes before registering them,
    /// active readers may retain file handles, and foreign processes may
    /// write outside this registry. Never unlink files in this callback
    /// without a separately enforced filesystem/reader protocol.
    pub fn with_reserved_unowned_media<T>(
        &mut self,
        limit: usize,
        inspect: impl FnOnce(&[(String, u64)]) -> T,
    ) -> Result<T, MediaRegistryError> {
        if !(1..=10_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let candidates = {
            let mut stmt = tx.prepare(
                "SELECT o.digest, o.bytes FROM media_objects o
                 WHERE NOT EXISTS (
                    SELECT 1 FROM media_owners r WHERE r.digest=o.digest
                 ) ORDER BY o.digest LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![(limit + 1) as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut candidates = Vec::new();
            for row in rows {
                let (digest, bytes) = row?;
                if !valid_digest(&digest) || !(1..=64 * 1024 * 1024).contains(&bytes) {
                    return Err(MediaRegistryError::InvalidInput);
                }
                candidates.push((digest, bytes as u64));
                if candidates.len() > limit {
                    return Err(MediaRegistryError::TooManyCandidates);
                }
            }
            candidates
        };
        let output = inspect(&candidates);
        // No data changes are made by this reservation. Dropping the
        // transaction releases the cross-connection writer reservation even
        // if the callback returned an error as its generic output.
        drop(tx);
        Ok(output)
    }

    /// Atomically remove registry rows for a bounded, validated unowned
    /// inventory while holding SQLite's IMMEDIATE writer reservation.
    /// Called only by a collector that holds the EXCLUSIVE media lease.
    /// If validation fails, the transaction rolls back without deleting
    /// *any* registration, attribution or ownership row. Once committed,
    /// physical file unlinking must happen before releasing that lease.
    ///
    /// The returned registered digests have *no owners*. A crash after the
    /// commit but before unlinking leaves recoverable unregistered byte
    /// orphans, never registered media that points to already-deleted bytes.
    pub(crate) fn commit_verified_unowned_media<T, E>(
        &mut self,
        limit: usize,
        validate: impl FnOnce(&[(String, u64)]) -> Result<T, E>,
    ) -> VerifiedUnownedCommit<T, E> {
        if !(1..=10_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let entries = {
            let mut statement = tx.prepare(
                "SELECT o.digest, o.bytes FROM media_objects o
                 WHERE NOT EXISTS (
                   SELECT 1 FROM media_owners r WHERE r.digest=o.digest
                 ) ORDER BY o.digest LIMIT ?1",
            )?;
            let rows = statement.query_map(params![(limit + 1) as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            let mut entries = Vec::new();
            for row in rows {
                let (digest, bytes) = row?;
                if !valid_digest(&digest) || !(1..=64 * 1024 * 1024).contains(&bytes) {
                    return Err(MediaRegistryError::InvalidInput);
                }
                entries.push((digest, bytes as u64));
                if entries.len() > limit {
                    return Err(MediaRegistryError::TooManyCandidates);
                }
            }
            entries
        };
        let verified = match validate(&entries) {
            Ok(receipt) => receipt,
            Err(error) => return Ok(Err(error)),
        };
        for (digest, bytes) in &entries {
            let affected = tx.execute(
                "DELETE FROM media_objects
                 WHERE digest=?1 AND bytes=?2 AND NOT EXISTS (
                   SELECT 1 FROM media_owners WHERE media_owners.digest=media_objects.digest
                 )",
                params![digest, *bytes as i64],
            )?;
            if affected != 1 {
                return Err(MediaRegistryError::ConflictingInventory);
            }
        }
        tx.commit()?;
        Ok(Ok((verified, entries)))
    }

    /// Filter a scanned published-object inventory under an IMMEDIATE SQLite
    /// writer reservation. The caller must already hold the EXCLUSIVE media
    /// lease, which excludes cooperating installers, readers and publishers.
    /// The callback may reclaim only objects with no registry row, and runs
    /// before the SQLite reservation is released. A crash after unlink
    /// cannot invalidate a registered owner because there was no row.
    pub(crate) fn with_reserved_unregistered_media<T>(
        &mut self,
        observed_digests: &[String],
        inspect: impl FnOnce(&[String]) -> T,
    ) -> Result<T, MediaRegistryError> {
        if observed_digests.len() > 10_000
            || observed_digests.windows(2).any(|pair| pair[0] >= pair[1])
            || observed_digests.iter().any(|digest| !valid_digest(digest))
        {
            return Err(MediaRegistryError::InvalidInput);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut absent = Vec::new();
        for digest in observed_digests {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM media_objects WHERE digest=?1)",
                params![digest],
                |row| row.get(0),
            )?;
            if !exists {
                absent.push(digest.clone());
            }
        }
        let outcome = inspect(&absent);
        drop(tx);
        Ok(outcome)
    }

    /// Bounded, deterministic inventory of *all* registered objects, including
    /// pack/cache/pin-owned media. The unowned GC candidate query is insufficient
    /// for an integrity audit: corruption of a still-owned figure must be caught.
    /// This is a read-only SQLite snapshot, not deletion authorization.
    pub fn registered_media_candidates(
        &self,
        limit: usize,
    ) -> Result<Vec<(String, u64)>, MediaRegistryError> {
        if !(1..=10_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut stmt = self
            .conn
            .prepare("SELECT digest, bytes FROM media_objects ORDER BY digest LIMIT ?1")?;
        let rows = stmt.query_map(params![(limit + 1) as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut objects = Vec::new();
        for row in rows {
            let (digest, bytes) = row?;
            if !valid_digest(&digest) || !(1..=64 * 1024 * 1024).contains(&bytes) {
                return Err(MediaRegistryError::InvalidInput);
            }
            objects.push((digest, bytes as u64));
            if objects.len() > limit {
                return Err(MediaRegistryError::TooManyCandidates);
            }
        }
        Ok(objects)
    }

    /// Read-only registered-object lookup for advisory filesystem orphan
    /// audits. A row can be added concurrently after this observation.
    pub fn registered_digest_size(&self, digest: &str) -> Result<Option<u64>, MediaRegistryError> {
        if !valid_digest(digest) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let bytes: Option<i64> = self
            .conn
            .query_row(
                "SELECT bytes FROM media_objects WHERE digest=?1",
                params![digest],
                |row| row.get(0),
            )
            .optional()?;
        bytes
            .map(|size| {
                if !(1..=64 * 1024 * 1024).contains(&size) {
                    return Err(MediaRegistryError::InvalidInput);
                }
                Ok(size as u64)
            })
            .transpose()
    }

    /// Efficient owner-scoped digest lookup for on-demand asset reads. This
    /// checks a registered claim, not the bytes, manifest, or media license.
    pub fn owned_digest_size(
        &self,
        kind: OwnerKind,
        owner_id: &str,
        digest: &str,
    ) -> Result<Option<u64>, MediaRegistryError> {
        if !valid_owner_id(owner_id) || !valid_digest(digest) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let bytes: Option<i64> = self
            .conn
            .query_row(
                "SELECT o.bytes FROM media_objects o
                 JOIN media_owners r ON r.digest=o.digest
                 WHERE r.kind=?1 AND r.owner_id=?2 AND o.digest=?3",
                params![kind.as_str(), owner_id, digest],
                |row| row.get(0),
            )
            .optional()?;
        bytes
            .map(|size| {
                if !(1..=64 * 1024 * 1024).contains(&size) {
                    return Err(MediaRegistryError::InvalidInput);
                }
                Ok(size as u64)
            })
            .transpose()
    }

    /// Resolve one pack-owned object's declared MIME only when its complete
    /// bounded attribution set is valid. A MIME-only reader must not bypass
    /// the same notice integrity and fanout checks as the attribution UI.
    /// Neither this metadata nor a registered digest proves upstream authenticity.
    pub fn owned_digest_mime(
        &self,
        kind: OwnerKind,
        owner_id: &str,
        digest: &str,
    ) -> Result<Option<String>, MediaRegistryError> {
        let notices = self.owned_digest_notices(kind, owner_id, digest)?;
        Ok(notices.first().map(|notice| notice.mime.clone()))
    }

    /// Return bounded, MIME-consistent attribution for an owner-scoped object.
    /// This preserves creator/source/license records without treating caller-supplied
    /// notice fields as authenticated Wikimedia provenance. A corrupt registry with
    /// over 1,024 notices or conflicting MIME claims must not reach a reader UI.
    pub fn owned_digest_notices(
        &self,
        kind: OwnerKind,
        owner_id: &str,
        digest: &str,
    ) -> Result<Vec<MediaNotice>, MediaRegistryError> {
        if self.owned_digest_size(kind, owner_id, digest)?.is_none() {
            return Ok(Vec::new());
        }
        // This reader-facing API must bound corrupted SQLite notice fanout.
        // One extra row distinguishes exactly-at-limit from over-limit.
        const MAX_SCOPED_NOTICES: usize = 1024;
        let mut statement = self.conn.prepare(
            "SELECT mime, source_url, creator, license FROM media_notices
             WHERE digest=?1 ORDER BY source_url, creator, license, mime LIMIT ?2",
        )?;
        let rows =
            statement.query_map(params![digest, (MAX_SCOPED_NOTICES + 1) as i64], |row| {
                Ok(MediaNotice {
                    mime: row.get(0)?,
                    source_url: row.get(1)?,
                    creator: row.get(2)?,
                    license: row.get(3)?,
                })
            })?;
        let mut notices = Vec::new();
        let mut mime: Option<String> = None;
        for notice in rows {
            if notices.len() == MAX_SCOPED_NOTICES {
                return Err(MediaRegistryError::TooManyNotices);
            }
            let notice = notice?;
            if !notice.validate() {
                return Err(MediaRegistryError::InvalidInput);
            }
            if let Some(previous) = &mime {
                if previous != &notice.mime {
                    return Err(MediaRegistryError::ConflictingMime);
                }
            } else {
                mime = Some(notice.mime.clone());
            }
            notices.push(notice);
        }
        if notices.is_empty() {
            return Err(MediaRegistryError::InvalidInput);
        }
        Ok(notices)
    }

    /// Return only this owner's registered digest/byte claims, in stable order.
    /// Bound the owner inventory to the same 100,000-object ceiling as the
    /// batch installer. A corrupted or oversized SQLite registry must fail
    /// closed rather than allocate an unbounded inventory for pack verification.
    /// These claims are not proof that the objects still exist on disk.
    pub fn owned_media(
        &self,
        kind: OwnerKind,
        owner_id: &str,
    ) -> Result<Vec<(String, u64)>, MediaRegistryError> {
        self.owned_media_bounded(kind, owner_id, 100_000)
    }

    fn owned_media_bounded(
        &self,
        kind: OwnerKind,
        owner_id: &str,
        limit: usize,
    ) -> Result<Vec<(String, u64)>, MediaRegistryError> {
        if !valid_owner_id(owner_id) || !(1..=100_000).contains(&limit) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut stmt = self.conn.prepare(
            "SELECT o.digest, o.bytes FROM media_objects o
             JOIN media_owners r ON r.digest=o.digest
             WHERE r.kind=?1 AND r.owner_id=?2 ORDER BY o.digest LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![kind.as_str(), owner_id, (limit + 1) as i64],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )?;
        let mut entries = Vec::new();
        for row in rows {
            let (digest, size) = row?;
            if !valid_digest(&digest) || !(1..=64 * 1024 * 1024).contains(&size) {
                return Err(MediaRegistryError::InvalidInput);
            }
            if entries.len() == limit {
                return Err(MediaRegistryError::TooManyCandidates);
            }
            entries.push((digest, size as u64));
        }
        Ok(entries)
    }

    /// Check every persisted attribution notice for a registered digest,
    /// including media without a current owner. An object with no valid notice
    /// is not safe to present as an attributed offline visual. Bound rows to
    /// prevent a corrupted registry from exhausting memory or audit time.
    /// This is a read-only SQLite observation, not publisher authentication.
    pub fn audit_registered_notices(
        &self,
        digest: &str,
        max_notices: usize,
    ) -> Result<usize, MediaRegistryError> {
        if !valid_digest(digest) || !(1..=1024).contains(&max_notices) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut stmt = self.conn.prepare(
            "SELECT mime, source_url, creator, license FROM media_notices
             WHERE digest=?1 ORDER BY mime, source_url, creator, license LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![digest, (max_notices + 1) as i64], |row| {
            Ok(MediaNotice {
                mime: row.get(0)?,
                source_url: row.get(1)?,
                creator: row.get(2)?,
                license: row.get(3)?,
            })
        })?;
        let mut count = 0usize;
        let mut mime: Option<String> = None;
        for notice in rows {
            count += 1;
            if count > max_notices {
                return Err(MediaRegistryError::TooManyNotices);
            }
            let notice = notice?;
            if !notice.validate() {
                return Err(MediaRegistryError::InvalidInput);
            }
            if let Some(previous) = &mime {
                if previous != &notice.mime {
                    return Err(MediaRegistryError::ConflictingMime);
                }
            } else {
                mime = Some(notice.mime);
            }
        }
        if count == 0 {
            return Err(MediaRegistryError::InvalidInput);
        }
        Ok(count)
    }

    /// Validate bounded pack/cache/pin owner claims for one registered digest.
    /// This read-only check is not authorization to delete unowned bytes.
    pub fn audit_registered_owners(
        &self,
        digest: &str,
        max_owners: usize,
    ) -> Result<usize, MediaRegistryError> {
        if !valid_digest(digest) || !(1..=1024).contains(&max_owners) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let mut stmt = self.conn.prepare(
            "SELECT kind, owner_id FROM media_owners
             WHERE digest=?1 ORDER BY kind, owner_id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![digest, (max_owners + 1) as i64], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut count = 0usize;
        for row in rows {
            count += 1;
            if count > max_owners {
                return Err(MediaRegistryError::TooManyOwners);
            }
            let (kind, owner_id) = row?;
            if !matches!(kind.as_str(), "pack" | "cache" | "pin") || !valid_owner_id(&owner_id) {
                return Err(MediaRegistryError::InvalidInput);
            }
        }
        Ok(count)
    }

    /// Detect dangling owners/notices that object-scoped integrity checks miss.
    pub fn audit_unregistered_references(&self) -> Result<(), MediaRegistryError> {
        let dangling: i64 = self.conn.query_row(
            "SELECT EXISTS(
               SELECT 1 FROM media_owners r
               WHERE NOT EXISTS (SELECT 1 FROM media_objects o WHERE o.digest=r.digest)
             ) OR EXISTS(
               SELECT 1 FROM media_notices n
               WHERE NOT EXISTS (SELECT 1 FROM media_objects o WHERE o.digest=n.digest)
             )",
            [],
            |row| row.get(0),
        )?;
        if dangling != 0 {
            return Err(MediaRegistryError::InvalidInput);
        }
        Ok(())
    }

    pub fn notice_count(&self, digest: &str) -> Result<u64, MediaRegistryError> {
        if !valid_digest(digest) {
            return Err(MediaRegistryError::InvalidInput);
        }
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM media_notices WHERE digest=?1",
            params![digest],
            |row| row.get(0),
        )?;
        u64::try_from(count).map_err(|_| MediaRegistryError::InvalidInput)
    }
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn valid_owner_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(creator: &str) -> MediaNotice {
        MediaNotice {
            mime: "image/png".into(),
            source_url: "https://commons.wikimedia.org/wiki/File:Example.png".into(),
            creator: creator.into(),
            license: "CC BY-SA 4.0".into(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn disk_registry_refuses_group_or_world_writable_ownership_database() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-media-registry-mode-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let database = root.join("registry.sqlite");
        let registry = MediaRegistry::open(&database).unwrap();
        drop(registry);
        for mode in [0o620, 0o602, 0o666] {
            fs::set_permissions(&database, fs::Permissions::from_mode(mode)).unwrap();
            assert!(matches!(
                MediaRegistry::open_existing(&database),
                Err(MediaRegistryError::UnsafePath)
            ));
            assert!(matches!(
                MediaRegistry::open(&database),
                Err(MediaRegistryError::UnsafePath)
            ));
        }
        fs::set_permissions(&database, fs::Permissions::from_mode(0o600)).unwrap();
        MediaRegistry::open_existing(&database).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn reserved_unowned_snapshot_blocks_competing_sqlite_owner_writes() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-gc-reservation-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let database = root.join("registry.sqlite");
        let mut registry = MediaRegistry::open(&database).unwrap();
        let digest = registry
            .register_verified_bytes(b"candidate bytes", &notice("Creator"))
            .unwrap();
        let other = Connection::open(&database).unwrap();
        other
            .busy_timeout(std::time::Duration::from_millis(0))
            .unwrap();

        let candidates = registry
            .with_reserved_unowned_media(1, |candidates| {
                assert_eq!(candidates, &[(digest.clone(), 15)]);
                // SQLite allows another connection to read, but a competing
                // owner insert must not commit during our write reservation.
                let other_size: i64 = other
                    .query_row(
                        "SELECT bytes FROM media_objects WHERE digest=?1",
                        params![digest],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(other_size, 15);
                assert!(other
                    .execute(
                        "INSERT INTO media_owners(digest,kind,owner_id)
                         VALUES (?1,'pack','late-install')",
                        params![digest],
                    )
                    .is_err());
                candidates.to_vec()
            })
            .unwrap();
        assert_eq!(candidates.len(), 1);
        // The writer reservation was released without deleting metadata.
        other
            .execute(
                "INSERT INTO media_owners(digest,kind,owner_id)
                 VALUES (?1,'pack','late-install')",
                params![digest],
            )
            .unwrap();
        assert!(registry
            .with_reserved_unowned_media(1, |items| items.to_vec())
            .unwrap()
            .is_empty());

        // Invalid bounds do not call the callback or reserve a writer.
        assert!(matches!(
            registry.with_reserved_unowned_media(0, |_| panic!("invalid limit")),
            Err(MediaRegistryError::InvalidInput)
        ));
        drop(other);
        drop(registry);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn disk_registry_rejects_symlink_hardlink_and_traversal_aliases() {
        use std::os::unix::fs::{symlink, MetadataExt};
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-media-registry-path-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let database = root.join("registry.sqlite");
        let mut registry = MediaRegistry::open(&database).unwrap();
        let digest = registry
            .register_verified_bytes(b"diagram", &notice("Author"))
            .unwrap();
        assert_eq!(fs::metadata(&database).unwrap().mode() & 0o777, 0o600);
        drop(registry);
        assert_eq!(
            MediaRegistry::open(&database)
                .unwrap()
                .registered_digest_size(&digest)
                .unwrap(),
            Some(7)
        );

        let alias = root.join("alias.sqlite");
        symlink(&database, &alias).unwrap();
        assert!(matches!(
            MediaRegistry::open(&alias),
            Err(MediaRegistryError::UnsafePath)
        ));
        let linked = root.join("linked.sqlite");
        fs::hard_link(&database, &linked).unwrap();
        assert!(matches!(
            MediaRegistry::open(&database),
            Err(MediaRegistryError::UnsafePath)
        ));
        assert!(matches!(
            MediaRegistry::open(&linked),
            Err(MediaRegistryError::UnsafePath)
        ));
        fs::remove_file(&linked).unwrap();

        let parent_alias = root.join("alias-parent");
        symlink(&root, &parent_alias).unwrap();
        assert!(matches!(
            MediaRegistry::open(&parent_alias.join("registry.sqlite")),
            Err(MediaRegistryError::UnsafePath)
        ));
        assert!(matches!(
            MediaRegistry::open(&root.join("subdir").join("..").join("registry.sqlite")),
            Err(MediaRegistryError::UnsafePath)
        ));
        assert!(matches!(
            MediaRegistry::open(&root),
            Err(MediaRegistryError::UnsafePath)
        ));
        assert_eq!(
            MediaRegistry::open(&database)
                .unwrap()
                .registered_digest_size(&digest)
                .unwrap(),
            Some(7)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scoped_digest_query_checks_owner_kind_and_revocation() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"figure", &notice("A"))
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "physics", &digest)
                .unwrap(),
            None
        );
        registry
            .add_owner(&digest, OwnerKind::Cache, "physics")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "physics", &digest)
                .unwrap(),
            None
        );
        registry
            .add_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "physics", &digest)
                .unwrap(),
            Some(6)
        );
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            None
        );
        assert!(matches!(
            registry.owned_digest_size(OwnerKind::Pack, "../physics", &digest),
            Err(MediaRegistryError::InvalidInput)
        ));
        registry
            .remove_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "physics", &digest)
                .unwrap(),
            None
        );
    }

    #[test]
    fn owned_digest_notices_preserve_creators_with_owner_scoping() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let alice = notice("Alice");
        let bob = notice("Bob");
        let digest = registry.register_verified_bytes(b"figure", &alice).unwrap();
        registry.register_verified_bytes(b"figure", &bob).unwrap();
        assert!(registry
            .owned_digest_notices(OwnerKind::Pack, "math", &digest)
            .unwrap()
            .is_empty());
        registry
            .add_owner(&digest, OwnerKind::Cache, "math")
            .unwrap();
        assert!(registry
            .owned_digest_notices(OwnerKind::Pack, "math", &digest)
            .unwrap()
            .is_empty());
        registry
            .add_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_notices(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            vec![alice, bob]
        );
        assert!(registry
            .owned_digest_notices(OwnerKind::Pack, "other", &digest)
            .unwrap()
            .is_empty());
        registry
            .remove_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        assert!(registry
            .owned_digest_notices(OwnerKind::Pack, "math", &digest)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn owner_scoped_notice_reads_reject_conflicting_mime_and_excessive_fanout() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"scoped visual", &notice("Alice"))
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        // Inject a damaged historical row directly: public writes now reject
        // conflicting MIME, but reader validation must still detect corruption.
        registry
            .register_verified_bytes(b"scoped visual", &notice("Bob"))
            .unwrap();
        registry
            .conn
            .execute(
                "UPDATE media_notices SET mime='image/svg+xml'
                 WHERE digest=?1 AND creator='Bob'",
                params![digest],
            )
            .unwrap();
        assert!(matches!(
            registry.owned_digest_notices(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::ConflictingMime)
        ));
        registry
            .conn
            .execute(
                "DELETE FROM media_notices WHERE digest=?1 AND mime='image/svg+xml'",
                params![digest],
            )
            .unwrap();
        // The original Alice notice plus 1,024 unique creators exceeds the
        // reader-facing limit. A different pack cannot see these notices.
        for i in 0..1024 {
            registry
                .conn
                .execute(
                    "INSERT INTO media_notices(digest,mime,source_url,creator,license)
                     VALUES (?1,?2,?3,?4,?5)",
                    params![
                        digest,
                        "image/png",
                        "https://commons.wikimedia.org/wiki/File:Diagram.png",
                        format!("Creator {i}"),
                        "CC BY-SA 4.0"
                    ],
                )
                .unwrap();
        }
        assert!(matches!(
            registry.owned_digest_notices(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::TooManyNotices)
        ));
        assert!(matches!(
            registry.owned_digest_mime(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::TooManyNotices)
        ));
        assert!(registry
            .owned_digest_notices(OwnerKind::Pack, "math", &digest)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn owner_scoped_mime_and_notice_reads_reject_corrupt_mime() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"scoped visual", &notice("Alice"))
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        registry
            .conn
            .execute(
                "UPDATE media_notices SET mime='text/html; charset=utf-8' WHERE digest=?1",
                params![digest],
            )
            .unwrap();
        assert!(matches!(
            registry.owned_digest_mime(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert!(matches!(
            registry.owned_digest_notices(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::InvalidInput)
        ));
        registry
            .conn
            .execute(
                "UPDATE media_notices SET mime='image/png', creator='Alice' || char(10) WHERE digest=?1",
                params![digest],
            )
            .unwrap();
        assert!(matches!(
            registry.owned_digest_mime(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert!(matches!(
            registry.owned_digest_notices(OwnerKind::Pack, "physics", &digest),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert_eq!(
            registry
                .owned_digest_mime(OwnerKind::Pack, "unrelated", &digest)
                .unwrap(),
            None
        );
    }

    #[test]
    fn owner_inventory_is_bounded_and_rejects_corrupt_size_claims() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let mut digests = Vec::new();
        for bytes in [b"first".as_slice(), b"second", b"third"] {
            let digest = registry
                .register_verified_bytes(bytes, &notice("A"))
                .unwrap();
            registry
                .add_owner(&digest, OwnerKind::Pack, "science")
                .unwrap();
            digests.push(digest);
        }
        assert_eq!(
            registry
                .owned_media(OwnerKind::Pack, "science")
                .unwrap()
                .len(),
            3
        );
        assert!(matches!(
            registry.owned_media_bounded(OwnerKind::Pack, "science", 2),
            Err(MediaRegistryError::TooManyCandidates)
        ));
        assert!(matches!(
            registry.owned_media_bounded(OwnerKind::Pack, "science", 0),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert_eq!(
            registry
                .owned_media_bounded(OwnerKind::Pack, "science", 3)
                .unwrap()
                .len(),
            3
        );

        // A positive but impossible SQLite size must never reach the
        // pack's required-media comparison or an owner-scoped reader.
        registry
            .conn
            .execute(
                "UPDATE media_objects SET bytes=?2 WHERE digest=?1",
                params![digests[0], 64_i64 * 1024 * 1024 + 1],
            )
            .unwrap();
        assert!(matches!(
            registry.owned_media(OwnerKind::Pack, "science"),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert!(matches!(
            registry.owned_digest_size(OwnerKind::Pack, "science", &digests[0]),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert_eq!(
            registry
                .owned_digest_size(OwnerKind::Pack, "unrelated", &digests[0])
                .unwrap(),
            None
        );
    }

    #[test]
    fn owned_digest_mime_requires_pack_scope_and_rejects_conflicts() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"asset", &notice("Alice"))
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_mime(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            None
        );
        registry
            .add_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_mime(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            Some("image/png".into())
        );
        registry
            .register_verified_bytes(b"asset", &notice("Bob"))
            .unwrap();
        registry
            .conn
            .execute(
                "UPDATE media_notices SET mime='image/svg+xml'
                 WHERE digest=?1 AND creator='Bob'",
                params![digest],
            )
            .unwrap();
        assert!(matches!(
            registry.owned_digest_mime(OwnerKind::Pack, "math", &digest),
            Err(MediaRegistryError::ConflictingMime)
        ));
        registry
            .remove_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        assert_eq!(
            registry
                .owned_digest_mime(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            None
        );
    }

    #[test]
    fn invalid_mime_types_cannot_enter_durable_media_attribution() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        for mime in [
            "",
            "image",
            "image/",
            "/png",
            "image/png; charset=utf-8",
            "image/png\r\nX-Injected: yes",
            "image/png ",
            "image/\tjpeg",
            "image\\png",
            "image/svg+xml\0",
        ] {
            let mut bad = notice("Author");
            bad.mime = mime.into();
            assert!(!bad.validate(), "accepted unsafe MIME: {mime:?}");
            assert!(matches!(
                registry.register_verified_bytes(b"diagram", &bad),
                Err(MediaRegistryError::InvalidInput)
            ));
        }
        let mut svg = notice("Author");
        svg.mime = "image/svg+xml".into();
        assert!(svg.validate());
        assert!(registry.unowned_digests().unwrap().is_empty());
    }

    #[test]
    fn attribution_display_text_rejects_control_and_bidi_spoofing() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        for text in [
            "",
            "  ",
            "Author\nInjected",
            "Author\rSpoof",
            "Person\0Other",
            "A\u{202e}evil",
            "A\u{2066}evil",
            "A\u{0085}evil",
        ] {
            for in_creator in [true, false] {
                let mut bad = notice("Valid");
                if in_creator {
                    bad.creator = text.into();
                } else {
                    bad.license = text.into();
                }
                assert!(!bad.validate(), "accepted malformed notice: {text:?}");
                assert!(matches!(
                    registry.register_verified_bytes(b"diagram", &bad),
                    Err(MediaRegistryError::InvalidInput)
                ));
            }
        }
        let mut international = notice("Renée 李");
        international.license = "CC BY-SA — 4.0".into();
        assert!(international.validate());
        assert!(registry.unowned_digests().unwrap().is_empty());
    }

    #[test]
    fn unsafe_attribution_source_urls_are_rejected_before_registration() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        for source in [
            "",
            "javascript:alert(1)",
            "data:text/html,malicious",
            "//commons.wikimedia.org/wiki/File:Figure.png",
            "https:///wiki/File:Figure.png",
            "https://user@commons.wikimedia.org/wiki/File:Figure.png",
            "https://commons.wikimedia.org/evil\\path",
            "https://commons.wikimedia.org/evil\npath",
            "https://commons.wikimedia.org/space in path",
            "https://wiki.example.org:abc/File:Example.png",
            "https://wiki.example.org:0/File:Example.png",
            "https://wiki.example.org:65536/File:Example.png",
            "https://wiki.example.org:/File:Example.png",
            "https://wiki.example.org%40evil.test/File:Example.png",
            "https://-wiki.example.org/File:Example.png",
            "https://wiki..example.org/File:Example.png",
            "https://[not-an-ipv6]/File:Example.png",
            "https://[::1/File:Example.png",
            "https://[::1]oops/File:Example.png",
        ] {
            let mut bad = notice("Author");
            bad.source_url = source.to_owned();
            assert!(!bad.validate(), "accepted unsafe source: {source:?}");
            assert!(matches!(
                registry.register_verified_bytes(b"figure", &bad),
                Err(MediaRegistryError::InvalidInput)
            ));
        }
        assert!(notice("Author").validate());
        let mut ipv6 = notice("Author");
        ipv6.source_url = "https://[2001:db8::1]:443/wiki/File:Example.png".into();
        assert!(ipv6.validate());
        assert_eq!(registry.unowned_digests().unwrap().len(), 0);
    }

    #[test]
    fn shared_pack_ownership_and_pin_prevent_premature_gc() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"image data", &notice("A"))
            .unwrap();
        assert_eq!(
            registry
                .register_verified_bytes(b"image data", &notice("B"))
                .unwrap(),
            digest
        );
        assert_eq!(registry.notice_count(&digest).unwrap(), 2);
        registry
            .add_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::UserPin, "user")
            .unwrap();
        registry
            .remove_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        registry
            .remove_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        assert!(registry.unowned_digests().unwrap().is_empty());
        registry
            .remove_owner(&digest, OwnerKind::UserPin, "user")
            .unwrap();
        assert_eq!(registry.unowned_digests().unwrap(), vec![digest]);
    }

    #[test]
    fn batch_rolls_back_earlier_rows_when_later_size_conflicts() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let first = b"diagram";
        let second = b"figure";
        let first_digest = format!("{:x}", Sha256::digest(first));
        let second_digest = format!("{:x}", Sha256::digest(second));
        registry
            .conn
            .execute(
                "INSERT INTO media_objects(digest,bytes) VALUES (?1,?2)",
                params![second_digest, 99],
            )
            .unwrap();
        let attribution = notice("Creator");
        let assets: &[(&[u8], &MediaNotice)] = &[(first, &attribution), (second, &attribution)];
        assert!(matches!(
            registry.register_verified_owned_batch(assets, OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::ConflictingSize)
        ));
        assert!(registry
            .owned_media(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());
        assert_eq!(registry.notice_count(&first_digest).unwrap(), 0);
        assert_eq!(registry.notice_count(&second_digest).unwrap(), 0);
        assert_eq!(registry.unowned_digests().unwrap(), vec![second_digest]);
    }

    #[test]
    fn write_time_mime_conflict_rejects_new_attribution_without_mutation() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"same figure", &notice("Alice"))
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::Pack, "math")
            .unwrap();
        let mut conflicting = notice("Bob");
        conflicting.mime = "image/svg+xml".into();
        assert!(matches!(
            registry.register_verified_bytes(b"same figure", &conflicting),
            Err(MediaRegistryError::ConflictingMime)
        ));
        assert_eq!(registry.notice_count(&digest).unwrap(), 1);
        assert_eq!(
            registry
                .owned_digest_mime(OwnerKind::Pack, "math", &digest)
                .unwrap(),
            Some("image/png".into())
        );
        // Distinct creators with the same MIME remain valid for shared bytes.
        registry
            .register_verified_bytes(b"same figure", &notice("Bob"))
            .unwrap();
        assert_eq!(registry.notice_count(&digest).unwrap(), 2);
    }

    #[test]
    fn batch_mime_conflict_rolls_back_all_objects_notices_and_owners() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let png = notice("Alice");
        let mut svg = notice("Bob");
        svg.mime = "image/svg+xml".into();
        let assets = [
            (b"new figure".as_slice(), &png),
            (b"shared figure".as_slice(), &png),
            (b"shared figure".as_slice(), &svg),
        ];
        assert!(matches!(
            registry.register_verified_owned_batch(&assets, OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::ConflictingMime)
        ));
        assert!(registry.unowned_digests().unwrap().is_empty());
        assert!(registry
            .owned_media(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());

        let initial = [(b"shared figure".as_slice(), &png)];
        let digests = registry
            .register_verified_owned_batch(&initial, OwnerKind::Pack, "math")
            .unwrap();
        let conflicting = [
            (b"another figure".as_slice(), &png),
            (b"shared figure".as_slice(), &svg),
        ];
        assert!(matches!(
            registry.register_verified_owned_batch(&conflicting, OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::ConflictingMime)
        ));
        assert_eq!(registry.notice_count(&digests[0]).unwrap(), 1);
        assert!(registry
            .owned_media(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());
        assert_eq!(
            registry.owned_media(OwnerKind::Pack, "math").unwrap(),
            vec![(digests[0].clone(), b"shared figure".len() as u64)]
        );
    }

    #[test]
    fn notice_write_limit_preserves_readability_and_idempotent_registration() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let first = notice("Author 0");
        let digest = registry.register_verified_bytes(b"figure", &first).unwrap();
        registry
            .add_owner(&digest, OwnerKind::Pack, "physics")
            .unwrap();
        for index in 1..1024 {
            registry
                .register_verified_bytes(b"figure", &notice(&format!("Author {index}")))
                .unwrap();
        }
        assert_eq!(registry.notice_count(&digest).unwrap(), 1024);
        registry.register_verified_bytes(b"figure", &first).unwrap();
        assert!(matches!(
            registry.register_verified_bytes(b"figure", &notice("Overflow")),
            Err(MediaRegistryError::TooManyNotices)
        ));
        assert_eq!(registry.notice_count(&digest).unwrap(), 1024);
        assert_eq!(
            registry
                .owned_digest_notices(OwnerKind::Pack, "physics", &digest)
                .unwrap()
                .len(),
            1024
        );
    }

    #[test]
    fn batch_notice_overflow_rolls_back_all_rows() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let notices: Vec<_> = (0..1025)
            .map(|index| notice(&format!("Author {index}")))
            .collect();
        let assets: Vec<_> = notices
            .iter()
            .map(|notice| (b"shared image".as_slice(), notice))
            .collect();
        assert!(matches!(
            registry.register_verified_owned_batch(&assets, OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::TooManyNotices)
        ));
        assert!(registry.unowned_digests().unwrap().is_empty());
        assert!(registry
            .owned_media(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn owner_write_limit_preserves_existing_claims_and_allows_replacement() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let digest = registry
            .register_verified_bytes(b"shared figure", &notice("Alice"))
            .unwrap();
        for index in 0..1024 {
            registry
                .add_owner(&digest, OwnerKind::Pack, &format!("pack_{index}"))
                .unwrap();
        }
        assert_eq!(
            registry.audit_registered_owners(&digest, 1024).unwrap(),
            1024
        );
        registry
            .add_owner(&digest, OwnerKind::Pack, "pack_0")
            .unwrap();
        assert!(matches!(
            registry.add_owner(&digest, OwnerKind::UserPin, "overflow"),
            Err(MediaRegistryError::TooManyOwners)
        ));
        assert_eq!(
            registry.audit_registered_owners(&digest, 1024).unwrap(),
            1024
        );
        registry
            .remove_owner(&digest, OwnerKind::Pack, "pack_1")
            .unwrap();
        registry
            .add_owner(&digest, OwnerKind::UserPin, "replacement")
            .unwrap();
        assert_eq!(
            registry.audit_registered_owners(&digest, 1024).unwrap(),
            1024
        );
    }

    #[test]
    fn batch_owner_overflow_rolls_back_new_objects_and_notices() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let shared = registry
            .register_verified_bytes(b"shared figure", &notice("Alice"))
            .unwrap();
        for index in 0..1024 {
            registry
                .add_owner(&shared, OwnerKind::Pack, &format!("pack_{index}"))
                .unwrap();
        }
        let bob = notice("Bob");
        let assets = [
            (b"new figure".as_slice(), &bob),
            (b"shared figure".as_slice(), &bob),
        ];
        assert!(matches!(
            registry.register_verified_owned_batch(&assets, OwnerKind::Pack, "new_pack"),
            Err(MediaRegistryError::TooManyOwners)
        ));
        let new_digest = format!("{:x}", Sha256::digest(b"new figure"));
        assert_eq!(registry.notice_count(&new_digest).unwrap(), 0);
        assert_eq!(registry.notice_count(&shared).unwrap(), 1);
        assert!(registry
            .owned_media(OwnerKind::Pack, "new_pack")
            .unwrap()
            .is_empty());
        assert!(registry.unowned_digests().unwrap().is_empty());
        assert_eq!(
            registry.audit_registered_owners(&shared, 1024).unwrap(),
            1024
        );

        // Reinstalling the exact inventory for an existing owner is valid.
        let same = [(b"shared figure".as_slice(), &notice("Alice"))];
        assert_eq!(
            registry
                .register_verified_owned_batch(&same, OwnerKind::Pack, "pack_0")
                .unwrap(),
            vec![shared]
        );
    }

    #[test]
    fn single_registration_rejects_oversized_bytes_before_hashing_or_writing() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let oversized = vec![0u8; 64 * 1024 * 1024 + 1];
        assert!(matches!(
            registry.register_verified_bytes(&oversized, &notice("Alice")),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert!(registry.unowned_digests().unwrap().is_empty());
    }

    #[test]
    fn registry_root_binding_is_persistent_idempotent_and_rejects_other_root() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "wiki-registry-root-binding-{}-{stamp}",
            std::process::id()
        ));
        let first = base.join("media");
        let second = base.join("different");
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let db = base.join("owners.sqlite");
        let mut registry = MediaRegistry::open(&db).unwrap();
        assert!(matches!(
            registry.require_media_root_binding(&first),
            Err(MediaRegistryError::UnboundRoot)
        ));
        registry.bind_media_root(&first).unwrap();
        registry.bind_media_root(&first).unwrap();
        assert!(matches!(
            registry.bind_media_root(&second),
            Err(MediaRegistryError::RootMismatch)
        ));
        drop(registry);
        let reopened = MediaRegistry::open_existing(&db).unwrap();
        reopened.require_media_root_binding(&first).unwrap();
        assert!(matches!(
            reopened.require_media_root_binding(&second),
            Err(MediaRegistryError::RootMismatch)
        ));
        drop(reopened);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn existing_registry_open_refuses_missing_and_uninitialized_database() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-existing-registry-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let path = root.join("owners.sqlite");
        assert!(matches!(
            MediaRegistry::open_existing(&path),
            Err(MediaRegistryError::UnsafePath)
        ));
        assert!(!path.exists());
        fs::write(&path, b"").unwrap();
        assert!(matches!(
            MediaRegistry::open_existing(&path),
            Err(MediaRegistryError::MissingSchema)
        ));
        fs::remove_file(&path).unwrap();
        let mut registry = MediaRegistry::open(&path).unwrap();
        let digest = registry
            .register_verified_bytes(b"keep figure", &notice("Alice"))
            .unwrap();
        drop(registry);
        let reopened = MediaRegistry::open_existing(&path).unwrap();
        assert_eq!(reopened.registered_digest_size(&digest).unwrap(), Some(11));
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn owner_release_is_bounded_atomic_and_preserves_other_owners() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let mut digests = Vec::new();
        for bytes in [
            b"alpha".as_slice(),
            b"bravo".as_slice(),
            b"charlie".as_slice(),
        ] {
            let digest = registry
                .register_verified_bytes(bytes, &notice("A"))
                .unwrap();
            registry
                .add_owner(&digest, OwnerKind::Pack, "physics")
                .unwrap();
            digests.push(digest);
        }
        registry
            .add_owner(&digests[0], OwnerKind::Pack, "mathematics")
            .unwrap();
        registry
            .add_owner(&digests[1], OwnerKind::UserPin, "saved")
            .unwrap();

        assert!(matches!(
            registry.remove_all_for_owner_bounded(OwnerKind::Pack, "physics", 2),
            Err(MediaRegistryError::TooManyCandidates)
        ));
        assert_eq!(
            registry
                .owned_media(OwnerKind::Pack, "physics")
                .unwrap()
                .len(),
            3
        );
        assert!(registry.unowned_digests().unwrap().is_empty());

        for invalid_limit in [0, 100_001] {
            assert!(matches!(
                registry.remove_all_for_owner_bounded(OwnerKind::Pack, "physics", invalid_limit),
                Err(MediaRegistryError::InvalidInput)
            ));
        }
        assert!(matches!(
            registry.remove_all_for_owner(OwnerKind::Pack, "../outside"),
            Err(MediaRegistryError::InvalidInput)
        ));

        let mut released = registry
            .remove_all_for_owner_bounded(OwnerKind::Pack, "physics", 3)
            .unwrap();
        released.sort_unstable();
        digests.sort_unstable();
        assert_eq!(released, digests);
        assert!(registry
            .owned_media(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());
        assert_eq!(
            registry
                .owned_media(OwnerKind::Pack, "mathematics")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            registry
                .owned_media(OwnerKind::UserPin, "saved")
                .unwrap()
                .len(),
            1
        );
        assert_eq!(registry.unowned_digests().unwrap().len(), 1);
        assert!(registry
            .remove_all_for_owner(OwnerKind::Pack, "physics")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn invalid_owners_and_unregistered_objects_fail_closed() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        assert!(matches!(
            registry.register_verified_bytes(b"", &notice("A")),
            Err(MediaRegistryError::InvalidInput)
        ));
        let digest = registry
            .register_verified_bytes(b"payload", &notice("A"))
            .unwrap();
        assert!(matches!(
            registry.add_owner(&digest, OwnerKind::Cache, "../outside"),
            Err(MediaRegistryError::InvalidInput)
        ));
        assert!(matches!(
            registry.add_owner(&"0".repeat(64), OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::UnknownObject)
        ));
    }
    #[test]
    fn registry_rejects_inventory_conflict_before_writing_notices_or_owners() {
        let mut registry = MediaRegistry::in_memory().unwrap();
        let alice = notice("Alice");
        let bob = notice("Bob");
        let initial = [(b"diagram".as_slice(), &alice)];
        let first = registry
            .register_verified_owned_batch(&initial, OwnerKind::Pack, "physics")
            .unwrap();
        let conflicting = [(b"diagram".as_slice(), &bob), (b"plot".as_slice(), &bob)];
        assert!(matches!(
            registry.register_verified_owned_batch(&conflicting, OwnerKind::Pack, "physics"),
            Err(MediaRegistryError::ConflictingInventory)
        ));
        assert_eq!(
            registry.owned_media(OwnerKind::Pack, "physics").unwrap(),
            vec![(first[0].clone(), 7)]
        );
        assert_eq!(registry.notice_count(&first[0]).unwrap(), 1);
        let plot = format!("{:x}", Sha256::digest(b"plot"));
        assert_eq!(registry.notice_count(&plot).unwrap(), 0);
        assert!(registry.unowned_digests().unwrap().is_empty());

        // Repeating the same inventory may add a distinct valid attribution,
        // but never adds an extra digest to this owner's inventory.
        let same = [(b"diagram".as_slice(), &bob)];
        assert_eq!(
            registry
                .register_verified_owned_batch(&same, OwnerKind::Pack, "physics")
                .unwrap(),
            first
        );
        assert_eq!(registry.notice_count(&first[0]).unwrap(), 2);
    }
}
