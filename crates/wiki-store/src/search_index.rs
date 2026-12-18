//! Derived, rebuildable offline full-text search over canonical articles.
//! Source authority and complete pack membership are verified elsewhere.

use crate::catalog::{CatalogError, SnapshotCatalog};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use wiki_model::{Article, ArticleKey, Block, BlockContent, ModelError, PageRecord, Section};
use wiki_pack_format::filesystem::safe_ancestor_dir;
use wiki_pack_format::filesystem::sync_path;

static NEXT_REBUILD_TEMP: AtomicU64 = AtomicU64::new(0);

// SQLite normalizes CREATE VIRTUAL TABLE IF NOT EXISTS to this stored DDL.
// Exact schema identity is required for canonical FTS5 search semantics.
const CANONICAL_FTS_DDL: &str = "CREATE VIRTUAL TABLE offline_article_fts USING fts5(
                project UNINDEXED, page_id UNINDEXED, revision_id UNINDEXED,
                title, body, tokenize='unicode61')";

const MAX_ARTICLES: usize = 100_000;
const MAX_REDIRECTS: usize = 500_000;
const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
const MAX_QUERY_BYTES: usize = 8192;

#[derive(Debug)]
pub enum SearchError {
    Sql(rusqlite::Error),
    Io(io::Error),
    UnsafePath,
    Model(ModelError),
    Catalog(CatalogError),
    Duplicate(ArticleKey),
    TooManyArticles,
    TooManyRedirects,
    TooMuchText(ArticleKey),
    InvalidIdentity,
    StaleIndex,
}
impl From<io::Error> for SearchError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<CatalogError> for SearchError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}
impl From<rusqlite::Error> for SearchError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub key: ArticleKey,
    pub revision_id: u64,
    pub title: String,
}

pub struct OfflineSearchIndex {
    conn: Connection,
}

fn append_blocks(blocks: &[Block], text: &mut String) {
    for block in blocks {
        match &block.content {
            BlockContent::Paragraph(s) | BlockContent::Quote(s) => {
                text.push_str(s);
                text.push(' ');
            }
            BlockContent::List(items) => {
                for s in items {
                    text.push_str(s);
                    text.push(' ');
                }
            }
            BlockContent::Table(rows) => {
                for s in rows.iter().flatten() {
                    text.push_str(s);
                    text.push(' ');
                }
            }
            BlockContent::Math { source, .. } => {
                text.push_str(source);
                text.push(' ');
            }
            BlockContent::Infobox(fields) => {
                for (key, value) in fields {
                    text.push_str(key);
                    text.push(' ');
                    text.push_str(value);
                    text.push(' ');
                }
            }
            BlockContent::Footnote(note) => {
                text.push_str(&note.text);
                text.push(' ');
            }
            BlockContent::HtmlFallback(_) | BlockContent::Media { .. } => {}
        }
    }
}

fn append_sections(sections: &[Section], text: &mut String) {
    for section in sections {
        text.push_str(&section.heading);
        text.push(' ');
        append_blocks(&section.blocks, text);
        append_sections(&section.subsections, text);
    }
}

/// QA-003: Chinese and Japanese are written without spaces between words,
/// and Korean attaches particles to words, so `unicode61` would index a
/// whole run of such text as one token and a word inside it could never be
/// found. Each of these characters is made a token of its own, the same
/// way when indexing and when querying; a query word written in them is
/// then matched as a phrase of consecutive characters.
fn segmented_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x3040..=0x30FF // Hiragana, Katakana
            | 0x31F0..=0x31FF // Katakana phonetic extensions
            | 0x3400..=0x4DBF // CJK unified ideographs extension A
            | 0x4E00..=0x9FFF // CJK unified ideographs
            | 0xAC00..=0xD7AF // Hangul syllables
            | 0xF900..=0xFAFF // CJK compatibility ideographs
            | 0xFF66..=0xFF9F // Halfwidth Katakana
            | 0x20000..=0x3134F // CJK extensions B to G and supplements
    )
}

/// `text` with a space on each side of every [`segmented_char`]; text
/// without one is returned unchanged.
pub(crate) fn segment_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.chars().any(segmented_char) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + text.len() / 2);
    for c in text.chars() {
        if segmented_char(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Which of a query's words an article must contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermMatch {
    /// Every word: the first try of a search.
    All,
    /// Any word: when no article has them all.
    Any,
}

fn query_expression(query: &str) -> Option<String> {
    query_expression_matching(query, TermMatch::Any)
}

pub(crate) fn query_expression_matching(query: &str, terms: TermMatch) -> Option<String> {
    let phrases = query_phrases(query)?;
    Some(join_phrases(&phrases, terms))
}

/// A query's distinct words, lowercased, each as the words FTS5 matches
/// (a term in segmented script becomes a phrase of its characters); `None`
/// if it has none.
pub(crate) fn query_phrases(query: &str) -> Option<Vec<Vec<String>>> {
    if query.len() > MAX_QUERY_BYTES {
        return None;
    }
    let tokens: BTreeSet<_> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .take(32)
        .map(str::to_lowercase)
        .collect();
    if tokens.is_empty() {
        return None;
    }
    Some(
        tokens
            .iter()
            .map(|term| {
                segment_text(term)
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            })
            .collect(),
    )
}

/// An FTS5 expression for `phrases`, requiring every one or any one.
pub(crate) fn join_phrases(phrases: &[Vec<String>], terms: TermMatch) -> String {
    phrases
        .iter()
        .map(|words| format!("\"{}\"", words.join(" ")))
        .collect::<Vec<_>>()
        .join(match terms {
            TermMatch::All => " AND ",
            TermMatch::Any => " OR ",
        })
}

// Keep the audited body prefix byte-identical to the canonical text used
// when indexing. Redirect titles, if present, are appended after this prefix.
pub(crate) fn canonical_search_text(article: &Article) -> Result<String, SearchError> {
    let mut text = String::new();
    append_blocks(&article.lead, &mut text);
    append_sections(&article.sections, &mut text);
    // Searchable title variants are canonical article metadata, not separate
    // redirect records. Preserve one exact revision identity per result.
    text.push_str(&article.display_title);
    text.push(' ');
    for alias in &article.aliases {
        text.push_str(alias);
        text.push(' ');
    }
    let text = segment_text(&text).into_owned();
    if text.len().saturating_add(article.title.len()) > MAX_TEXT_BYTES {
        return Err(SearchError::TooMuchText(article.key.clone()));
    }
    Ok(text)
}

fn index_article(
    tx: &Transaction<'_>,
    seen: &mut BTreeSet<(String, u64)>,
    position: usize,
    article: Article,
) -> Result<(), SearchError> {
    if position >= MAX_ARTICLES {
        return Err(SearchError::TooManyArticles);
    }
    article.validate().map_err(SearchError::Model)?;
    if !seen.insert((article.key.project.clone(), article.key.page_id)) {
        return Err(SearchError::Duplicate(article.key.clone()));
    }
    let text = canonical_search_text(&article)?;
    let page = i64::try_from(article.key.page_id).map_err(|_| SearchError::InvalidIdentity)?;
    let revision =
        i64::try_from(article.revision.revision_id).map_err(|_| SearchError::InvalidIdentity)?;
    tx.execute(
        "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
         VALUES (?1,?2,?3,?4,?5)",
        params![article.key.project, page, revision, article.title, text],
    )?;
    Ok(())
}

fn validate_index_path(path: &Path) -> Result<(), SearchError> {
    // This is a derived private database, never an arbitrary caller-supplied
    // SQLite pathname. Validate every ancestor, not only the direct parent.
    // The directory must be exclusively controlled by the caller throughout
    // opening/replacement; this cannot protect against concurrent renames.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    for ancestor in parent.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        let meta = fs::symlink_metadata(ancestor)?;
        if !safe_ancestor_dir(ancestor, &meta) {
            return Err(SearchError::UnsafePath);
        }
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() => {
            Err(SearchError::UnsafePath)
        }
        Ok(meta) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                // Never read/write a multiply-linked database or accept an
                // existing DB accessible to other local users.
                if meta.nlink() != 1
                    || wiki_pack_format::filesystem::shared_with_others(meta.mode(), path)
                {
                    return Err(SearchError::UnsafePath);
                }
            }
            Ok(())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(SearchError::Io(error)),
    }
}

