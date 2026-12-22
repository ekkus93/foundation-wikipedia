//! REM-008: articles saved one at a time, kept in the library (ADR 0012 §4
//! as amended by the owner on 2026-12-18; design in
//! `docs/REM_008_SAVED_STORE_DESIGN_2026-12-18.md`).
//!
//! Records are rows of `saved` and `saved_images`; the bytes (record frames
//! and images) are files `saved-objects/<aa>/<sha256>`, one per distinct
//! content, listed in `saved_objects` and re-hashed on every read. Saves own
//! their bytes: no pack or image volume has to stay installed for a save to
//! read, and two saves listing the same image store it once.
//!
//! Files a save is writing are recorded `pending`, and files a removal
//! released are recorded `reclaim`, in `saved_files`, so a crash never
//! needs a directory scan to settle: opening deletes what that list names
//! and no row needs.
//!
//! Earlier versions kept each save in `<data>/saved/<project>.<page_id>/`
//! with images in the shared image directories. [`Library::migrate_saved`]
//! moves them in by rename, in bounded batches, committing each save's rows
//! before its files move; reading falls back to the old paths until a save's
//! files have moved, so every save stays readable at every step.

use super::*;
use crate::saved_articles::{
    self, stage_save, SaveReport, SavedArticle, SavedArticleError, StagedSave, MAX_SAVED_ARTICLES,
};

/// The saved store's file directory under the library root.
pub const SAVED_OBJECTS_DIR: &str = "saved-objects";
/// Old saves moved per migration transaction.
const MIGRATION_BATCH: usize = 64;
/// Staging directories of saves in progress, under `incoming/`.
pub(super) const SAVE_STAGING_PREFIX: &str = "save-";
const SAVED_SCHEMA: u32 = 1;

/// How a migration of old saves went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedMigration {
    /// Saves moved into the library.
    pub migrated: u64,
    /// Old saves that failed verification: left where they are, untouched,
    /// and still removable.
    pub damaged: Vec<ArticleKey>,
    /// Whether old saves are still waiting (the caller stopped it).
    pub remaining: bool,
}

