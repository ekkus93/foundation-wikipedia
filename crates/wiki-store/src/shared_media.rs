//! MOBPACK-002: images shared between installed packs.
//!
//! Each installed pack keeps its verified `media/index.json`, but the image
//! bytes live once, by SHA-256, in the library's `media/` directory. An
//! image another pack already installed is not stored again, and removing a
//! pack deletes only the images no remaining pack lists.
//!
//! Who owns an image is never recorded separately: it is read from the
//! installed snapshots' own media indexes, so there is no count that a
//! crash could leave wrong. The worst a crash can leave is an image no pack
//! lists, which the next collection removes. A collection reads every
//! shared image's name, which on a phone's card takes many seconds, so it
//! does not run at every start: only when staging residue shows an
//! interrupted install or removal, or when the owed mark (`staging/
//! .collection-owed`) is there. That mark is set, under the lease, before
//! any step that may leave an image unlisted, and only a finished
//! collection clears it (or the install that set it, once the snapshot
//! listing its images is published). Moving images in and
//! collecting them both hold the library's exclusive media lease (an OS
//! lock, released if the process dies), so a collection never runs while
//! an install is sharing images it has not yet published. Readers take no
//! lease: an image a published pack lists is never collected.
//!
//! Packs installed before sharing keep their own `media/` copies; reads
//! look there first.
//!
//! Individually saved articles (UX-004, `saved/<name>/`) own images the same
//! way: each keeps a `media/index.json`, and an image one of them lists is
//! never collected, even when no pack lists it.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use wiki_pack_format::filesystem::sync_path;

use sha2::{Digest, Sha256};
use wiki_pack_format::manifest::Object;

use crate::media_lease::{MediaLease, MediaLeaseCoordinator};
use crate::pack_media::{
    is_media_object, parse_media_index, MAX_PACK_IMAGE_BYTES, MEDIA_DIR, MEDIA_INDEX_OBJECT,
};

/// Most bytes of a snapshot's media index read when collecting.
const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;

/// The library's shared image directory.
pub fn shared_media_dir(root: &Path) -> PathBuf {
    root.join(MEDIA_DIR)
}

/// The directories whose entries each own images through their own
/// `media/index.json`: installed snapshots and saved articles.
pub(crate) const OWNER_DIRS: [&str; 2] = ["snapshots", crate::saved_articles::SAVED_DIR];

/// The shared copy of an image for a snapshot at `root/snapshots/<id>` (or a
/// saved article at `root/saved/<name>`), or `None` if `snapshot` is not
/// laid out that way.
pub(crate) fn shared_image_path(snapshot: &Path, sha256: &str) -> Option<PathBuf> {
    let snapshots = snapshot.parent()?;
    if !OWNER_DIRS
        .iter()
        .any(|dir| snapshots.file_name() == Some(dir.as_ref()))
    {
        return None;
    }
    Some(shared_media_dir(snapshots.parent()?).join(sha256))
}

/// The mark that a collection is owed, in the private staging area.
const COLLECTION_OWED: &str = ".collection-owed";

fn owed_mark(root: &Path) -> PathBuf {
    root.join("staging").join(COLLECTION_OWED)
}