/// Every schema object, in a stable order; never an unbounded list (the
/// real index has the FTS table and five shadow tables).
fn schema_of(conn: &Connection) -> Result<Vec<SchemaObject>, SearchError> {
    let mut stmt =
        conn.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    let mut objects = Vec::new();
    for row in rows.take(64) {
        objects.push(row?);
    }
    Ok(objects)
}

type SchemaObject = (String, String, String, Option<String>);

/// Most bytes of a read-only index mapped into memory.
const READ_ONLY_MMAP_BYTES: u64 = 256 * 1024 * 1024;

impl OfflineSearchIndex {
    /// Read a published FTS database without creating or migrating the index.
    pub fn open_read_only(path: &Path) -> Result<Self, SearchError> {
        validate_index_path(path)?;
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // SEC-001: a pack's index is untrusted input, like its catalog. No
        // schema-defined function may run, and anything beside the exact
        // FTS table and its own shadow tables (an extra view, trigger or
        // table) is refused; the caller then rebuilds the index from the
        // verified shards.
        conn.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
        if schema_of(&conn)? != schema_of(&Self::in_memory()?.conn)? {
            return Err(SearchError::StaleIndex);
        }
        // MOBPACK-002: read the index through a memory map. On the A54's
        // card each ordinary page read is a separate trip through Android's
        // storage layer; a search for a common word across 74 packs took
        // seconds more that way. The index is never written while open.
        conn.execute_batch(&format!("PRAGMA mmap_size={READ_ONLY_MMAP_BYTES};"))?;
        Ok(Self { conn })
    }

    /// Verify a published FTS5 index without ever opening its original bytes
    /// for writing. SQLite creates a transactionally consistent snapshot
    /// (including committed WAL data) in a private same-directory scratch DB.
    /// Its native FTS integrity-check then inspects the copied shadow tables.
    ///
    /// This may require approximately one additional index-sized file of free
    /// disk space. The caller must own the private directory and exclude
    /// concurrent index replacement throughout the verified open.
    fn verify_published_native_fts_integrity(path: &Path) -> Result<(), SearchError> {
        validate_index_path(path)?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let (scratch, file) = (0..32)
            .find_map(|_| {
                let candidate = parent.join(format!(
                    ".offline-fts-audit.{}.{}.sqlite",
                    std::process::id(),
                    NEXT_REBUILD_TEMP.fetch_add(1, Ordering::Relaxed)
                ));
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(&candidate) {
                    Ok(file) => Some(Ok((candidate, file))),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
                    Err(error) => Some(Err(SearchError::Io(error))),
                }
            })
            .ok_or(SearchError::UnsafePath)??;
        drop(file);

        let verification = (|| -> Result<(), SearchError> {
            // A separate READ_ONLY connection is needed: the published
            // reader has PRAGMA query_only=ON, which prohibits VACUUM INTO
            // even though it does not modify the source database.
            let source =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            source.execute(
                "VACUUM main INTO ?1",
                params![scratch.to_str().ok_or(SearchError::UnsafePath)?],
            )?;
            drop(source);
            let copy = Self::open(&scratch)?;
            copy.verify_native_fts_integrity()
        })();
        // Close both SQLite connections before removal (also on Windows).
        let cleanup = fs::remove_file(&scratch);
        verification?;
        cleanup?;
        Ok(())
    }

    /// Open an existing derived index only after checking complete article
    /// identity membership against every digest-verified catalog record.
    /// This does not authenticate the source publication, validate required
    /// media. The private writable clone audits persisted FTS5 postings.
    /// The caller must keep the snapshot immutable for the reader's lifetime.
    pub fn open_verified_read_only(
        path: &Path,
        catalog: &SnapshotCatalog,
        root: &Path,
    ) -> Result<Self, SearchError> {
        let index = Self::open_read_only(path)?;
        index.verify_catalog_membership(catalog, root)?;
        Self::verify_published_native_fts_integrity(path)?;
        Ok(index)
    }

    pub fn open(path: &std::path::Path) -> Result<Self, SearchError> {
        validate_index_path(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            match fs::symlink_metadata(path) {
                Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() => {
                    return Err(SearchError::UnsafePath);
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(path)?;
                }
                Err(error) => return Err(SearchError::Io(error)),
            }
        }
        Self::initialize(Connection::open(path)?)
    }

    /// Rebuild a derived SQLite FTS5 file from verified catalog frames, even
    /// when the existing index is corrupt or cannot be opened.
    ///
    /// Call only with exclusive access to a private writable directory and no
    /// active SQLite connections to `path`. A fresh staged database is fully
    /// built and fsynced before replacing the existing pathname. Any source,
    /// SQLite, or pre-publication I/O failure leaves the prior file untouched.
    /// The caller must independently authenticate and verify the snapshot.
    pub fn replace_persisted_from_catalog(
        path: &Path,
        catalog: &SnapshotCatalog,
        root: &Path,
    ) -> Result<(), SearchError> {
        Self::replace_persisted_from_catalog_with_sync(path, catalog, root, |target| {
            sync_path(target)
        })
    }

