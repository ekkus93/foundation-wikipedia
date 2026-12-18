//! UX-004: articles the reader saved one at a time, kept offline beside the
//! installed packs.
//!
//! Each saved article is a directory `<root>/saved/<project>.<page_id>/`
//! holding exactly one record frame (`article.rec`), a `saved.json`
//! description naming the frame's SHA-256, and, when the article has
//! images, a `media/index.json` in the pack format. The image bytes live in
//! the library's shared `media/` directory (MOBPACK-002), so an image a pack
//! already installed is not stored again, and removing a saved article
//! deletes only images no pack and no other saved article lists.
//!
//! A save is staged under `<root>/staging/install-saved-*` (reclaimed after
//! a crash like any interrupted install), checked with the same media rules
//! as a pack (sanitised SVG, sniffed raster types, pixel caps) and the same
//! display limits, then published with one rename. Replacing a saved
//! article with a newer revision keeps the old one until the new one is in
//! place. Every read re-hashes the frame and checks its identity.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wiki_model::{Article, ArticleKey, PageRecord};
use wiki_pack_format::manifest::Object;

use crate::pack_install::{create_private_dir, prepare_root, sync_dir, PackInstallError};
use crate::pack_media::{
    check_pack_media, encode_media_index, media_object_path, parse_media_index, read_pack_image,
    required_images, PackImage, PackMediaError, MAX_PACK_IMAGE_BYTES, MEDIA_DIR,
    MEDIA_INDEX_OBJECT,
};
use crate::record_codec::{append_record_frame, decode_record_at, MAX_COMPRESSED_RECORD_BYTES};
use crate::shared_media::{
    collect_unlisted_media_leased, exclusive_lease, owe_collection, settle_collection,
    share_staged_media,
};

/// The directory of saved articles under the library root.
pub const SAVED_DIR: &str = "saved";
/// Prefixes of what saving keeps in `staging/` while it runs: the staged
/// article, its downloads (the apps' save flow) and a replaced copy. Old
/// pack removal (REM-001) must leave them alone.
pub const SAVE_STAGED_PREFIX: &str = "install-saved-";
pub const SAVE_DOWNLOAD_PREFIX: &str = "install-download-";
pub const SAVE_RETIRED_PREFIX: &str = "remove-saved-";
/// Every prefix saving uses in `staging/`.
pub const SAVE_STAGING_PREFIXES: [&str; 3] = [
    SAVE_STAGED_PREFIX,
    SAVE_DOWNLOAD_PREFIX,
    SAVE_RETIRED_PREFIX,
];
const RECORD_FILE: &str = "article.rec";
const DESCRIPTION_FILE: &str = "saved.json";
const SCHEMA: u32 = 1;
/// Most bytes of a `saved.json` read.
const MAX_DESCRIPTION_BYTES: u64 = 64 * 1024;
/// Most saved articles listed; more is refused rather than half-listed.
pub const MAX_SAVED_ARTICLES: usize = 10_000;

#[derive(Debug)]
pub enum SavedArticleError {
    Io(io::Error),
    /// The library root or its directories are not safe to use.
    UnsafeRoot,
    /// The article's identity, HTML or records are not acceptable.
    InvalidArticle,
    /// The article's HTML is beyond the readers' display limits.
    ArticleTooComplex,
    /// An image is missing, damaged, mislabelled or unsafe.
    Media(PackMediaError),
    /// A saved article on disk no longer matches what was saved.
    Damaged,
    /// More saved articles than [`MAX_SAVED_ARTICLES`].
    TooMany,
}

impl From<io::Error> for SavedArticleError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<PackInstallError> for SavedArticleError {
    fn from(error: PackInstallError) -> Self {
        match error {
            PackInstallError::Io(error) => Self::Io(error),
            _ => Self::UnsafeRoot,
        }
    }
}