/// Whether a step that may have left images unlisted has not been followed
/// by a finished collection.
pub fn collection_owed(root: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(owed_mark(root)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Record, durably and under the exclusive media lease, that a collection
/// is owed. Returns whether it already was.
pub(crate) fn owe_collection(root: &Path, _lease: &MediaLease) -> io::Result<bool> {
    if collection_owed(root)? {
        return Ok(true);
    }
    let mark = owed_mark(root);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&mark)?
        .sync_all()?;
    sync_path(&root.join("staging"))?;
    Ok(false)
}

/// Clear the owed mark, under the exclusive media lease, once nothing is
/// left unlisted.
pub(crate) fn settle_collection(root: &Path, _lease: &MediaLease) -> io::Result<()> {
    match fs::remove_file(owed_mark(root)) {
        Ok(()) => sync_path(&root.join("staging")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn exclusive_lease(root: &Path) -> io::Result<MediaLease> {
    MediaLeaseCoordinator::new(root)
        .acquire_exclusive()
        .map_err(|error| io::Error::other(format!("media lease: {error:?}")))
}

fn sha256_name(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `path` is a regular file (not a link) of `bytes` bytes whose
/// content hashes to `sha256`.
fn holds(path: &Path, sha256: &str, bytes: u64) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() && metadata.len() == bytes => {}
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    }
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?.take(MAX_PACK_IMAGE_BYTES + 1);
    io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()) == sha256)
}

fn real_directory(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        result => result?,
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_dir() {
        return Err(io::Error::other("the shared media path is not a directory"));
    }
    Ok(())
}

/// Move a verified staged pack's images into the shared directory; the
/// caller holds the exclusive media lease until the pack is published. An
/// image already shared with the same verified bytes is dropped from the
/// staged tree; a damaged shared copy is replaced. Returns the bytes not
/// stored again because another pack already had them.
pub(crate) fn share_staged_media(
    root: &Path,
    staged: &Path,
    objects: &[Object],
    sync: &mut impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<u64> {
    let images: Vec<&Object> = objects
        .iter()
        .filter(|object| is_media_object(&object.path) && object.path != MEDIA_INDEX_OBJECT)
        .collect();
    if images.is_empty() {
        return Ok(0);
    }
    let shared = shared_media_dir(root);
    real_directory(&shared)?;
    let mut already = 0u64;
    for object in images {
        let sha256 = object.sha256.to_ascii_lowercase();
        let staged_file = staged.join(&object.path);
        let shared_file = shared.join(&sha256);
        if holds(&shared_file, &sha256, object.bytes)? {
            fs::remove_file(&staged_file)?;
            already += object.bytes;
        } else {
            fs::rename(&staged_file, &shared_file)?;
        }
    }
    sync(&shared)?;
    sync(&staged.join(MEDIA_DIR))?;
    Ok(already)
}

/// Every image the installed snapshots and saved articles list. Fails if
/// any index cannot be read, so nothing is collected on a guess.
fn listed_images(root: &Path) -> io::Result<BTreeSet<String>> {
    let mut listed = BTreeSet::new();
    for dir in OWNER_DIRS {
        listed_in(&root.join(dir), &mut listed)?;
    }
    Ok(listed)
}

fn listed_in(owners: &Path, listed: &mut BTreeSet<String>) -> io::Result<()> {
    let entries = match fs::read_dir(owners) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let index = entry.path().join(MEDIA_INDEX_OBJECT);
        let bytes = match File::open(&index) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_INDEX_BYTES + 1).read_to_end(&mut bytes)?;
                bytes
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err(io::Error::other("a media index is too large"));
        }
        let images = parse_media_index(&bytes)
            .map_err(|error| io::Error::other(format!("a media index: {error:?}")))?;
        listed.extend(images.into_iter().map(|image| image.sha256));
    }
    Ok(())
}

/// Delete shared images no installed snapshot lists, under the exclusive
/// media lease. Files that are not named by a SHA-256 are left alone.
/// Returns how many images were deleted.
pub fn collect_unlisted_media(root: &Path) -> io::Result<usize> {
    let shared = shared_media_dir(root);
    if fs::symlink_metadata(&shared).is_err() {
        return Ok(0);
    }
    let lease = exclusive_lease(root)?;
    collect_unlisted_media_leased(root, &lease)
}

/// [`collect_unlisted_media`] for a caller already holding the exclusive
/// media lease. A finished collection clears the owed mark.
pub(crate) fn collect_unlisted_media_leased(root: &Path, lease: &MediaLease) -> io::Result<usize> {
    let shared = shared_media_dir(root);
    match fs::symlink_metadata(&shared) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => return Err(io::Error::other("the shared media path is not a directory")),
        // No image was ever shared, so none can be unlisted.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            settle_collection(root, lease)?;
            return Ok(0);
        }
        Err(error) => return Err(error),
    }
    let listed = listed_images(root)?;
    let mut removed = 0;
    for entry in fs::read_dir(&shared)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if sha256_name(name) && !listed.contains(name) && !entry.file_type()?.is_dir() {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    if removed > 0 {
        sync_path(&shared)?;
    }
    settle_collection(root, lease)?;
    Ok(removed)
}