/// The tables `create_schema` adds (schema 5).
pub(super) const SAVED_SCHEMA_SQL: &str = "
    CREATE TABLE IF NOT EXISTS saved (
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      revision_id INTEGER NOT NULL,
      title TEXT NOT NULL,
      saved_at INTEGER NOT NULL,
      record_sha256 BLOB NOT NULL,
      record_bytes INTEGER NOT NULL,
      PRIMARY KEY (project, page_id)
    );
    CREATE INDEX IF NOT EXISTS saved_by_record ON saved(record_sha256);
    -- Bytes the saves own, stored once; a NULL mime is a record frame.
    CREATE TABLE IF NOT EXISTS saved_objects (
      sha256 BLOB PRIMARY KEY,
      mime TEXT,
      bytes INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS saved_images (
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      sha256 BLOB NOT NULL,
      PRIMARY KEY (project, page_id, sha256),
      FOREIGN KEY (project, page_id) REFERENCES saved(project, page_id)
        ON DELETE CASCADE
    );
    CREATE INDEX IF NOT EXISTS saved_images_by_sha ON saved_images(sha256);
    -- Files written but not yet listed, or released but not yet deleted.
    CREATE TABLE IF NOT EXISTS saved_files (
      sha256 BLOB PRIMARY KEY,
      state TEXT NOT NULL CHECK (state IN ('pending','reclaim'))
    );";

fn hex32(raw: &[u8]) -> String {
    hex(raw)
}

fn sha_of(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// An object a save lists: its digest, MIME type (`None` for the frame)
/// and size.
struct Object {
    sha256: [u8; 32],
    mime: Option<String>,
    bytes: u64,
}

impl From<SavedArticleError> for LibraryError {
    fn from(error: SavedArticleError) -> Self {
        match error {
            SavedArticleError::Io(error) => Self::Io(error),
            other => Self::Saved(other),
        }
    }
}

impl Library {
    fn object_path(&self, sha256: &[u8; 32]) -> PathBuf {
        let name = hex32(sha256);
        self.root
            .join(SAVED_OBJECTS_DIR)
            .join(&name[..2])
            .join(name)
    }

    /// Tell the library where the data directory of earlier versions keeps
    /// old saves (`<data>/saved`, `<data>/shared-images`), for
    /// [`Self::migrate_saved`] and for reading a save whose files have not
    /// moved yet.
    pub fn use_old_saves(&self, data_root: &Path) {
        *lock(&self.old_saves) = Some(data_root.to_path_buf());
    }

    fn old_saves_root(&self) -> Option<PathBuf> {
        lock(&self.old_saves).clone()
    }

    /// Whether old-layout saves are still waiting to be moved in (or were
    /// left because they failed verification).
    pub fn old_saves_remain(&self) -> Result<bool, LibraryError> {
        let Some(root) = self.old_saves_root() else {
            return Ok(false);
        };
        Ok(!saved_articles::old_saves(&root, 1)?.is_empty())
    }

    /// Read one saved object, re-hashed: its file, or else (a save whose
    /// rows are committed but whose files a crash stopped moving) the old
    /// location it is moving from.
    fn read_object(
        &self,
        sha256: &[u8; 32],
        bytes: u64,
        old: impl FnOnce() -> Vec<PathBuf>,
    ) -> Result<Vec<u8>, LibraryError> {
        let limit = MAX_FRAME_BYTES.max(MAX_PACK_IMAGE_BYTES);
        if bytes > limit {
            return Err(LibraryError::Corrupt("oversized saved object".into()));
        }
        let check = |found: Vec<u8>| {
            if found.len() as u64 == bytes && sha_of(&found) == *sha256 {
                Ok(found)
            } else {
                Err(LibraryError::Corrupt(format!(
                    "saved object {}",
                    hex32(sha256)
                )))
            }
        };
        match fs::read(self.object_path(sha256)) {
            Ok(found) => return check(found),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        for path in old() {
            match fs::read(&path) {
                Ok(found) => return check(found),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(LibraryError::Corrupt(format!(
            "saved object {} is missing",
            hex32(sha256)
        )))
    }

    /// Where an image of a save that has not finished moving may still be.
    fn old_image_paths(&self, sha256: &[u8; 32]) -> Vec<PathBuf> {
        let Some(root) = self.old_saves_root() else {
            return Vec::new();
        };
        let name = hex32(sha256);
        let mut paths = vec![
            crate::shared_media::shared_media_dir(&root)
                .join(&name[..2])
                .join(&name),
            crate::shared_media::legacy_media_dir(&root).join(&name),
        ];
        let keys: Vec<(String, i64)> = lock(&self.conn)
            .prepare("SELECT project, page_id FROM saved_images WHERE sha256=?1")
            .and_then(|mut stmt| {
                stmt.query_map(params![sha256.to_vec()], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?
                .collect()
            })
            .unwrap_or_default();
        for (project, page) in keys {
            let key = ArticleKey {
                project,
                page_id: page as u64,
            };
            if let Ok(Some(path)) = saved_articles::saved_image_path(&root, &key, &name) {
                paths.push(path);
            }
        }
        paths
    }

    /// A saved image by digest, re-hashed; `None` if no save lists it.
    pub(super) fn saved_image(
        &self,
        sha256: &[u8; 32],
    ) -> Result<Option<(String, Vec<u8>)>, LibraryError> {
        let found: Option<(String, i64)> = lock(&self.conn)
            .query_row(
                "SELECT mime, bytes FROM saved_objects WHERE sha256=?1 AND mime IS NOT NULL",
                params![sha256.to_vec()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((mime, bytes)) = found else {
            return Ok(None);
        };
        let bytes = self.read_object(sha256, bytes as u64, || self.old_image_paths(sha256))?;
        Ok(Some((mime, bytes)))
    }

    fn saved_row(
        conn: &Connection,
        key: &ArticleKey,
    ) -> Result<Option<SavedArticle>, LibraryError> {
        Ok(conn
            .query_row(
                "SELECT s.project, s.page_id, s.revision_id, s.title, s.saved_at,
                        s.record_sha256, s.record_bytes,
                        COUNT(i.sha256), COALESCE(SUM(o.bytes), 0)
                 FROM saved s
                 LEFT JOIN saved_images i ON i.project=s.project AND i.page_id=s.page_id
                 LEFT JOIN saved_objects o ON o.sha256=i.sha256
                 WHERE s.project=?1 AND s.page_id=?2
                 GROUP BY s.project, s.page_id",
                params![key.project, as_i64(key.page_id)?],
                saved_from_row,
            )
            .optional()?)
    }

    /// What is saved for `key`, without reading the article; `None` if it
    /// is not saved in the library.
    pub fn saved_article(&self, key: &ArticleKey) -> Result<Option<SavedArticle>, LibraryError> {
        Self::saved_row(&lock(&self.conn), key)
    }

    /// Every article saved in the library, by project and page ID.
    pub fn saved_articles(&self) -> Result<Vec<SavedArticle>, LibraryError> {
        let conn = lock(&self.conn);
        let mut stmt = conn.prepare(
            "SELECT s.project, s.page_id, s.revision_id, s.title, s.saved_at,
                    s.record_sha256, s.record_bytes,
                    COUNT(i.sha256), COALESCE(SUM(o.bytes), 0)
             FROM saved s
             LEFT JOIN saved_images i ON i.project=s.project AND i.page_id=s.page_id
             LEFT JOIN saved_objects o ON o.sha256=i.sha256
             GROUP BY s.project, s.page_id
             ORDER BY s.project, s.page_id
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![(MAX_SAVED_ARTICLES + 1) as i64], saved_from_row)?;
        let listed: Vec<SavedArticle> = rows.collect::<Result<_, _>>()?;
        if listed.len() > MAX_SAVED_ARTICLES {
            return Err(LibraryError::Saved(SavedArticleError::TooMany));
        }
        Ok(listed)
    }

    /// Saved articles whose title contains every word of `words`
    /// (lowercase), at most `limit`.
    pub fn saved_titles_matching(
        &self,
        words: &[String],
        limit: usize,
    ) -> Result<Vec<SavedArticle>, LibraryError> {
        if words.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        // Only the titles are scanned (Unicode-aware matching stays in Rust);
        // the sizes are joined in for the matches alone (REM-017).
        let matches: Vec<ArticleKey> = {
            let conn = lock(&self.conn);
            let mut stmt = conn
                .prepare("SELECT project, page_id, title FROM saved ORDER BY project, page_id")?;
            let mut rows = stmt.query([])?;
            let mut matches = Vec::new();
            while let Some(row) = rows.next()? {
                if matches.len() == limit {
                    break;
                }
                let title: String = row.get(2)?;
                let title = title.to_lowercase();
                if words.iter().all(|word| title.contains(word.as_str())) {
                    matches.push(ArticleKey {
                        project: row.get(0)?,
                        page_id: row.get::<_, i64>(1)? as u64,
                    });
                }
            }
            matches
        };
        let conn = lock(&self.conn);
        let mut found = Vec::with_capacity(matches.len());
        for key in &matches {
            found.extend(Self::saved_row(&conn, key)?);
        }
        Ok(found)
    }

    /// The saved copy of `key`, re-hashed and identity-checked; `None` if it
    /// is not saved in the library.
    pub fn open_saved_article(&self, key: &ArticleKey) -> Result<Option<Article>, LibraryError> {
        let Some(saved) = self.saved_article(key)? else {
            return Ok(None);
        };
        let damaged = || LibraryError::Saved(SavedArticleError::Damaged);
        let sha = decode_sha(&saved.record_sha256).ok_or_else(damaged)?;
        let frame = self.read_object(&sha, saved.record_bytes, || {
            self.old_saves_root()
                .and_then(|root| saved_articles::saved_record_path(&root, key).ok())
                .into_iter()
                .collect()
        })?;
        let decoded = decode_record_at(&frame, 0).map_err(|_| damaged())?;
        match decoded.record {
            PageRecord::Article(article)
                if article.key == *key && article.revision.revision_id == saved.revision_id =>
            {
                Ok(Some(*article))
            }
            _ => Err(damaged()),
        }
    }

    /// Save the installed copy of `key` from its pack, with no connection.
    /// `None` if no installed pack holds the page.
    pub fn save_pack_article(
        &self,
        _key: &ArticleKey,
        _saved_at: u64,
    ) -> Result<Option<SaveReport>, LibraryError> {
        Err(LibraryError::NotInstalled)
    }

    /// Save `article` with the images it lists, read from
    /// `image_dir/<sha256>` and checked like a pack's. An earlier save of
    /// the same page is replaced in the same transaction that lists the new
    /// one. `saved_at` is seconds since the Unix epoch.
    pub fn save_article(
        &self,
        article: &Article,
        image_dir: &Path,
        saved_at: u64,
    ) -> Result<SaveReport, LibraryError> {
        let _writer = lock(&self.writer);
        let staged = self.root.join(INCOMING_DIR).join(format!(
            "{SAVE_STAGING_PREFIX}{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir(&staged)?;
        let result = self.save_staged(&staged, article, image_dir, saved_at);
        let _ = fs::remove_dir_all(&staged);
        if result.is_err() {
            // Delete what this save wrote but never listed.
            let _ = self.settle_saved_files();
        }
        result
    }

    fn save_staged(
        &self,
        staged: &Path,
        article: &Article,
        image_dir: &Path,
        saved_at: u64,
    ) -> Result<SaveReport, LibraryError> {
        let StagedSave {
            frame,
            mut description,
            images,
            ..
        } = stage_save(staged, article, image_dir, saved_at)?;
        description.schema = SAVED_SCHEMA;
        let key = article.key.clone();
        let mut objects = vec![(
            Object {
                sha256: sha_of(&frame),
                mime: None,
                bytes: frame.len() as u64,
            },
            staged.join("article.rec"),
        )];
        for image in &images {
            let raw = decode_sha(&image.sha256)
                .ok_or(LibraryError::Saved(SavedArticleError::InvalidArticle))?;
            objects.push((
                Object {
                    sha256: raw,
                    mime: Some(image.mime.clone()),
                    bytes: image.bytes,
                },
                staged.join(crate::pack_media::media_object_path(&image.sha256)),
            ));
        }
        // Which are stored already (another save lists the same bytes).
        let mut fresh = Vec::new();
        let mut shared_image_bytes = 0u64;
        {
            let conn = lock(&self.conn);
            for (object, path) in &objects {
                let known: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM saved_objects WHERE sha256=?1)",
                    params![object.sha256.to_vec()],
                    |row| row.get(0),
                )?;
                if known {
                    if object.mime.is_some() {
                        shared_image_bytes += object.bytes;
                    }
                } else if !fresh
                    .iter()
                    .any(|(o, _): &(&Object, &PathBuf)| o.sha256 == object.sha256)
                {
                    fresh.push((object, path));
                }
            }
        }
        if !fresh.is_empty() {
            let mut conn = lock(&self.conn);
            let tx = conn.transaction()?;
            for (object, _) in &fresh {
                tx.execute(
                    "INSERT OR REPLACE INTO saved_files (sha256, state) VALUES (?1, 'pending')",
                    params![object.sha256.to_vec()],
                )?;
            }
            super::commit(tx)?;
        }
        let mut dirs = BTreeSet::new();
        for (object, path) in &fresh {
            let target = self.object_path(&object.sha256);
            let parent = target
                .parent()
                .expect("object path has a parent")
                .to_path_buf();
            private_dir(&parent)?;
            super::rename(path, &target)?;
            dirs.insert(parent);
        }
        for dir in &dirs {
            super::sync_dir(dir)?;
        }
        if !dirs.is_empty() {
            super::sync_dir(&self.root.join(SAVED_OBJECTS_DIR))?;
        }

        let replaced_revision;
        {
            let mut conn = lock(&self.conn);
            let tx = conn.transaction()?;
            let earlier = Self::saved_row(&tx, &key)?;
            replaced_revision = earlier.as_ref().map(|saved| saved.revision_id);
            let released = Self::delete_save(&tx, &key)?;
            for (object, _) in &objects {
                tx.execute(
                    "INSERT OR IGNORE INTO saved_objects (sha256, mime, bytes) VALUES (?1, ?2, ?3)",
                    params![object.sha256.to_vec(), object.mime, as_i64(object.bytes)?],
                )?;
            }
            Self::insert_save(&tx, &description, &objects[0].0.sha256)?;
            for (object, _) in &objects[1..] {
                tx.execute(
                    "INSERT OR IGNORE INTO saved_images (project, page_id, sha256) VALUES (?1, ?2, ?3)",
                    params![key.project, as_i64(key.page_id)?, object.sha256.to_vec()],
                )?;
            }
            Self::release_unowned(&tx, released)?;
            for (object, _) in &fresh {
                tx.execute(
                    "DELETE FROM saved_files WHERE sha256=?1 AND state='pending'",
                    params![object.sha256.to_vec()],
                )?;
            }
            super::commit(tx)?;
        }
        self.settle_saved_files()?;
        Ok(SaveReport {
            saved: description,
            shared_image_bytes,
            replaced_revision,
            missing_images: 0,
        })
    }

    fn insert_save(
        tx: &Connection,
        saved: &SavedArticle,
        record_sha256: &[u8; 32],
    ) -> Result<(), LibraryError> {
        tx.execute(
            "INSERT INTO saved (project, page_id, revision_id, title, saved_at,
                                record_sha256, record_bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                saved.project,
                as_i64(saved.page_id)?,
                as_i64(saved.revision_id)?,
                saved.title,
                as_i64(saved.saved_at)?,
                record_sha256.to_vec(),
                as_i64(saved.record_bytes)?,
            ],
        )?;
        Ok(())
    }

    /// Delete `key`'s save rows; returns the digests it listed (candidates
    /// for release once the transaction's other rows are in).
    fn delete_save(tx: &Connection, key: &ArticleKey) -> Result<Vec<Vec<u8>>, LibraryError> {
        let page = as_i64(key.page_id)?;
        let mut listed: Vec<Vec<u8>> = {
            let mut stmt =
                tx.prepare("SELECT sha256 FROM saved_images WHERE project=?1 AND page_id=?2")?;
            let rows = stmt.query_map(params![key.project, page], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let record: Option<Vec<u8>> = tx
            .query_row(
                "SELECT record_sha256 FROM saved WHERE project=?1 AND page_id=?2",
                params![key.project, page],
                |row| row.get(0),
            )
            .optional()?;
        listed.extend(record);
        tx.execute(
            "DELETE FROM saved WHERE project=?1 AND page_id=?2",
            params![key.project, page],
        )?;
        Ok(listed)
    }

    /// Of `candidates`, unlist those no save references any more and mark
    /// their files for deletion after the commit.
    fn release_unowned(tx: &Connection, candidates: Vec<Vec<u8>>) -> Result<(), LibraryError> {
        for sha256 in candidates {
            let used: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM saved WHERE record_sha256=?1)
                     OR EXISTS(SELECT 1 FROM saved_images WHERE sha256=?1)",
                params![sha256],
                |row| row.get(0),
            )?;
            if !used {
                tx.execute("DELETE FROM saved_objects WHERE sha256=?1", params![sha256])?;
                tx.execute(
                    "INSERT OR REPLACE INTO saved_files (sha256, state) VALUES (?1, 'reclaim')",
                    params![sha256],
                )?;
            }
        }
        Ok(())
    }

    /// Remove a saved article; images and frames no other save lists are
    /// deleted. Returns whether it was saved in the library.
    pub fn remove_saved_article(&self, key: &ArticleKey) -> Result<bool, LibraryError> {
        let _writer = lock(&self.writer);
        {
            let mut conn = lock(&self.conn);
            let tx = conn.transaction()?;
            if Self::saved_row(&tx, key)?.is_none() {
                return Ok(false);
            }
            let released = Self::delete_save(&tx, key)?;
            Self::release_unowned(&tx, released)?;
            super::commit(tx)?;
        }
        self.settle_saved_files()?;
        Ok(true)
    }

    /// Finish what `saved_files` lists: a pending file no row lists is
    /// deleted, a released file nothing lists again is deleted. The caller
    /// holds the writer lock (or is opening).
    pub(super) fn settle_saved_files(&self) -> Result<(), LibraryError> {
        let unsettled: Vec<(Vec<u8>, bool)> = {
            let conn = lock(&self.conn);
            let mut stmt = conn.prepare(
                "SELECT f.sha256, EXISTS(SELECT 1 FROM saved_objects o WHERE o.sha256=f.sha256)
                 FROM saved_files f",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        for (sha256, listed) in unsettled {
            if !listed {
                if let Ok(raw) = <[u8; 32]>::try_from(sha256.as_slice()) {
                    match super::remove_file(&self.object_path(&raw)) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }
            }
            lock(&self.conn).execute("DELETE FROM saved_files WHERE sha256=?1", params![sha256])?;
        }
        Ok(())
    }

    /// Move old-layout saves (see [`Self::use_old_saves`]) into the library,
    /// at most [`MIGRATION_BATCH`] per transaction, until none is left or
    /// `cancelled` says stop (checked between batches). Each save's rows
    /// are committed before its files move; a save whose frame or images do
    /// not verify is left where it was. `progress` gets the count moved so
    /// far. Restartable: a rerun after any interruption finishes the moves.
    pub fn migrate_saved(
        &self,
        cancelled: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<SavedMigration, LibraryError> {
        let mut outcome = SavedMigration::default();
        let Some(old) = self.old_saves_root() else {
            return Ok(outcome);
        };
        loop {
            if cancelled() {
                outcome.remaining = !saved_articles::old_saves(&old, outcome.damaged.len() + 1)?
                    .iter()
                    .all(|key| outcome.damaged.contains(key));
                return Ok(outcome);
            }
            let batch: Vec<ArticleKey> =
                saved_articles::old_saves(&old, outcome.damaged.len() + MIGRATION_BATCH)?
                    .into_iter()
                    .filter(|key| !outcome.damaged.contains(key))
                    .take(MIGRATION_BATCH)
                    .collect();
            if batch.is_empty() {
                return Ok(outcome);
            }
            let _writer = lock(&self.writer);
            let mut plans = Vec::new();
            for key in batch {
                match self.plan_old_save(&old, &key)? {
                    Some(plan) => plans.push(plan),
                    None => outcome.damaged.push(key),
                }
            }
            {
                let mut conn = lock(&self.conn);
                let tx = conn.transaction()?;
                for plan in &plans {
                    if !plan.insert {
                        continue;
                    }
                    let released = Self::delete_save(&tx, &plan.saved.key())?;
                    for (object, _) in &plan.objects {
                        tx.execute(
                            "INSERT OR IGNORE INTO saved_objects (sha256, mime, bytes)
                             VALUES (?1, ?2, ?3)",
                            params![object.sha256.to_vec(), object.mime, as_i64(object.bytes)?],
                        )?;
                    }
                    Self::insert_save(&tx, &plan.saved, &plan.objects[0].0.sha256)?;
                    for (object, _) in &plan.objects[1..] {
                        tx.execute(
                            "INSERT OR IGNORE INTO saved_images (project, page_id, sha256)
                             VALUES (?1, ?2, ?3)",
                            params![
                                plan.saved.project,
                                as_i64(plan.saved.page_id)?,
                                object.sha256.to_vec()
                            ],
                        )?;
                    }
                    Self::release_unowned(&tx, released)?;
                }
                super::commit(tx)?;
            }
            // The rows are durable: move the files (renames on the same file
            // system), then drop each old folder.
            let mut dirs = BTreeSet::new();
            for plan in &plans {
                for (object, old_path) in &plan.objects {
                    let Some(old_path) = old_path else { continue };
                    let target = self.object_path(&object.sha256);
                    if fs::symlink_metadata(&target).is_ok() {
                        // Stored already; an unmoved save reads it through
                        // the library first.
                        remove_if_present(old_path)?;
                    } else {
                        let parent = target
                            .parent()
                            .expect("object path has a parent")
                            .to_path_buf();
                        private_dir(&parent)?;
                        super::rename(old_path, &target)?;
                        dirs.insert(parent);
                    }
                }
            }
            for dir in &dirs {
                super::sync_dir(dir)?;
            }
            if !dirs.is_empty() {
                super::sync_dir(&self.root.join(SAVED_OBJECTS_DIR))?;
            }
            for plan in &plans {
                crate::fault::hit(crate::fault::Op::Remove)?;
                fs::remove_dir_all(saved_articles::saved_article_dir(&old, &plan.saved.key())?)?;
                outcome.migrated += 1;
            }
            super::sync_dir(&old.join(saved_articles::SAVED_DIR))?;
            self.settle_saved_files()?;
            progress(outcome.migrated);
        }
    }

    /// Check one old save and say what moving it takes; `None` if it does
    /// not verify. The frame is re-hashed and identity-checked; each image
    /// must be present at its old place or already moved, with the size its
    /// index records (every read re-hashes it, as before; nothing is
    /// deleted that is not stored).
    fn plan_old_save(&self, old: &Path, key: &ArticleKey) -> Result<Option<OldSave>, LibraryError> {
        let existing = self.saved_article(key)?;
        // The old writer publishes a folder whole, `saved.json` in it, so
        // one without it is being deleted: the migration was killed after
        // this save's rows were committed.
        if let Some(existing) = &existing {
            if is_missing(&saved_articles::saved_description_path(old, key)?)? {
                return self.resume_old_save(old, existing.clone());
            }
        }
        let Ok(Some(saved)) = saved_articles::saved_article(old, key) else {
            return Ok(None);
        };
        if let Some(existing) = existing {
            // The same record means a move a crash interrupted: finish it
            // from the committed rows, not from the folder, whose image
            // index may be gone. A different one saved since makes the old
            // folder stale.
            if existing.record_sha256 == saved.record_sha256 {
                return self.resume_old_save(old, existing);
            }
            if existing.saved_at >= saved.saved_at {
                return Ok(Some(OldSave {
                    saved,
                    objects: Vec::new(),
                    insert: false,
                }));
            }
        }
        let Ok(images) = saved_articles::saved_image_index(old, key) else {
            return Ok(None);
        };
        let Some(record_sha) = decode_sha(&saved.record_sha256) else {
            return Ok(None);
        };
        let frame_path = saved_articles::saved_record_path(old, key)?;
        let (frame, frame_old) = match fs::read(&frame_path) {
            Ok(frame) => (frame, Some(frame_path)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                match fs::read(self.object_path(&record_sha)) {
                    Ok(frame) => (frame, None),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        };
        if frame.len() as u64 != saved.record_bytes || sha_of(&frame) != record_sha {
            return Ok(None);
        }
        match decode_record_at(&frame, 0) {
            Ok(decoded) => match decoded.record {
                PageRecord::Article(article)
                    if article.key == *key && article.revision.revision_id == saved.revision_id => {
                }
                _ => return Ok(None),
            },
            Err(_) => return Ok(None),
        }
        let mut objects = vec![(
            Object {
                sha256: record_sha,
                mime: None,
                bytes: saved.record_bytes,
            },
            frame_old,
        )];
        for image in images {
            let Some(raw) = decode_sha(&image.sha256) else {
                return Ok(None);
            };
            let old_path = saved_articles::saved_image_path(old, key, &image.sha256)?
                .filter(|path| fs::symlink_metadata(path).is_ok());
            let at = old_path.clone().unwrap_or_else(|| self.object_path(&raw));
            match fs::symlink_metadata(&at) {
                Ok(meta) if meta.is_file() && meta.len() == image.bytes => {}
                Ok(_) => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            }
            objects.push((
                Object {
                    sha256: raw,
                    mime: Some(image.mime),
                    bytes: image.bytes,
                },
                old_path,
            ));
        }
        Ok(Some(OldSave {
            saved,
            objects,
            insert: true,
        }))
    }

    /// Finish moving a save whose rows are committed: each object it lists
    /// that is still at an old place moves; `None` if one is at neither.
    fn resume_old_save(
        &self,
        old: &Path,
        saved: SavedArticle,
    ) -> Result<Option<OldSave>, LibraryError> {
        let key = saved.key();
        let listed: Vec<(Vec<u8>, Option<String>, i64)> = {
            let conn = lock(&self.conn);
            let mut stmt = conn.prepare(
                "SELECT o.sha256, o.mime, o.bytes FROM saved_objects o
                 WHERE o.sha256 IN
                   (SELECT record_sha256 FROM saved WHERE project=?1 AND page_id=?2
                    UNION SELECT sha256 FROM saved_images WHERE project=?1 AND page_id=?2)",
            )?;
            let rows = stmt.query_map(params![key.project, as_i64(key.page_id)?], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let mut objects = Vec::new();
        for (sha256, mime, bytes) in listed {
            let Ok(sha256) = <[u8; 32]>::try_from(sha256.as_slice()) else {
                return Ok(None);
            };
            let paths = if mime.is_none() {
                vec![saved_articles::saved_record_path(old, &key)?]
            } else {
                self.old_image_paths(&sha256)
            };
            let old_path = paths
                .into_iter()
                .find(|path| fs::symlink_metadata(path).is_ok());
            if old_path.is_none() && is_missing(&self.object_path(&sha256))? {
                return Ok(None);
            }
            objects.push((
                Object {
                    sha256,
                    mime,
                    bytes: bytes as u64,
                },
                old_path,
            ));
        }
        Ok(Some(OldSave {
            saved,
            objects,
            insert: false,
        }))
    }
}

/// What moving one old save takes: its rows, and each object with the old
/// path it moves from (`None`: moved already).
struct OldSave {
    saved: SavedArticle,
    objects: Vec<(Object, Option<PathBuf>)>,
    /// Whether its rows are still to be written. If not and it has no
    /// objects, a newer save of the same page is in the library and only
    /// the old folder goes.
    insert: bool,
}

fn saved_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavedArticle> {
    let sha: Vec<u8> = row.get(5)?;
    Ok(SavedArticle {
        schema: SAVED_SCHEMA,
        project: row.get(0)?,
        page_id: row.get::<_, i64>(1)? as u64,
        revision_id: row.get::<_, i64>(2)? as u64,
        title: row.get(3)?,
        saved_at: row.get::<_, i64>(4)? as u64,
        record_sha256: hex32(&sha),
        record_bytes: row.get::<_, i64>(6)? as u64,
        images: row.get::<_, i64>(7)? as u64,
        image_bytes: row.get::<_, i64>(8)? as u64,
    })
}

fn is_missing(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    match crate::pack_install::create_private_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if fs::symlink_metadata(path)?.file_type().is_dir() {
        Ok(())
    } else {
        Err(io::Error::other("not a directory"))
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match super::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