    /// `sync` flushes the staged file, then (on Unix) the directory before and
    /// after the rename. A failure before the rename leaves the prior index
    /// untouched. A failure after it is reported although the new, fully
    /// verified index is already in place: it is derived data, so retrying
    /// the rebuild is safe, but callers must not assume the old file remains.
    fn replace_persisted_from_catalog_with_sync(
        path: &Path,
        catalog: &SnapshotCatalog,
        root: &Path,
        mut sync: impl FnMut(&Path) -> io::Result<()>,
    ) -> Result<(), SearchError> {
        validate_index_path(path)?;
        let parent = path.parent().ok_or(SearchError::UnsafePath)?;
        let (staged, file) = (0..32)
            .find_map(|_| {
                let candidate = parent.join(format!(
                    ".offline-fts.{}.{}.sqlite",
                    std::process::id(),
                    NEXT_REBUILD_TEMP.fetch_add(1, Ordering::Relaxed)
                ));
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                // Derived FTS content can include private offline articles.
                // Never expose a staged (or published) index via a permissive umask.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(&candidate) {
                    Ok(file) => Some(Ok((candidate, file))),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
                    Err(error) => Some(Err(SearchError::Io(error))),
                }
            })
            .ok_or(SearchError::UnsafePath)??;
        drop(file);
        let result = (|| -> Result<(), SearchError> {
            {
                let mut index = Self::open(&staged)?;
                index.rebuild_from_catalog(catalog, root)?;
                // Audit the staged index before it can replace a previously
                // usable file; publication must not rely on query-hit checks.
                index.verify_catalog_membership(catalog, root)?;
                // FTS5 shadow tables and token postings must be internally
                // consistent before a rebuilt index becomes publishable.
                index.verify_native_fts_integrity()?;
            }
            sync(&staged)?;
            #[cfg(unix)]
            sync(parent)?;
            // Do not publish a partially indexed SQLite file. The candidate
            // was closed successfully before this atomic same-directory swap.
            fs::rename(&staged, path)?;
            #[cfg(unix)]
            sync(parent)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(staged);
        }
        result
    }
    /// Publish a rebuilt search index only after verifying complete shard
    /// coverage and SHA-256 digests against an independently authenticated
    /// manifest. This does NOT authenticate the supplied manifest itself.
    ///
    /// Keep the source snapshot immutable and hold exclusive ownership of the
    /// destination directory throughout verification and publication.
    /// Catalog frames alone cannot prove that unindexed shard bytes are absent.
    pub fn replace_persisted_from_verified_shards(
        path: &Path,
        catalog: &SnapshotCatalog,
        root: &Path,
        expected_shards: &BTreeMap<String, (u64, String)>,
    ) -> Result<(), SearchError> {
        validate_index_path(path)?;
        catalog.verify_manifest_shard_hashes(root, expected_shards)?;
        Self::replace_persisted_from_catalog(path, catalog, root)
    }

    /// Ask SQLite FTS5 to validate its internal posting and shadow-table
    /// structures. This requires a writable derived index, so it runs on the
    /// staged database before publication rather than on read-only readers.
    /// It complements, but does not replace, catalog/body provenance checks.
    pub fn verify_native_fts_integrity(&self) -> Result<(), SearchError> {
        self.conn.execute(
            "INSERT INTO offline_article_fts(offline_article_fts) VALUES('integrity-check')",
            [],
        )?;
        Ok(())
    }

