//! MOBPACK-002: images shared between installed packs.
//!
//! Each installed pack keeps its verified `media/index.json`, but the image
//! bytes live once, by SHA-256, in the library's `shared-images/` directory,
//! fanned out by the hash's first two hex digits (`shared-images/ab/ab…`).
//! An image another pack already installed is not stored again, and removing
//! a pack deletes only the images no remaining pack lists.
//!
//! Libraries from before the fan-out kept every shared image in one flat
//! `media/` directory. On a phone's exFAT card behind Android's FUSE layer,
//! every lookup in a directory scans its whole listing, so with about
//! 110,000 images (seen on the A54, 2026-12-11) filing one image took about
//! a fifth of a second. Reads still fall back to that legacy directory, and
//! [`migrate_legacy_media`] moves its images into the fan-out a batch at a
//! time, removing the directory once it is empty. Installs only look for an
//! existing copy in the fan-out: an image still waiting in the legacy
//! directory may be stored twice until the migration finds the second copy
//! and removes the legacy one.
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
//! listing its images is published). Moving images in, migrating them and
//! collecting them all hold the library's exclusive media lease (an OS
//! lock, released if the process dies), so a collection never runs while
//! an install is sharing images it has not yet published. Within one
//! process they first queue on [`MEDIA_WRITERS`], so a long migration batch
//! makes an install wait rather than time out on the lease. Readers take no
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
use std::sync::{Mutex, MutexGuard};
use wiki_pack_format::filesystem::sync_path;

use sha2::{Digest, Sha256};
use wiki_pack_format::manifest::Object;

use crate::media_lease::{MediaLease, MediaLeaseCoordinator};
use crate::pack_media::{
    is_media_object, parse_media_index, MAX_PACK_IMAGE_BYTES, MEDIA_DIR, MEDIA_INDEX_OBJECT,
};

/// Most bytes of a snapshot's media index read when collecting.
const MAX_INDEX_BYTES: u64 = 16 * 1024 * 1024;

/// The library's shared image directory, fanned out by hash prefix.
pub const SHARED_IMAGES_DIR: &str = "shared-images";

/// The library's shared image directory.
pub fn shared_media_dir(root: &Path) -> PathBuf {
    root.join(SHARED_IMAGES_DIR)
}

/// The flat shared image directory of libraries from before the fan-out.
pub fn legacy_media_dir(root: &Path) -> PathBuf {
    root.join(MEDIA_DIR)
}

/// Where the shared copy of the image `sha256` (a checked SHA-256 name)
/// belongs: `shared/<first two hex digits>/<sha256>`.
fn fanned_out(shared: &Path, sha256: &str) -> PathBuf {
    shared.join(&sha256[..2]).join(sha256)
}

/// Whether a shared image directory, new or legacy, exists.
pub(crate) fn any_shared_media(root: &Path) -> bool {
    fs::symlink_metadata(shared_media_dir(root)).is_ok()
        || fs::symlink_metadata(legacy_media_dir(root)).is_ok()
}

/// In-process queue in front of the exclusive media lease.
static MEDIA_WRITERS: Mutex<()> = Mutex::new(());