/// What is saved for one article.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedArticle {
    pub schema: u32,
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    pub record_sha256: String,
    pub record_bytes: u64,
    /// Images the article lists and their total size, wherever stored.
    pub images: u64,
    pub image_bytes: u64,
}

impl SavedArticle {
    pub fn key(&self) -> ArticleKey {
        ArticleKey {
            project: self.project.clone(),
            page_id: self.page_id,
        }
    }

    /// Bytes the article takes up, counting each image it lists.
    pub fn total_bytes(&self) -> u64 {
        self.record_bytes.saturating_add(self.image_bytes)
    }
}

/// How a save went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveReport {
    pub saved: SavedArticle,
    /// Image bytes not stored again because a pack or another saved
    /// article already had them.
    pub shared_image_bytes: u64,
    /// The revision this save replaced, if one was saved before.
    pub replaced_revision: Option<u64>,
}

fn directory_name(key: &ArticleKey) -> Result<String, SavedArticleError> {
    key.validate()
        .map_err(|_| SavedArticleError::InvalidArticle)?;
    Ok(format!("{}.{}", key.project, key.page_id))
}

/// The directory a saved article lives in (it may not exist).
pub fn saved_article_dir(root: &Path, key: &ArticleKey) -> Result<PathBuf, SavedArticleError> {
    Ok(root.join(SAVED_DIR).join(directory_name(key)?))
}

fn hex_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("file too large"));
    }
    Ok(bytes)
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    crate::fault::write_all(&mut file, bytes)?;
    crate::fault::hit(crate::fault::Op::Sync)?;
    file.sync_all()
}

fn saved_root(root: &Path) -> Result<PathBuf, SavedArticleError> {
    prepare_root(root)?;
    let saved = root.join(SAVED_DIR);
    create_private_dir(&saved)?;
    if !fs::symlink_metadata(&saved)?.file_type().is_dir() {
        return Err(SavedArticleError::UnsafeRoot);
    }
    Ok(saved)
}

fn nonce() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos())
}

/// A save written into a staging directory and checked, not yet stored:
/// `<staged>/article.rec` and, when the article has images,
/// `<staged>/media/<sha256>` and `<staged>/media/index.json`.
pub(crate) struct StagedSave {
    pub frame: Vec<u8>,
    pub description: SavedArticle,
    pub images: Vec<PackImage>,
    /// Every staged object (the frame excluded), as the media checks saw it.
    pub objects: Vec<Object>,
}