    pub fn in_memory() -> Result<Self, SearchError> {
        Self::initialize(Connection::open_in_memory()?)
    }
    fn initialize(conn: Connection) -> Result<Self, SearchError> {
        conn.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS offline_article_fts USING fts5(
                project UNINDEXED, page_id UNINDEXED, revision_id UNINDEXED,
                title, body, tokenize='unicode61');",
        )?;
        // IF NOT EXISTS is not proof that a pre-existing FTS5 table
        // has the tokenizer, column order and indexed fields we require.
        let actual: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='offline_article_fts'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if actual.as_deref() != Some(CANONICAL_FTS_DDL) {
            return Err(SearchError::StaleIndex);
        }
        Ok(Self { conn })
    }

    /// All-or-nothing replacement retains the old index if any input fails.
    pub fn rebuild(&mut self, articles: &[Article]) -> Result<(), SearchError> {
        self.rebuild_streaming(articles.iter().cloned().map(Ok))
    }

    /// Consume one canonical article at a time without retaining the corpus.
    /// A source read error or late invalid article rolls back the entire index.
    pub fn rebuild_streaming<I>(&mut self, articles: I) -> Result<(), SearchError>
    where
        I: IntoIterator<Item = Result<Article, SearchError>>,
    {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM offline_article_fts", [])?;
        let mut seen = BTreeSet::new();
        for (position, article) in articles.into_iter().enumerate() {
            index_article(&tx, &mut seen, position, article?)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Rebuild directly from digest/identity-verified catalog frames.
    /// Two streaming passes allow redirect titles to resolve to the canonical
    /// installed article, never to a standalone redirect search result.
    ///
    /// All article indexing, alias enrichment and redirect resolution share
    /// a single transaction. Any late corruption, loop, dangling reference or
    /// resource limit aborts, preserving the previous complete derived index.
    /// Source authenticity and complete snapshot membership are caller duties.
    pub fn rebuild_from_catalog(
        &mut self,
        catalog: &SnapshotCatalog,
        root: &Path,
    ) -> Result<(), SearchError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM offline_article_fts", [])?;
        let mut seen = BTreeSet::new();
        let mut rows = BTreeMap::new();
        let mut article_count = 0;
        // First pass: index verified articles and record their FTS rowids.
        catalog.visit_records(root, |record| {
            if let PageRecord::Article(article) = record {
                let key = article.key.clone();
                let revision = article.revision.revision_id;
                index_article(&tx, &mut seen, article_count, *article)?;
                rows.insert(
                    (key.project, key.page_id),
                    (tx.last_insert_rowid(), revision),
                );
                article_count += 1;
            }
            Ok::<(), SearchError>(())
        })?;
        // Second pass: verified redirect names join only to an indexed article.
        // Never produce a second result for an alias or trust a redirect
        // without reading every link of its exact catalog chain.
        let mut redirect_count = 0;
        catalog.visit_records(root, |record| {
            if let PageRecord::Redirect(redirect) = record {
                if redirect_count >= MAX_REDIRECTS {
                    return Err(SearchError::TooManyRedirects);
                }
                redirect_count += 1;
                let indexed_title = segment_text(&redirect.title);
                if indexed_title.len() > MAX_TEXT_BYTES {
                    return Err(SearchError::TooMuchText(redirect.from));
                }
                let (target, resolved) = catalog
                    .resolve_title(root, &redirect.from.project, &redirect.title)?
                    .ok_or(SearchError::StaleIndex)?;
                let PageRecord::Article(article) = resolved else {
                    return Err(SearchError::StaleIndex);
                };
                let (rowid, indexed_revision) = rows
                    .get(&(target.project.clone(), target.page_id))
                    .ok_or(SearchError::StaleIndex)?;
                if *indexed_revision != article.revision.revision_id {
                    return Err(SearchError::StaleIndex);
                }
                let (body_size, title_size): (i64, i64) = tx.query_row(
                    "SELECT length(CAST(body AS BLOB)), length(CAST(title AS BLOB))
                     FROM offline_article_fts WHERE rowid=?1",
                    params![rowid],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let bytes = usize::try_from(body_size)
                    .ok()
                    .zip(usize::try_from(title_size).ok())
                    .and_then(|(body, title)| {
                        body.checked_add(title)?
                            .checked_add(1)?
                            .checked_add(indexed_title.len())
                    })
                    .ok_or(SearchError::InvalidIdentity)?;
                if bytes > MAX_TEXT_BYTES {
                    return Err(SearchError::TooMuchText(target));
                }
                tx.execute(
                    "UPDATE offline_article_fts SET body=body || ' ' || ?1 WHERE rowid=?2",
                    params![indexed_title, rowid],
                )?;
            }
            Ok::<(), SearchError>(())
        })?;
        tx.commit()?;
        Ok(())
    }

    /// Audit every derived FTS row against the complete immutable catalog,
    /// including editions not represented by a particular search query.
    ///
    /// A matching search result alone cannot detect missing indexed articles.
    /// Stream both inventories in stable project/page-ID order so an omitted,
    /// duplicated, foreign, or stale row fails closed without materializing
    /// the corpus. Every catalog frame (including redirects) is reverified.
    /// This checks identity coverage, canonical body bytes and the ordered
    /// redirect-title suffix against digest-verified catalog records. It does
    /// not prove FTS token postings, source authenticity or required media.
    pub fn verify_catalog_membership(
        &self,
        catalog: &SnapshotCatalog,
        root: &Path,
    ) -> Result<usize, SearchError> {
        let mut stmt = self.conn.prepare(
            "SELECT rowid,project,page_id,revision_id,title,body FROM offline_article_fts
             ORDER BY project, CAST(page_id AS INTEGER), rowid",
        )?;
        let mut rows = stmt.query([])?;
        let mut count = 0usize;
        // Keep only row identities and byte offsets, not complete article
        // bodies or redirect titles. This bounds memory by article count.
        let mut suffix_positions = BTreeMap::new();
        catalog.visit_records(root, |record| {
            if let PageRecord::Article(article) = record {
                if count >= MAX_ARTICLES {
                    return Err(SearchError::TooManyArticles);
                }
                let row = rows.next()?.ok_or(SearchError::StaleIndex)?;
                let rowid: i64 = row.get(0)?;
                let project: String = row.get(1)?;
                let page_id: i64 = row.get(2)?;
                let revision_id: i64 = row.get(3)?;
                let title: String = row.get(4)?;
                let body: String = row.get(5)?;
                let expected_prefix = canonical_search_text(&article)?;
                // FTS5 stores its original body alongside token postings. A
                // forged or truncated stored body must not pass merely because
                // its project, page ID, revision and title still match.
                // Redirect aliases are appended as space-prefixed suffixes.
                let suffix = body.strip_prefix(&expected_prefix);
                if project != article.key.project
                    || i64::try_from(article.key.page_id).ok() != Some(page_id)
                    || i64::try_from(article.revision.revision_id).ok() != Some(revision_id)
                    || title != article.title
                    || body.len().saturating_add(title.len()) > MAX_TEXT_BYTES
                    || !suffix.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
                {
                    return Err(SearchError::StaleIndex);
                }
                suffix_positions.insert(
                    (article.key.project.clone(), article.key.page_id),
                    (rowid, expected_prefix.len(), body.len()),
                );
                count += 1;
            }
            Ok::<(), SearchError>(())
        })?;
        if rows.next()?.is_some() {
            return Err(SearchError::StaleIndex);
        }
        drop(rows);
        drop(stmt);

        // Replay the exact same stable catalog traversal as the index builder.
        // Check each redirect against its resolved canonical target and compare
        // only its next UTF-8 byte span, so no redirect corpus is materialized.
        let mut suffix_stmt = self.conn.prepare(
            "SELECT substr(CAST(body AS BLOB), ?2, ?3)
             FROM offline_article_fts WHERE rowid=?1",
        )?;
        let mut redirect_count = 0usize;
        catalog.visit_records(root, |record| {
            if let PageRecord::Redirect(redirect) = record {
                if redirect_count >= MAX_REDIRECTS {
                    return Err(SearchError::TooManyRedirects);
                }
                redirect_count += 1;
                let Some((target, PageRecord::Article(_))) =
                    catalog.resolve_title(root, &redirect.from.project, &redirect.title)?
                else {
                    return Err(SearchError::StaleIndex);
                };
                let (rowid, offset, body_len) = suffix_positions
                    .get_mut(&(target.project, target.page_id))
                    .ok_or(SearchError::StaleIndex)?;
                let expected = format!(" {}", segment_text(&redirect.title));
                let end = offset
                    .checked_add(expected.len())
                    .filter(|end| *end <= *body_len)
                    .ok_or(SearchError::StaleIndex)?;
                let start_sql = i64::try_from(*offset + 1).map_err(|_| SearchError::StaleIndex)?;
                let length_sql =
                    i64::try_from(expected.len()).map_err(|_| SearchError::StaleIndex)?;
                let actual: Vec<u8> = suffix_stmt
                    .query_row(params![*rowid, start_sql, length_sql], |row| row.get(0))?;
                if actual != expected.as_bytes() {
                    return Err(SearchError::StaleIndex);
                }
                *offset = end;
            }
            Ok::<(), SearchError>(())
        })?;
        if suffix_positions
            .values()
            .any(|(_, consumed, body_len)| consumed != body_len)
        {
            return Err(SearchError::StaleIndex);
        }
        Ok(count)
    }

    /// Resolve a search hit against the immutable catalog, refusing to open
    /// a different revision (or a redirect) from the one actually indexed.
    /// A stale hit requires a derived-index rebuild, never a silent fallback.
    pub fn resolve_hit(
        &self,
        catalog: &SnapshotCatalog,
        root: &Path,
        hit: &SearchHit,
    ) -> Result<Article, SearchError> {
        match catalog.read_record(root, &hit.key)? {
            Some(PageRecord::Article(article))
                if article.revision.revision_id == hit.revision_id
                    && article.title == hit.title =>
            {
                Ok(*article)
            }
            _ => Err(SearchError::StaleIndex),
        }
    }

    /// Resolve bounded offline search results to exact indexed article
    /// revisions. Any stale identity or corrupt catalog frame fails the
    /// entire operation, rather than returning a partial result set.
    ///
    /// Publisher trust and snapshot completeness must be verified separately.
    pub fn search_verified(
        &self,
        catalog: &SnapshotCatalog,
        root: &Path,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Article>, SearchError> {
        self.search(query, limit)?
            .iter()
            .map(|hit| self.resolve_hit(catalog, root, hit))
            .collect()
    }

    /// Full-text search confined to one validated Wikipedia edition.
    /// The SQLite WHERE clause applies the project filter before ORDER BY
    /// and LIMIT; filtering global search hits afterward is unsafe.
    pub fn search_project(
        &self,
        project: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>, SearchError> {
        ArticleKey {
            project: project.to_owned(),
            page_id: 1,
        }
        .validate()
        .map_err(|_| SearchError::InvalidIdentity)?;
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(expression) = query_expression(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT project,page_id,revision_id,title FROM offline_article_fts
             WHERE offline_article_fts MATCH ?1 AND project=?2
             ORDER BY bm25(offline_article_fts, 0.0, 0.0, 0.0, 8.0, 1.0),
                      CAST(page_id AS INTEGER) LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![expression, project, limit.min(100) as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (actual_project, page, revision, title) = row?;
            if actual_project != project {
                return Err(SearchError::InvalidIdentity);
            }
            let key = ArticleKey {
                project: actual_project,
                page_id: u64::try_from(page).map_err(|_| SearchError::InvalidIdentity)?,
            };
            key.validate().map_err(|_| SearchError::InvalidIdentity)?;
            let revision_id = u64::try_from(revision).map_err(|_| SearchError::InvalidIdentity)?;
            if revision_id == 0 {
                return Err(SearchError::InvalidIdentity);
            }
            hits.push(SearchHit {
                key,
                revision_id,
                title,
            });
        }
        Ok(hits)
    }

    /// Resolve project-scoped hits against digest-verified immutable frames.
    pub fn search_verified_project(
        &self,
        catalog: &SnapshotCatalog,
        root: &Path,
        project: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<Article>, SearchError> {
        self.search_project(project, query, limit)?
            .iter()
            .map(|hit| self.resolve_hit(catalog, root, hit))
            .collect()
    }

    /// Local-only title-boosted lexical ranking, at most 100 results.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, SearchError> {
        Ok(self
            .search_ranked(query, limit)?
            .into_iter()
            .map(|(hit, _)| hit)
            .collect())
    }

    /// [`Self::search`] with each hit's BM25 rank (lower is better), so
    /// results of several installed packs can be merged into one list.
    /// The order is the same as [`Self::search`].
    pub fn search_ranked(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<(SearchHit, f64)>, SearchError> {
        self.search_ranked_matching(query, limit, TermMatch::Any)
    }

    /// [`Self::search_ranked`] for articles holding all, or any, of the
    /// query's words.
    pub fn search_ranked_matching(
        &self,
        query: &str,
        limit: usize,
        terms: TermMatch,
    ) -> Result<Vec<(SearchHit, f64)>, SearchError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(expression) = query_expression_matching(query, terms) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT project,page_id,revision_id,title,
                    bm25(offline_article_fts, 0.0, 0.0, 0.0, 8.0, 1.0) AS rank
             FROM offline_article_fts
             WHERE offline_article_fts MATCH ?1
             ORDER BY rank, project, CAST(page_id AS INTEGER) LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![expression, limit.min(100) as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (project, page, revision, title, rank) = row?;
            let key = ArticleKey {
                project,
                page_id: u64::try_from(page).map_err(|_| SearchError::InvalidIdentity)?,
            };
            key.validate().map_err(|_| SearchError::InvalidIdentity)?;
            let revision_id = u64::try_from(revision).map_err(|_| SearchError::InvalidIdentity)?;
            if revision_id == 0 || !rank.is_finite() {
                return Err(SearchError::InvalidIdentity);
            }
            hits.push((
                SearchHit {
                    key,
                    revision_id,
                    title,
                },
                rank,
            ));
        }
        Ok(hits)
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn complete_catalog_membership_audit_rejects_missing_forged_and_stale_fts_rows() {
        use crate::record_codec::append_record_frame;
        use wiki_model::{Revision, ARTICLE_SCHEMA_VERSION};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-fts-membership-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let mut bytes = Vec::new();
        let mut frames = Vec::new();
        // Shard insertion order differs from the SQLite catalog key order.
        // Numeric page-ID ordering must not be confused with FTS text order.
        for (project, page_id, title) in [
            ("enwiki", 10, "Mars"),
            ("frwiki", 1, "Terre"),
            ("enwiki", 2, "Earth"),
        ] {
            let record = PageRecord::Article(Box::new(Article {
                schema_version: ARTICLE_SCHEMA_VERSION,
                key: ArticleKey {
                    project: project.into(),
                    page_id,
                },
                revision: Revision {
                    revision_id: 1000 + page_id,
                    timestamp: "2026-10-28T00:00:00Z".into(),
                    content_sha256: "a".repeat(64),
                },
                title: title.into(),
                display_title: title.into(),
                language: "en".into(),
                namespace: 0,
                aliases: vec![],
                wikidata_id: None,
                lead: vec![],
                sections: vec![],
                references: vec![],
                links: vec![],
                media: vec![],
                rendered_html: format!("<article>{title}</article>"),
                is_disambiguation: false,
                omitted_media: Vec::new(),
            }));
            let start = bytes.len() as u64;
            append_record_frame(&mut bytes, &record).unwrap();
            frames.push((start, bytes.len() as u64 - start));
        }
        // Redirects are appended to the same verified shard but visited in
        // catalog key order, which is also the builder's suffix order.
        for (project, page_id, title, target) in [
            ("enwiki", 20, "Blue 🌍", 2),
            ("enwiki", 21, "Old Earth", 2),
            ("frwiki", 22, "Ancienne Terre", 1),
        ] {
            let record = PageRecord::Redirect(wiki_model::Redirect {
                from: ArticleKey {
                    project: project.into(),
                    page_id,
                },
                title: title.into(),
                to: ArticleKey {
                    project: project.into(),
                    page_id: target,
                },
            });
            let start = bytes.len() as u64;
            append_record_frame(&mut bytes, &record).unwrap();
            frames.push((start, bytes.len() as u64 - start));
        }
        fs::write(root.join("audit.shard"), &bytes).unwrap();
        let mut catalog = SnapshotCatalog::open(&root.join("catalog.sqlite")).unwrap();
        for (offset, length) in frames {
            catalog
                .insert_verified(&root, "audit.shard", offset, length)
                .unwrap();
        }
        let mut index = OfflineSearchIndex::in_memory().unwrap();
        index.rebuild_from_catalog(&catalog, &root).unwrap();
        assert_eq!(index.verify_catalog_membership(&catalog, &root).unwrap(), 3);
        assert_eq!(index.search_project("enwiki", "Blue", 10).unwrap().len(), 1);
        assert_eq!(
            index
                .search_project("frwiki", "Ancienne", 10)
                .unwrap()
                .len(),
            1
        );

        // A valid canonical prefix is insufficient: the redirect suffix
        // must match the exact ordered, verified redirect records.
        index
            .conn
            .execute(
                "UPDATE offline_article_fts SET body=replace(body, 'Blue 🌍', 'Fake 🌍')
                 WHERE title='Earth'",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        index
            .conn
            .execute(
                "UPDATE offline_article_fts SET body=body || ' Forged Redirect'
                 WHERE title='Earth'",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        // Identity-only audits previously accepted this still-schema-valid
        // row even though its searchable body no longer matched the article.
        index
            .conn
            .execute(
                "UPDATE offline_article_fts SET body='forged text' WHERE title='Mars'",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        index
            .conn
            .execute("DELETE FROM offline_article_fts WHERE title='Mars'", [])
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        index
            .conn
            .execute(
                "UPDATE offline_article_fts SET revision_id=999 WHERE title='Terre'",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        index
            .conn
            .execute(
                "UPDATE offline_article_fts SET title='Wrong' WHERE title='Earth'",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        index
            .conn
            .execute(
                "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                 VALUES ('enwiki',2,1002,'Earth','earth')",
                [],
            )
            .unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::StaleIndex)
        ));
        index.rebuild_from_catalog(&catalog, &root).unwrap();

        bytes[12] ^= 1;
        fs::write(root.join("audit.shard"), &bytes).unwrap();
        assert!(matches!(
            index.verify_catalog_membership(&catalog, &root),
            Err(SearchError::Catalog(CatalogError::DigestMismatch))
        ));
        drop(index);
        drop(catalog);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_fts_integrity_rejects_corrupt_shadow_data_with_intact_article_text() {
        let index = OfflineSearchIndex::in_memory().unwrap();
        index
            .conn
            .execute(
                "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                 VALUES ('enwiki',1,2,'Earth','hello world')",
                [],
            )
            .unwrap();
        index.verify_native_fts_integrity().unwrap();

        // Bypass FTS5's normal update machinery to simulate a damaged
        // posting-size shadow record. Stored article text and ordinary search
        // still appear valid, so catalog membership alone cannot detect it.
        assert_eq!(
            index
                .conn
                .execute(
                    "UPDATE offline_article_fts_docsize SET sz=x'0000000000' WHERE id=1",
                    [],
                )
                .unwrap(),
            1
        );
        let body: String = index
            .conn
            .query_row(
                "SELECT body FROM offline_article_fts WHERE rowid=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(body, "hello world");
        assert_eq!(
            index.search_project("enwiki", "hello", 10).unwrap().len(),
            1
        );
        assert!(matches!(
            index.verify_native_fts_integrity(),
            Err(SearchError::Sql(_))
        ));
    }

    #[test]
    fn published_index_verified_open_rejects_omitted_rows_and_corrupt_frames() {
        use crate::record_codec::append_record_frame;
        use wiki_model::{Revision, ARTICLE_SCHEMA_VERSION};

        let root = std::env::temp_dir().join(format!(
            "wiki-fts-verified-open-{}-{}",
            std::process::id(),
            NEXT_REBUILD_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let record = PageRecord::Article(Box::new(Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id: 42,
            },
            revision: Revision {
                revision_id: 1042,
                timestamp: "2026-10-28T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: "Earth".into(),
            display_title: "Earth".into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: "<article>Earth</article>".into(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }));
        let mut bytes = Vec::new();
        append_record_frame(&mut bytes, &record).unwrap();
        fs::write(root.join("verified.shard"), &bytes).unwrap();
        let mut catalog = SnapshotCatalog::open(&root.join("catalog.sqlite")).unwrap();
        catalog
            .insert_verified(&root, "verified.shard", 0, bytes.len() as u64)
            .unwrap();
        let path = root.join("derived.sqlite");
        OfflineSearchIndex::replace_persisted_from_catalog(&path, &catalog, &root).unwrap();

        let reader = OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root).unwrap();
        let articles = reader
            .search_verified_project(&catalog, &root, "enwiki", "Earth", 10)
            .unwrap();
        assert_eq!(articles.len(), 1);
        assert_eq!(articles[0].key.page_id, 42);
        drop(reader);

        // A successful verified open must not rewrite published bytes or
        // leave any temporary writable FTS copy behind.
        let published_bytes = fs::read(&path).unwrap();
        let reader = OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root).unwrap();
        drop(reader);
        assert_eq!(fs::read(&path).unwrap(), published_bytes);

        // Corrupt FTS5's internal shadow data without touching the canonical
        // article body. Basic search and catalog-membership checks still pass,
        // but a fresh published verified open must reject the damaged index.
        {
            let writer = OfflineSearchIndex::open(&path).unwrap();
            assert_eq!(
                writer
                    .conn
                    .execute(
                        "UPDATE offline_article_fts_docsize SET sz=x'0000000000' WHERE id=1",
                        [],
                    )
                    .unwrap(),
                1
            );
        }
        let unverified = OfflineSearchIndex::open_read_only(&path).unwrap();
        assert_eq!(
            unverified
                .verify_catalog_membership(&catalog, &root)
                .unwrap(),
            1
        );
        assert_eq!(
            unverified
                .search_project("enwiki", "Earth", 10)
                .unwrap()
                .len(),
            1
        );
        drop(unverified);
        assert!(matches!(
            OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root),
            Err(SearchError::Sql(_))
        ));
        let audit_leftovers = fs::read_dir(&root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".offline-fts-audit.")
            })
            .count();
        assert_eq!(audit_leftovers, 0);
        OfflineSearchIndex::replace_persisted_from_catalog(&path, &catalog, &root).unwrap();
        assert!(OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root).is_ok());

        // A plausible, still-queryable FTS schema is not proof that every
        // installed article has a corresponding indexed row.
        {
            let writer = OfflineSearchIndex::open(&path).unwrap();
            writer
                .conn
                .execute("DELETE FROM offline_article_fts", [])
                .unwrap();
        }
        assert!(matches!(
            OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root),
            Err(SearchError::StaleIndex)
        ));

        // Rebuilding the derived index from immutable bytes recovers without
        // re-downloading source articles or their media.
        OfflineSearchIndex::replace_persisted_from_catalog(&path, &catalog, &root).unwrap();
        assert!(OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root).is_ok());

        bytes[12] ^= 1;
        fs::write(root.join("verified.shard"), &bytes).unwrap();
        assert!(matches!(
            OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root),
            Err(SearchError::Catalog(CatalogError::DigestMismatch))
        ));
        drop(catalog);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lookalike_fts_schema_is_rejected_before_read_or_rebuild() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("wiki-fts-schema-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for (number, ddl) in [
            // Stemming changes matching behavior.
            "CREATE VIRTUAL TABLE offline_article_fts USING fts5(
                project UNINDEXED, page_id UNINDEXED, revision_id UNINDEXED,
                title, body, tokenize='porter')",
            // BM25 column weights would apply to the wrong fields.
            "CREATE VIRTUAL TABLE offline_article_fts USING fts5(
                project UNINDEXED, page_id UNINDEXED, revision_id UNINDEXED,
                body, title, tokenize='unicode61')",
            // Indexing identity columns changes posting and privacy semantics.
            "CREATE VIRTUAL TABLE offline_article_fts USING fts5(
                project, page_id, revision_id,
                title, body, tokenize='unicode61')",
            // Contentless indexes cannot pass the canonical body audit.
            "CREATE VIRTUAL TABLE offline_article_fts USING fts5(
                project UNINDEXED, page_id UNINDEXED, revision_id UNINDEXED,
                title, body, tokenize='unicode61', content='')",
        ]
        .iter()
        .enumerate()
        {
            let path = root.join(format!("lookalike-{number}.sqlite"));
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(ddl).unwrap();
            drop(conn);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            }
            assert!(matches!(
                OfflineSearchIndex::open_read_only(&path),
                Err(SearchError::StaleIndex)
            ));
            assert!(matches!(
                OfflineSearchIndex::open(&path),
                Err(SearchError::StaleIndex)
            ));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn published_index_is_read_only_and_missing_schema_fails_closed() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("wiki-fts-readonly-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let database = root.join("derived.sqlite");
        {
            let writer = OfflineSearchIndex::open(&database).unwrap();
            writer
                .conn
                .execute(
                    "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                     VALUES ('enwiki',42,1042,'Earth','planet ocean')",
                    [],
                )
                .unwrap();
        }
        let reader = OfflineSearchIndex::open_read_only(&database).unwrap();
        let hits = reader.search_project("enwiki", "ocean", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key.page_id, 42);
        assert!(reader
            .conn
            .execute("DELETE FROM offline_article_fts", [])
            .is_err());
        assert!(OfflineSearchIndex::open_read_only(&root.join("missing.sqlite")).is_err());
        let unrelated = root.join("not-fts.sqlite");
        drop(Connection::open(&unrelated).unwrap());
        // A foreign SQLite file must pass the private-file permission gate
        // before we can assert the separate missing-FTS-schema error.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&unrelated, fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(matches!(
            OfflineSearchIndex::open_read_only(&unrelated),
            Err(SearchError::StaleIndex)
        ));
        // Best-effort: Windows cannot delete files this test still has open.
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn project_filter_precedes_fts_limit_and_ignores_foreign_corruption() {
        let index = OfflineSearchIndex::in_memory().unwrap();
        for page in 1..=110 {
            index
                .conn
                .execute(
                    "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                     VALUES ('arwiki',?1,42,'Needle','needle')",
                    params![page],
                )
                .unwrap();
        }
        index
            .conn
            .execute(
                "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                 VALUES ('enwiki',999,42,'Quiet','needle')",
                [],
            )
            .unwrap();
        let global = index.search("needle", 100).unwrap();
        assert_eq!(global.len(), 100);
        assert!(global.iter().all(|hit| hit.key.project == "arwiki"));
        let en = index.search_project("enwiki", "needle", 100).unwrap();
        assert_eq!(en.len(), 1);
        assert_eq!(en[0].key.page_id, 999);
        assert_eq!(en[0].revision_id, 42);
        assert!(index
            .search_project("enwiki", "needle", 0)
            .unwrap()
            .is_empty());
        assert!(index
            .search_project("missingwiki", "needle", 100)
            .unwrap()
            .is_empty());
        assert!(matches!(
            index.search_project("ENWIKI", "needle", 10),
            Err(SearchError::InvalidIdentity)
        ));
        // Invalid foreign-edition row identities must not poison valid
        // edition-scoped search, but are still rejected globally.
        index
            .conn
            .execute(
                "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                 VALUES ('arwiki',0,42,'Needle','needle')",
                [],
            )
            .unwrap();
        assert_eq!(
            index.search_project("enwiki", "needle", 10).unwrap().len(),
            1
        );
        assert!(matches!(
            index.search("needle", 100),
            Err(SearchError::InvalidIdentity)
        ));
    }

    #[test]
    fn rejects_corrupted_fts_page_revision_and_project_identities() {
        let index = OfflineSearchIndex::in_memory().unwrap();
        for (project, page, revision) in [
            ("enwiki", 0, 123),
            ("enwiki", 42, 0),
            ("ENWIKI", 42, 123),
            ("bad/project", 42, 123),
            ("enwiki", -1, 123),
            ("enwiki", 42, -1),
        ] {
            index
                .conn
                .execute("DELETE FROM offline_article_fts", [])
                .unwrap();
            index
                .conn
                .execute(
                    "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                     VALUES (?1,?2,?3,?4,?5)",
                    params![project, page, revision, "Needle", "needle"],
                )
                .unwrap();
            assert!(matches!(
                index.search("needle", 10),
                Err(SearchError::InvalidIdentity)
            ));
        }
        index
            .conn
            .execute("DELETE FROM offline_article_fts", [])
            .unwrap();
        index
            .conn
            .execute(
                "INSERT INTO offline_article_fts(project,page_id,revision_id,title,body)
                 VALUES (?1,?2,?3,?4,?5)",
                params!["enwiki", 42, 123, "Needle", "needle"],
            )
            .unwrap();
        let results = index.search("needle", 10).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].key.page_id, 42);
        assert_eq!(results[0].revision_id, 123);
    }

    #[cfg(unix)]
    #[test]
    fn index_replacement_sync_failures_never_expose_a_partial_index() {
        use crate::record_codec::append_record_frame;
        use wiki_model::{Revision, ARTICLE_SCHEMA_VERSION};

        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-fts-replace-enospc-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let article = |page_id: u64, title: &str| Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id,
            },
            revision: Revision {
                revision_id: page_id + 1000,
                timestamp: "2026-11-01T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: title.into(),
            display_title: title.into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: "<article></article>".into(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        };
        let mut shard = Vec::new();
        append_record_frame(
            &mut shard,
            &PageRecord::Article(Box::new(article(42, "Earth"))),
        )
        .unwrap();
        fs::write(root.join("articles.shard"), &shard).unwrap();
        let mut catalog = SnapshotCatalog::open(&root.join("catalog.sqlite")).unwrap();
        catalog
            .insert_verified(&root, "articles.shard", 0, shard.len() as u64)
            .unwrap();
        let path = root.join("search.sqlite");
        let publish_prior = || {
            let _ = fs::remove_file(&path);
            let mut index = OfflineSearchIndex::open(&path).unwrap();
            index.rebuild(&[article(7, "Retained")]).unwrap();
            drop(index);
            fs::read(&path).unwrap()
        };
        let staged_files = || {
            fs::read_dir(&root)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".offline-fts.")
                })
                .count()
        };
        let real = |target: &Path| sync_path(target);

        // Staged file, then directory before the rename: prior bytes survive.
        for fail_at in 1..=2 {
            let prior = publish_prior();
            let mut calls = 0;
            let result = OfflineSearchIndex::replace_persisted_from_catalog_with_sync(
                &path,
                &catalog,
                &root,
                |target| {
                    calls += 1;
                    if calls == fail_at {
                        Err(io::Error::from(io::ErrorKind::StorageFull))
                    } else {
                        real(target)
                    }
                },
            );
            assert!(
                matches!(&result, Err(SearchError::Io(e)) if e.kind() == io::ErrorKind::StorageFull),
                "fail_at={fail_at}: {result:?}"
            );
            assert_eq!(calls, fail_at);
            assert_eq!(fs::read(&path).unwrap(), prior, "fail_at={fail_at}");
            assert_eq!(staged_files(), 0, "fail_at={fail_at}");
        }

        // Directory sync after the rename: the error is reported, the new
        // index is complete and verified, and a retry succeeds.
        publish_prior();
        let mut calls = 0;
        let result = OfflineSearchIndex::replace_persisted_from_catalog_with_sync(
            &path,
            &catalog,
            &root,
            |target| {
                calls += 1;
                if calls == 3 {
                    Err(io::Error::from(io::ErrorKind::StorageFull))
                } else {
                    real(target)
                }
            },
        );
        assert!(matches!(result, Err(SearchError::Io(_))));
        assert_eq!(staged_files(), 0);
        let reader = OfflineSearchIndex::open_verified_read_only(&path, &catalog, &root).unwrap();
        assert_eq!(
            reader
                .search_verified_project(&catalog, &root, "enwiki", "Earth", 10)
                .unwrap()
                .len(),
            1
        );
        drop(reader);

        let mut calls = 0;
        OfflineSearchIndex::replace_persisted_from_catalog_with_sync(
            &path,
            &catalog,
            &root,
            |target| {
                calls += 1;
                real(target)
            },
        )
        .unwrap();
        assert_eq!(calls, 3);
        drop(catalog);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod schema_tests {
    use super::*;

    /// SEC-001: a pack's search index with anything beside the FTS table and
    /// its shadow tables (here a view, then a trigger) is refused when read,
    /// so the caller rebuilds it from the verified shards; a clean one opens.
    #[test]
    fn an_index_with_extra_schema_objects_is_refused() {
        let root = std::env::temp_dir().join(format!(
            "wiki-fts-schema-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        }
        for (name, extra) in [
            ("clean", None),
            (
                "view",
                Some("CREATE VIEW extra AS SELECT title FROM offline_article_fts"),
            ),
            (
                "trigger",
                Some(
                    "CREATE TABLE log(x); CREATE TRIGGER t AFTER INSERT ON log \
                     BEGIN DELETE FROM log; END",
                ),
            ),
        ] {
            let path = root.join(format!("{name}.sqlite"));
            drop(OfflineSearchIndex::open(&path).unwrap());
            if let Some(sql) = extra {
                Connection::open(&path).unwrap().execute_batch(sql).unwrap();
            }
            let opened = OfflineSearchIndex::open_read_only(&path);
            match extra {
                None => assert!(opened.is_ok(), "the clean index opens"),
                Some(_) => assert!(
                    matches!(opened, Err(SearchError::StaleIndex)),
                    "{name} must be refused"
                ),
            }
        }
        fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod unsegmented_script_tests {
    use super::*;
    use crate::record_codec::append_record_frame;
    use wiki_model::{Revision, ARTICLE_SCHEMA_VERSION};

    fn page(project: &str, page_id: u64, title: &str, text: &str) -> PageRecord {
        PageRecord::Article(Box::new(Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: project.into(),
                page_id,
            },
            revision: Revision {
                revision_id: 100 + page_id,
                timestamp: "2026-11-01T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: title.into(),
            display_title: title.into(),
            language: "xx".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph(text.into()),
            }],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: format!("<article>{title}</article>"),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }))
    }

    #[test]
    fn query_terms_in_unspaced_scripts_become_phrases_of_characters() {
        assert_eq!(query_expression("tide").as_deref(), Some("\"tide\""));
        assert_eq!(
            query_expression_matching("A* algorithm", TermMatch::All).as_deref(),
            Some("\"a\" AND \"algorithm\"")
        );
        assert_eq!(
            query_expression_matching("A* algorithm", TermMatch::Any).as_deref(),
            Some("\"a\" OR \"algorithm\"")
        );
        assert_eq!(query_expression("引力").as_deref(), Some("\"引 力\""));
        assert_eq!(
            query_expression("潮汐 Moon").as_deref(),
            Some("\"moon\" OR \"潮 汐\"")
        );
        // Mixed within one term: the Latin part stays one token.
        assert_eq!(query_expression("C言語").as_deref(), Some("\"c 言 語\""));
        assert_eq!(segment_text("Earth"), "Earth");
        assert!(matches!(
            segment_text("Earth"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn words_inside_chinese_japanese_and_korean_text_are_found() {
        let root = std::env::temp_dir().join(format!(
            "wiki-fts-cjk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let mut bytes = Vec::new();
        let mut frames = Vec::new();
        for record in [
            page(
                "jawiki",
                1,
                "潮汐",
                "潮汐は主に月と太陽の引力によって起こる海面の昇降である。",
            ),
            page("zhwiki", 2, "黑洞", "黑洞是时空中引力极强的区域。"),
            page("kowiki", 3, "달", "달은 지구의 유일한 자연 위성이다."),
            page(
                "enwiki",
                4,
                "Tide",
                "Tides are caused by the Moon's gravity.",
            ),
            PageRecord::Redirect(wiki_model::Redirect {
                from: ArticleKey {
                    project: "jawiki".into(),
                    page_id: 5,
                },
                title: "潮の満ち引き".into(),
                to: ArticleKey {
                    project: "jawiki".into(),
                    page_id: 1,
                },
            }),
        ] {
            let start = bytes.len() as u64;
            append_record_frame(&mut bytes, &record).unwrap();
            frames.push((start, bytes.len() as u64 - start));
        }
        fs::write(root.join("cjk.shard"), &bytes).unwrap();
        let mut catalog = SnapshotCatalog::open(&root.join("catalog.sqlite")).unwrap();
        for (offset, length) in frames {
            catalog
                .insert_verified(&root, "cjk.shard", offset, length)
                .unwrap();
        }
        let mut index = OfflineSearchIndex::in_memory().unwrap();
        index.rebuild_from_catalog(&catalog, &root).unwrap();
        // The segmented body is the canonical text the audit expects.
        assert_eq!(index.verify_catalog_membership(&catalog, &root).unwrap(), 4);
        let titles = |query: &str| -> Vec<String> {
            index
                .search_verified(&catalog, &root, query, 10)
                .unwrap()
                .into_iter()
                .map(|article| article.title)
                .collect()
        };
        assert!(titles("引力").contains(&"潮汐".to_owned()));
        assert!(titles("引力").contains(&"黑洞".to_owned()));
        assert_eq!(titles("太陽"), ["潮汐"]);
        assert_eq!(titles("时空"), ["黑洞"]);
        // Korean: a word with its particle attached ("지구의") is found.
        assert_eq!(titles("지구"), ["달"]);
        // Characters out of order are not the word.
        assert!(titles("力引").is_empty());
        // A redirect in an unspaced script finds its target.
        assert_eq!(titles("満ち引き"), ["潮汐"]);
        assert_eq!(titles("gravity"), ["Tide"]);
        // Windows cannot delete a database file that is still open.
        drop(index);
        drop(catalog);
        fs::remove_dir_all(&root).unwrap();
    }
}