/// The exclusive media lease, held with this process's writer queue.
pub(crate) struct ExclusiveMedia {
    _lease: MediaLease,
    _queue: MutexGuard<'static, ()>,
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
    if !sha256_name(sha256) {
        return None;
    }
    let root = snapshots.parent()?;
    let fanned = fanned_out(&shared_media_dir(root), sha256);
    if fs::symlink_metadata(&fanned).is_ok() {
        return Some(fanned);
    }
    let legacy = legacy_media_dir(root).join(sha256);
    if fs::symlink_metadata(&legacy).is_ok() {
        return Some(legacy);
    }
    Some(fanned)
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
pub(crate) fn owe_collection(root: &Path, _lease: &ExclusiveMedia) -> io::Result<bool> {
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
pub(crate) fn settle_collection(root: &Path, _lease: &ExclusiveMedia) -> io::Result<()> {
    match fs::remove_file(owed_mark(root)) {
        Ok(()) => sync_path(&root.join("staging")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(crate) fn exclusive_lease(root: &Path) -> io::Result<ExclusiveMedia> {
    // A panic while holding the queue leaves nothing half-done that the
    // lease does not already cover, so a poisoned queue is still usable.
    let queue = MEDIA_WRITERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let lease = MediaLeaseCoordinator::new(root)
        .acquire_exclusive()
        .map_err(|error| io::Error::other(format!("media lease: {error:?}")))?;
    Ok(ExclusiveMedia {
        _lease: lease,
        _queue: queue,
    })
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
    let mut touched = BTreeSet::new();
    for object in images {
        let sha256 = object.sha256.to_ascii_lowercase();
        if !sha256_name(&sha256) {
            return Err(io::Error::other("an image is not named by its SHA-256"));
        }
        let staged_file = staged.join(&object.path);
        let shared_file = fanned_out(&shared, &sha256);
        if holds(&shared_file, &sha256, object.bytes)? {
            fs::remove_file(&staged_file)?;
            already += object.bytes;
        } else {
            let prefix = shared.join(&sha256[..2]);
            if touched.insert(prefix.clone()) {
                real_directory(&prefix)?;
            }
            fs::rename(&staged_file, &shared_file)?;
        }
    }
    for prefix in &touched {
        sync(prefix)?;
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

pub(crate) fn listed_in(owners: &Path, listed: &mut BTreeSet<String>) -> io::Result<()> {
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
    if !any_shared_media(root) {
        return Ok(0);
    }
    let lease = exclusive_lease(root)?;
    collect_unlisted_media_leased(root, &lease)
}

/// [`collect_unlisted_media`] for a caller already holding the exclusive
/// media lease. A finished collection clears the owed mark.
pub(crate) fn collect_unlisted_media_leased(
    root: &Path,
    lease: &ExclusiveMedia,
) -> io::Result<usize> {
    let shared = shared_media_dir(root);
    let legacy = legacy_media_dir(root);
    let mut dirs = Vec::new();
    for dir in [&shared, &legacy] {
        match fs::symlink_metadata(dir) {
            Ok(meta) if meta.file_type().is_dir() => dirs.push(dir.clone()),
            Ok(_) => return Err(io::Error::other("a shared media path is not a directory")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    // No image was ever shared, so none can be unlisted.
    if dirs.is_empty() {
        settle_collection(root, lease)?;
        return Ok(0);
    }
    let listed = listed_images(root)?;
    let mut removed = 0;
    if fs::symlink_metadata(&shared).is_ok() {
        for entry in fs::read_dir(&shared)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.len() == 2 && sha256_prefix(name) && entry.file_type()?.is_dir() {
                removed += collect_in(&entry.path(), &listed)?;
            }
        }
    }
    if fs::symlink_metadata(&legacy).is_ok() {
        removed += collect_in(&legacy, &listed)?;
    }
    settle_collection(root, lease)?;
    Ok(removed)
}

/// Delete the images directly in `dir` that no owner lists.
fn collect_in(dir: &Path, listed: &BTreeSet<String>) -> io::Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if sha256_name(name) && !listed.contains(name) && !entry.file_type()?.is_dir() {
            fs::remove_file(entry.path())?;
            removed += 1;
        }
    }
    if removed > 0 {
        sync_path(dir)?;
    }
    Ok(removed)
}

fn sha256_prefix(name: &str) -> bool {
    name.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Images [`migrate_legacy_media`] moves under one hold of the lease.
const MIGRATION_BATCH: usize = 64;

/// What one pass of [`migrate_legacy_media`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaMigration {
    /// Images moved from the legacy directory into the fan-out.
    pub moved: usize,
    /// Legacy copies removed because the fan-out already held the image.
    pub duplicates: usize,
    /// Whether the legacy directory is gone (or never existed).
    pub finished: bool,
}

/// Move the shared images of the legacy flat `media/` directory into the
/// fan-out, [`MIGRATION_BATCH`] at a time under the exclusive media lease
/// (released between batches, so an install can file its images in
/// between). An image the fan-out already holds intact is not moved again;
/// its legacy copy is removed. No image is otherwise deleted, and a pass
/// can stop at any point (`keep_going` is asked between batches) and resume
/// later. When a pass finds no image left, the legacy directory is removed
/// if it is empty. Files that are not named by a SHA-256 are left alone.
pub fn migrate_legacy_media(
    root: &Path,
    mut keep_going: impl FnMut(&MediaMigration) -> bool,
) -> io::Result<MediaMigration> {
    let legacy = legacy_media_dir(root);
    let mut done = MediaMigration::default();
    match fs::symlink_metadata(&legacy) {
        Ok(meta) if meta.file_type().is_dir() => {}
        Ok(_) => return Err(io::Error::other("the legacy media path is not a directory")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            done.finished = true;
            return Ok(done);
        }
        Err(error) => return Err(error),
    }
    let shared = shared_media_dir(root);
    let mut entries = fs::read_dir(&legacy)?;
    let mut left = false;
    loop {
        if !keep_going(&done) {
            return Ok(done);
        }
        let mut batch = Vec::with_capacity(MIGRATION_BATCH);
        for entry in entries.by_ref() {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                left = true;
                continue;
            };
            if sha256_name(name) && entry.file_type()?.is_file() {
                batch.push(name.to_owned());
                if batch.len() == MIGRATION_BATCH {
                    break;
                }
            } else {
                left = true;
            }
        }
        if batch.is_empty() {
            break;
        }
        let _lease = exclusive_lease(root)?;
        real_directory(&shared)?;
        let mut touched = BTreeSet::new();
        for name in &batch {
            let from = legacy.join(name);
            let bytes = match fs::symlink_metadata(&from) {
                Ok(meta) => meta.len(),
                // Collected or moved since it was listed.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let to = fanned_out(&shared, name);
            if holds(&to, name, bytes)? {
                fs::remove_file(&from)?;
                done.duplicates += 1;
                continue;
            }
            let prefix = shared.join(&name[..2]);
            if touched.insert(prefix.clone()) {
                real_directory(&prefix)?;
            }
            // A damaged or partial fan-out copy is replaced by the legacy
            // one (readers check every image's hash either way).
            match fs::remove_file(&to) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            fs::rename(&from, &to)?;
            done.moved += 1;
        }
        for prefix in &touched {
            sync_path(prefix)?;
        }
        sync_path(&shared)?;
        sync_path(&legacy)?;
    }
    if !left {
        // Removed only when empty: a file this pass did not see stays.
        if fs::remove_dir(&legacy).is_ok() {
            sync_path(root)?;
            done.finished = true;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_media::{encode_media_index, PackImage};

    struct TestDir(PathBuf);

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn test_root(name: &str) -> TestDir {
        let dir = std::env::temp_dir().join(format!(
            "wiki-shared-media-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("staging")).unwrap();
        TestDir(dir)
    }

    fn image(n: usize) -> Vec<u8> {
        format!("image bytes {n}").into_bytes()
    }

    fn sha(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    /// A snapshot `snapshots/<id>` whose media index lists `images`.
    fn snapshot_listing(root: &Path, id: &str, images: &[Vec<u8>]) -> PathBuf {
        let snapshot = root.join("snapshots").join(id);
        fs::create_dir_all(snapshot.join(MEDIA_DIR)).unwrap();
        let listed: Vec<PackImage> = images
            .iter()
            .map(|bytes| PackImage {
                sha256: sha(bytes),
                mime: "image/png".into(),
                bytes: bytes.len() as u64,
            })
            .collect();
        fs::write(
            snapshot.join(MEDIA_INDEX_OBJECT),
            encode_media_index(&listed).unwrap(),
        )
        .unwrap();
        snapshot
    }

    fn write_legacy(root: &Path, bytes: &[u8]) -> PathBuf {
        let path = legacy_media_dir(root).join(sha(bytes));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn fanned(root: &Path, bytes: &[u8]) -> PathBuf {
        fanned_out(&shared_media_dir(root), &sha(bytes))
    }

    /// A library from before the fan-out still reads its images, and the
    /// migration moves them into the fan-out, then removes the empty legacy
    /// directory; reads follow the image to its new place.
    #[test]
    fn legacy_images_are_read_in_place_and_then_migrated_into_the_fan_out() {
        let dir = test_root("migrate");
        let root = &dir.0;
        let images: Vec<Vec<u8>> = (0..200).map(image).collect();
        let snapshot = snapshot_listing(root, "pack-a", &images);
        for bytes in &images {
            write_legacy(root, bytes);
        }
        let first = sha(&images[0]);
        assert_eq!(
            shared_image_path(&snapshot, &first),
            Some(legacy_media_dir(root).join(&first))
        );

        let done = migrate_legacy_media(root, |_| true).unwrap();
        assert_eq!(
            done,
            MediaMigration {
                moved: 200,
                duplicates: 0,
                finished: true
            }
        );
        assert!(fs::symlink_metadata(legacy_media_dir(root)).is_err());
        for bytes in &images {
            assert_eq!(fs::read(fanned(root, bytes)).unwrap(), *bytes);
        }
        assert_eq!(
            shared_image_path(&snapshot, &first),
            Some(fanned(root, &images[0]))
        );
        // Nothing left to do: a second pass is a no-op.
        assert_eq!(
            migrate_legacy_media(root, |_| true).unwrap(),
            MediaMigration {
                moved: 0,
                duplicates: 0,
                finished: true
            }
        );
    }

    /// A stopped migration loses nothing and resumes where it stopped; a
    /// legacy copy of an image the fan-out already holds is removed rather
    /// than moved, a damaged fan-out copy is replaced, and files that are
    /// not images keep the legacy directory in place.
    #[test]
    fn a_stopped_migration_resumes_and_settles_duplicates_and_damage() {
        let dir = test_root("resume");
        let root = &dir.0;
        let images: Vec<Vec<u8>> = (0..150).map(image).collect();
        for bytes in &images {
            write_legacy(root, bytes);
        }
        // Stored twice: once by a newer install in the fan-out.
        let twice = fanned(root, &images[1]);
        fs::create_dir_all(twice.parent().unwrap()).unwrap();
        fs::write(&twice, &images[1]).unwrap();
        // A damaged fan-out copy.
        let damaged = fanned(root, &images[2]);
        fs::create_dir_all(damaged.parent().unwrap()).unwrap();
        fs::write(&damaged, b"not the image").unwrap();

        let mut batches = 0;
        let stopped = migrate_legacy_media(root, |_| {
            batches += 1;
            batches <= 1
        })
        .unwrap();
        assert!(!stopped.finished);
        assert_eq!(stopped.moved + stopped.duplicates, MIGRATION_BATCH);

        fs::write(legacy_media_dir(root).join("notes.txt"), b"kept").unwrap();
        let rest = migrate_legacy_media(root, |_| true).unwrap();
        assert_eq!(stopped.moved + rest.moved, 149);
        assert_eq!(stopped.duplicates + rest.duplicates, 1);
        // Not an image, so the legacy directory stays, holding only it.
        assert!(!rest.finished);
        let left: Vec<_> = fs::read_dir(legacy_media_dir(root))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("notes.txt")]);
        for bytes in &images {
            assert_eq!(fs::read(fanned(root, bytes)).unwrap(), *bytes);
        }
    }

    /// A collection reaches images in both layouts and keeps every image an
    /// owner lists.
    #[test]
    fn a_collection_removes_unlisted_images_in_both_layouts() {
        let dir = test_root("collect");
        let root = &dir.0;
        let (kept_old, kept_new, gone_old, gone_new) = (image(1), image(2), image(3), image(4));
        snapshot_listing(root, "pack-a", &[kept_old.clone(), kept_new.clone()]);
        write_legacy(root, &kept_old);
        write_legacy(root, &gone_old);
        for bytes in [&kept_new, &gone_new] {
            let path = fanned(root, bytes);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        assert_eq!(collect_unlisted_media(root).unwrap(), 2);
        assert!(legacy_media_dir(root).join(sha(&kept_old)).exists());
        assert!(fanned(root, &kept_new).exists());
        assert!(!legacy_media_dir(root).join(sha(&gone_old)).exists());
        assert!(!fanned(root, &gone_new).exists());
    }

    /// The A54 library that prompted the fan-out had about 110,000 images in
    /// one directory. A large legacy directory (kept to 5,000 so the test is
    /// quick) migrates completely, and afterwards no fan-out directory holds
    /// more than a small share of the images.
    #[test]
    fn a_large_legacy_directory_spreads_across_the_fan_out() {
        let dir = test_root("large");
        let root = &dir.0;
        let count = 5_000;
        for n in 0..count {
            write_legacy(root, &image(n));
        }
        let done = migrate_legacy_media(root, |_| true).unwrap();
        assert_eq!(done.moved, count);
        assert!(done.finished);
        let mut largest = 0;
        let mut total = 0;
        for entry in fs::read_dir(shared_media_dir(root)).unwrap() {
            let files = fs::read_dir(entry.unwrap().path()).unwrap().count();
            largest = largest.max(files);
            total += files;
        }
        assert_eq!(total, count);
        // 256 directories: about 20 each; far from one directory of all.
        assert!(largest < 60, "largest fan-out directory holds {largest}");
    }
}