/// Write `article` and the images it lists (read from
/// `image_dir/<sha256>`) into the empty directory `staged`, with the same
/// checks a pack's images get: exact set, sanitised SVG, sniffed raster
/// types and pixel caps (UX-004). Shared by the per-folder layout and the
/// library's saved store (REM-008).
pub(crate) fn stage_save(
    staged: &Path,
    article: &Article,
    image_dir: &Path,
    saved_at: u64,
) -> Result<StagedSave, SavedArticleError> {
    directory_name(&article.key)?;
    if article.revision.revision_id == 0 {
        return Err(SavedArticleError::InvalidArticle);
    }
    if !wiki_model::html_within_display_limits(&article.rendered_html) {
        return Err(SavedArticleError::ArticleTooComplex);
    }
    let record = PageRecord::Article(Box::new(article.clone()));
    record
        .validate()
        .map_err(|_| SavedArticleError::InvalidArticle)?;
    let mut frame = Vec::new();
    append_record_frame(&mut frame, &record).map_err(|_| SavedArticleError::InvalidArticle)?;
    let (required, without_bytes) = required_images([article]).map_err(SavedArticleError::Media)?;
    write_synced(&staged.join(RECORD_FILE), &frame)?;
    let mut objects = Vec::new();
    let mut images = Vec::new();
    if !required.is_empty() {
        create_private_dir(&staged.join(MEDIA_DIR))?;
        for (sha256, mime) in &required {
            let bytes =
                read_bounded(&image_dir.join(sha256), MAX_PACK_IMAGE_BYTES).map_err(|_| {
                    SavedArticleError::Media(PackMediaError::MissingImage(sha256.clone()))
                })?;
            if hex_sha256(&bytes) != *sha256 {
                return Err(SavedArticleError::Media(PackMediaError::Corrupt));
            }
            let path = media_object_path(sha256);
            write_synced(&staged.join(&path), &bytes)?;
            objects.push(Object {
                path,
                sha256: sha256.clone(),
                bytes: bytes.len() as u64,
            });
            images.push(PackImage {
                sha256: sha256.clone(),
                mime: mime.clone(),
                bytes: bytes.len() as u64,
            });
        }
        let index = encode_media_index(&images).map_err(SavedArticleError::Media)?;
        write_synced(&staged.join(MEDIA_INDEX_OBJECT), &index)?;
        objects.push(Object {
            path: MEDIA_INDEX_OBJECT.into(),
            sha256: hex_sha256(&index),
            bytes: index.len() as u64,
        });
    }
    check_pack_media(
        staged,
        &objects,
        (!required.is_empty()).then_some(MEDIA_INDEX_OBJECT),
        images.len() as u64,
        &required,
        &without_bytes,
    )
    .map_err(SavedArticleError::Media)?;
    let description = SavedArticle {
        schema: SCHEMA,
        project: article.key.project.clone(),
        page_id: article.key.page_id,
        revision_id: article.revision.revision_id,
        title: article.title.clone(),
        saved_at,
        record_sha256: hex_sha256(&frame),
        record_bytes: frame.len() as u64,
        images: images.len() as u64,
        image_bytes: images.iter().map(|image| image.bytes).sum(),
    };
    Ok(StagedSave {
        frame,
        description,
        images,
        objects,
    })
}

/// Save `article` in the per-folder layout earlier versions used (kept for
/// the migration's tests and as the layout the migration reads; the apps
/// save into the library's store, REM-008).
/// An earlier save of the same page is replaced only once the new one is
/// complete. `saved_at` is seconds since the Unix epoch.
pub fn save_article(
    root: &Path,
    article: &Article,
    image_dir: &Path,
    saved_at: u64,
) -> Result<SaveReport, SavedArticleError> {
    let name = directory_name(&article.key)?;
    let saved = saved_root(root)?;
    let staging = root.join("staging");
    let staged = staging.join(format!(
        "{SAVE_STAGED_PREFIX}{}-{}-{}",
        std::process::id(),
        nonce(),
        name
    ));
    create_private_dir(&staged)?;
    let result = (|| {
        let StagedSave {
            description,
            objects,
            ..
        } = stage_save(&staged, article, image_dir, saved_at)?;
        let json = serde_json::to_vec_pretty(&description)
            .map_err(|_| SavedArticleError::InvalidArticle)?;
        write_synced(&staged.join(DESCRIPTION_FILE), &json)?;
        sync_dir(&staged)?;

        // Publish under the media lease, so a collection never sees the
        // images shared but not yet listed.
        let lease = exclusive_lease(root)?;
        // A collection is owed until the images are listed (or collected).
        let already_owed = owe_collection(root, &lease)?;
        let mut sync = |path: &Path| sync_dir(path);
        let shared_image_bytes = share_staged_media(root, &staged, &objects, &mut sync)?;
        let target = saved.join(&name);
        let replaced_revision = read_description(&target).ok().map(|old| old.revision_id);
        let retired = staging.join(format!("{SAVE_RETIRED_PREFIX}{}-{}", nonce(), name));
        let had_old = match fs::symlink_metadata(&target) {
            Ok(_) => {
                fs::rename(&target, &retired)?;
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        fs::rename(&staged, &target)?;
        sync_dir(&saved)?;
        sync_dir(&staging)?;
        if had_old {
            fs::remove_dir_all(&retired)?;
            collect_unlisted_media_leased(root, &lease)?;
        } else if !already_owed {
            settle_collection(root, &lease)?;
        }
        Ok(SaveReport {
            saved: description,
            shared_image_bytes,
            replaced_revision,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staged);
    }
    result
}

fn read_description(dir: &Path) -> Result<SavedArticle, SavedArticleError> {
    let bytes = read_bounded(&dir.join(DESCRIPTION_FILE), MAX_DESCRIPTION_BYTES)
        .map_err(|_| SavedArticleError::Damaged)?;
    let saved: SavedArticle =
        serde_json::from_slice(&bytes).map_err(|_| SavedArticleError::Damaged)?;
    let key = saved.key();
    if saved.schema != SCHEMA
        || key.validate().is_err()
        || dir.file_name().and_then(|name| name.to_str())
            != Some(format!("{}.{}", key.project, key.page_id).as_str())
    {
        return Err(SavedArticleError::Damaged);
    }
    Ok(saved)
}

/// What is saved for `key`, without reading the article; `None` if it is
/// not saved.
pub fn saved_article(
    root: &Path,
    key: &ArticleKey,
) -> Result<Option<SavedArticle>, SavedArticleError> {
    let dir = saved_article_dir(root, key)?;
    match fs::symlink_metadata(&dir) {
        Ok(metadata) if metadata.file_type().is_dir() => read_description(&dir).map(Some),
        Ok(_) => Err(SavedArticleError::Damaged),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Every saved article, by project and page ID. A damaged entry fails the
/// listing rather than being skipped silently.
pub fn list_saved_articles(root: &Path) -> Result<Vec<SavedArticle>, SavedArticleError> {
    let saved = root.join(SAVED_DIR);
    let entries = match fs::read_dir(&saved) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut listed = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        if listed.len() == MAX_SAVED_ARTICLES {
            return Err(SavedArticleError::TooMany);
        }
        listed.push(read_description(&entry.path())?);
    }
    listed.sort_by(|a, b| (&a.project, a.page_id).cmp(&(&b.project, b.page_id)));
    Ok(listed)
}

/// The saved article for `key`, re-hashed and identity-checked; `None` if
/// it is not saved.
pub fn open_saved_article(
    root: &Path,
    key: &ArticleKey,
) -> Result<Option<Article>, SavedArticleError> {
    let Some(saved) = saved_article(root, key)? else {
        return Ok(None);
    };
    let dir = saved_article_dir(root, key)?;
    let frame = read_bounded(&dir.join(RECORD_FILE), MAX_COMPRESSED_RECORD_BYTES + 1024)
        .map_err(|_| SavedArticleError::Damaged)?;
    if frame.len() as u64 != saved.record_bytes || hex_sha256(&frame) != saved.record_sha256 {
        return Err(SavedArticleError::Damaged);
    }
    let decoded = decode_record_at(&frame, 0).map_err(|_| SavedArticleError::Damaged)?;
    match decoded.record {
        PageRecord::Article(article)
            if article.key == *key && article.revision.revision_id == saved.revision_id =>
        {
            Ok(Some(*article))
        }
        _ => Err(SavedArticleError::Damaged),
    }
}

/// One image a saved article lists, re-hashed; `None` if it lists no such
/// image.
pub fn read_saved_image(
    root: &Path,
    key: &ArticleKey,
    sha256: &str,
) -> Result<Option<(String, Vec<u8>)>, SavedArticleError> {
    let dir = saved_article_dir(root, key)?;
    read_pack_image(&dir, sha256).map_err(SavedArticleError::Media)
}

/// Remove a saved article and the images nothing else lists. Images an
/// installed pack or another saved article lists are kept. Returns whether
/// it was saved.
pub fn remove_saved_article(root: &Path, key: &ArticleKey) -> Result<bool, SavedArticleError> {
    let dir = saved_article_dir(root, key)?;
    if fs::symlink_metadata(&dir).is_err() {
        return Ok(false);
    }
    let (_, staging) = prepare_root(root)?;
    let lease = exclusive_lease(root)?;
    let retired = staging.join(format!(
        "{SAVE_RETIRED_PREFIX}{}-{}",
        nonce(),
        directory_name(key)?
    ));
    fs::rename(&dir, &retired)?;
    sync_dir(&root.join(SAVED_DIR))?;
    // Owed from here: the `remove-saved-*` residue no longer says so once
    // it is deleted.
    owe_collection(root, &lease)?;
    fs::remove_dir_all(&retired)?;
    collect_unlisted_media_leased(root, &lease)?;
    Ok(true)
}

/// Where an old-layout save's record frame is (it may not exist).
pub(crate) fn saved_record_path(
    root: &Path,
    key: &ArticleKey,
) -> Result<PathBuf, SavedArticleError> {
    Ok(saved_article_dir(root, key)?.join(RECORD_FILE))
}

/// The images an old-layout save lists, from its index (empty if none).
pub(crate) fn saved_image_index(
    root: &Path,
    key: &ArticleKey,
) -> Result<Vec<PackImage>, SavedArticleError> {
    let index = saved_article_dir(root, key)?.join(MEDIA_INDEX_OBJECT);
    match read_bounded(&index, 16 * 1024 * 1024) {
        Ok(bytes) => parse_media_index(&bytes).map_err(SavedArticleError::Media),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(SavedArticleError::Damaged),
    }
}

/// Where an old-layout save's image `sha256` is stored: its own copy, or
/// else the shared (or older flat) image directory. `None` for a name that
/// is not a SHA-256.
pub(crate) fn saved_image_path(
    root: &Path,
    key: &ArticleKey,
    sha256: &str,
) -> Result<Option<PathBuf>, SavedArticleError> {
    let dir = saved_article_dir(root, key)?;
    let own = dir.join(media_object_path(sha256));
    if fs::symlink_metadata(&own).is_ok() {
        return Ok(Some(own));
    }
    Ok(crate::shared_media::shared_image_path(&dir, sha256))
}

/// The old-layout save directories present, in name order, at most
/// `limit` (the migration's batch); names that are not saves are skipped.
pub(crate) fn old_saves(root: &Path, limit: usize) -> Result<Vec<ArticleKey>, SavedArticleError> {
    let entries = match fs::read_dir(root.join(SAVED_DIR)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut keys = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some((project, page)) = name.rsplit_once('.') else {
            continue;
        };
        let Ok(page_id) = page.parse::<u64>() else {
            continue;
        };
        let key = ArticleKey {
            project: project.to_owned(),
            page_id,
        };
        if key.validate().is_ok() && directory_name(&key).ok().as_deref() == Some(name.as_str()) {
            keys.push(key);
        }
    }
    keys.sort_by(|a, b| (&a.project, a.page_id).cmp(&(&b.project, b.page_id)));
    keys.truncate(limit);
    Ok(keys)
}

/// The images every saved article lists (for size accounting).
pub fn saved_image_digests(root: &Path) -> Result<BTreeSet<String>, SavedArticleError> {
    let mut digests = BTreeSet::new();
    for saved in list_saved_articles(root)? {
        let index = saved_article_dir(root, &saved.key())?.join(MEDIA_INDEX_OBJECT);
        match read_bounded(&index, 16 * 1024 * 1024) {
            Ok(bytes) => digests.extend(
                parse_media_index(&bytes)
                    .map_err(SavedArticleError::Media)?
                    .into_iter()
                    .map(|image| image.sha256),
            ),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(SavedArticleError::Damaged),
        }
    }
    Ok(digests)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiki_model::{Block, BlockContent, MediaAsset, Revision, ARTICLE_SCHEMA_VERSION};

    struct TestDir(PathBuf);
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_dir(label: &str) -> TestDir {
        let dir = std::env::temp_dir().join(format!(
            "wiki-saved-{label}-{}-{}",
            std::process::id(),
            nonce()
        ));
        fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }

    fn png(seed: u8) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
        bytes.extend_from_slice(&[seed; 16]);
        bytes
    }

    fn asset(n: usize, bytes: &[u8]) -> MediaAsset {
        MediaAsset {
            source_url: format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/Img{n}.png"),
            mime_type: "image/png".into(),
            sha256: Some(hex_sha256(bytes)),
            license: "CC0".into(),
            creator: "Synthetic".into(),
            attribution: "Synthetic, CC0".into(),
            is_av_preview: false,
            derivation: None,
        }
    }

    fn key(page_id: u64) -> ArticleKey {
        ArticleKey {
            project: "enwiki".into(),
            page_id,
        }
    }

    fn article(page_id: u64, revision_id: u64, html: &str, images: &[&[u8]]) -> Article {
        Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: key(page_id),
            revision: Revision {
                revision_id,
                timestamp: "2026-11-01T00:00:00Z".into(),
                content_sha256: "c".repeat(64),
            },
            title: format!("Page {page_id}"),
            display_title: format!("Page {page_id}"),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph("lead".into()),
            }],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: images
                .iter()
                .enumerate()
                .map(|(n, bytes)| asset(n, bytes))
                .collect(),
            rendered_html: html.into(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }
    }

    /// A directory of downloaded images named by SHA-256.
    fn downloads(dir: &Path, images: &[&[u8]]) -> PathBuf {
        let path = dir.join(format!("downloads-{}", nonce()));
        fs::create_dir_all(&path).unwrap();
        for bytes in images {
            fs::write(path.join(hex_sha256(bytes)), bytes).unwrap();
        }
        path
    }

    /// An installed snapshot that lists `images`, stored in shared media.
    fn installed_pack(root: &Path, id: &str, images: &[&[u8]]) {
        let snapshot = root.join("snapshots").join(id);
        fs::create_dir_all(snapshot.join(MEDIA_DIR)).unwrap();
        let listed: Vec<PackImage> = images
            .iter()
            .map(|bytes| PackImage {
                sha256: hex_sha256(bytes),
                mime: "image/png".into(),
                bytes: bytes.len() as u64,
            })
            .collect();
        fs::write(
            snapshot.join(MEDIA_INDEX_OBJECT),
            encode_media_index(&listed).unwrap(),
        )
        .unwrap();
        for bytes in images {
            let path = shared_path(root, bytes);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    /// Where the library keeps its shared copy of `bytes`.
    fn shared_path(root: &Path, bytes: &[u8]) -> PathBuf {
        let sha256 = hex_sha256(bytes);
        crate::shared_media::shared_media_dir(root)
            .join(&sha256[..2])
            .join(sha256)
    }

    fn shared(root: &Path, bytes: &[u8]) -> bool {
        shared_path(root, bytes).exists()
    }

    fn staging_residue(root: &Path) -> usize {
        fs::read_dir(root.join("staging")).map_or(0, |entries| entries.count())
    }

    #[test]
    fn a_saved_article_reopens_offline_with_its_images() {
        let dir = test_dir("roundtrip");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let (a, b) = (png(1), png(2));
        let page = article(7, 70, "<p>Saved <b>body</b></p>", &[&a, &b]);
        let report =
            save_article(&root, &page, &downloads(&dir.0, &[&a, &b]), 1_700_000_000).unwrap();
        assert_eq!(report.saved.revision_id, 70);
        assert_eq!(report.saved.images, 2);
        assert_eq!(report.saved.image_bytes, (a.len() + b.len()) as u64);
        assert_eq!(report.shared_image_bytes, 0);
        assert_eq!(report.replaced_revision, None);
        assert!(report.saved.total_bytes() > report.saved.image_bytes);

        assert_eq!(open_saved_article(&root, &key(7)).unwrap(), Some(page));
        assert_eq!(
            read_saved_image(&root, &key(7), &hex_sha256(&a)).unwrap(),
            Some(("image/png".into(), a.clone()))
        );
        assert_eq!(
            read_saved_image(&root, &key(7), &hex_sha256(&png(9))).unwrap(),
            None
        );
        assert_eq!(list_saved_articles(&root).unwrap(), vec![report.saved]);
        assert_eq!(open_saved_article(&root, &key(8)).unwrap(), None);
        assert_eq!(staging_residue(&root), 0);
    }

    #[test]
    fn pack_owned_and_saved_images_are_each_kept_while_anything_lists_them() {
        let dir = test_dir("owners");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let (common, own) = (png(3), png(4));
        installed_pack(&root, "pack-a", &[&common]);
        let page = article(9, 90, "<p>x</p>", &[&common, &own]);
        let report = save_article(&root, &page, &downloads(&dir.0, &[&common, &own]), 1).unwrap();
        // Already shared by the pack: not stored twice.
        assert_eq!(report.shared_image_bytes, common.len() as u64);

        // Removing the saved article never removes what the pack owns.
        assert!(remove_saved_article(&root, &key(9)).unwrap());
        assert!(shared(&root, &common));
        assert!(!shared(&root, &own));
        assert!(!remove_saved_article(&root, &key(9)).unwrap());
        // Nothing was left unfinished, so no start has to collect.
        assert!(!crate::shared_media::collection_owed(&root).unwrap());

        // And the other way round: a saved article keeps its images after
        // the pack listing them goes away.
        save_article(&root, &page, &downloads(&dir.0, &[&common, &own]), 2).unwrap();
        fs::remove_dir_all(root.join("snapshots/pack-a")).unwrap();
        crate::shared_media::collect_unlisted_media(&root).unwrap();
        assert!(shared(&root, &common) && shared(&root, &own));
        assert!(open_saved_article(&root, &key(9)).unwrap().is_some());
        assert_eq!(staging_residue(&root), 0);
    }

    #[test]
    fn a_newer_revision_replaces_the_saved_one_only_once_it_is_complete() {
        let dir = test_dir("replace");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let (old, new) = (png(5), png(6));
        save_article(
            &root,
            &article(4, 40, "<p>old</p>", &[&old]),
            &downloads(&dir.0, &[&old]),
            1,
        )
        .unwrap();
        // A failed save (an image never downloaded) leaves the old one.
        let newer = article(4, 41, "<p>new</p>", &[&new]);
        assert!(matches!(
            save_article(&root, &newer, &downloads(&dir.0, &[]), 2),
            Err(SavedArticleError::Media(PackMediaError::MissingImage(_)))
        ));
        assert_eq!(
            open_saved_article(&root, &key(4))
                .unwrap()
                .unwrap()
                .revision
                .revision_id,
            40
        );
        assert_eq!(staging_residue(&root), 0);

        let report = save_article(&root, &newer, &downloads(&dir.0, &[&new]), 3).unwrap();
        assert_eq!(report.replaced_revision, Some(40));
        assert_eq!(open_saved_article(&root, &key(4)).unwrap(), Some(newer));
        // The old revision's image is collected; the new one is kept.
        assert!(!shared(&root, &old) && shared(&root, &new));
        assert_eq!(list_saved_articles(&root).unwrap().len(), 1);
        assert_eq!(staging_residue(&root), 0);
    }

    #[test]
    fn unsafe_or_unreadable_articles_are_never_saved() {
        let dir = test_dir("refused");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let good = png(7);
        // HTML posing as a PNG.
        let spoofed = b"<html><script>alert(1)</script></html>".to_vec();
        assert!(matches!(
            save_article(
                &root,
                &article(1, 10, "<p>x</p>", &[&spoofed]),
                &downloads(&dir.0, &[&spoofed]),
                1
            ),
            Err(SavedArticleError::Media(PackMediaError::SpoofedImage(_)))
        ));
        // Bytes that do not hash to the name they were downloaded under.
        let wrong = downloads(&dir.0, &[]);
        fs::write(wrong.join(hex_sha256(&good)), png(8)).unwrap();
        assert!(matches!(
            save_article(&root, &article(2, 20, "<p>x</p>", &[&good]), &wrong, 1),
            Err(SavedArticleError::Media(PackMediaError::Corrupt))
        ));
        // Beyond the display limits.
        let deep = format!("{}x", "<div>".repeat(600));
        assert!(matches!(
            save_article(
                &root,
                &article(3, 30, &deep, &[]),
                &downloads(&dir.0, &[]),
                1
            ),
            Err(SavedArticleError::ArticleTooComplex)
        ));
        // No revision.
        assert!(matches!(
            save_article(
                &root,
                &article(5, 0, "<p>x</p>", &[]),
                &downloads(&dir.0, &[]),
                1
            ),
            Err(SavedArticleError::InvalidArticle)
        ));
        assert!(list_saved_articles(&root).unwrap().is_empty());
        assert_eq!(staging_residue(&root), 0);
        assert!(!shared(&root, &spoofed) && !shared(&root, &good));
    }

    #[test]
    fn a_damaged_saved_article_is_never_shown() {
        let dir = test_dir("damaged");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let image = png(10);
        save_article(
            &root,
            &article(6, 60, "<p>x</p>", &[&image]),
            &downloads(&dir.0, &[&image]),
            1,
        )
        .unwrap();
        let saved = saved_article_dir(&root, &key(6)).unwrap();

        let record = saved.join(RECORD_FILE);
        let original = fs::read(&record).unwrap();
        let mut flipped = original.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        fs::write(&record, &flipped).unwrap();
        assert!(matches!(
            open_saved_article(&root, &key(6)),
            Err(SavedArticleError::Damaged)
        ));
        fs::write(&record, &original).unwrap();

        // Moved under another page's name: the identity no longer matches.
        fs::rename(&saved, saved_article_dir(&root, &key(66)).unwrap()).unwrap();
        assert!(matches!(
            open_saved_article(&root, &key(66)),
            Err(SavedArticleError::Damaged)
        ));
        assert!(matches!(
            list_saved_articles(&root),
            Err(SavedArticleError::Damaged)
        ));
        fs::rename(saved_article_dir(&root, &key(66)).unwrap(), &saved).unwrap();

        // A damaged shared image is refused on read.
        fs::write(shared_path(&root, &image), png(11)).unwrap();
        assert!(read_saved_image(&root, &key(6), &hex_sha256(&image)).is_err());
    }

    #[test]
    fn interrupted_saves_are_reclaimed_like_interrupted_installs() {
        let dir = test_dir("reclaim");
        let root = dir.0.join("library");
        fs::create_dir_all(&root).unwrap();
        let image = png(12);
        save_article(
            &root,
            &article(3, 30, "<p>x</p>", &[&image]),
            &downloads(&dir.0, &[&image]),
            1,
        )
        .unwrap();
        // A crash between sharing images and publishing leaves a staged
        // tree and an image no one lists yet.
        let orphan = png(13);
        let staged = root.join("staging/install-saved-1-2-enwiki.8");
        fs::create_dir_all(staged.join(MEDIA_DIR)).unwrap();
        let orphan_path = shared_path(&root, &orphan);
        fs::create_dir_all(orphan_path.parent().unwrap()).unwrap();
        fs::write(orphan_path, &orphan).unwrap();
        let (removed, _) = crate::pack_install::reclaim_abandoned_staging(&root).unwrap();
        assert_eq!(removed, 1);
        assert!(!shared(&root, &orphan));
        assert!(shared(&root, &image));
        assert!(open_saved_article(&root, &key(3)).unwrap().is_some());
    }
}
