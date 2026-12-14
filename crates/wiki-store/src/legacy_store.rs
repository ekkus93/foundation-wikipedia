//! REM-001: removing the store from before ADR 0012 without touching the
//! articles saved one at a time (UX-004).
//!
//! The old store and saved articles share a root: saving still uses the
//! `staging/` area, the `snapshots/` layout (left empty) and the shared
//! image directories (`shared-images/`, legacy flat `media/`). So those
//! names are not evidence of old packs, and they must never be deleted
//! wholesale. What only the old store wrote — its pointer files, verified
//! download cache and the snapshots themselves — is deleted outright; old
//! images are then freed by the ownership-checked collection, which keeps
//! every image a saved article lists and deletes nothing if any owner's
//! index cannot be read.
//!
//! The whole removal holds the exclusive media lease, the same lock a save
//! takes to share and publish its images, so a save running at the same
//! time is either published before the collection reads owners or shares
//! its images after it. A mark in `staging/` records a removal that has
//! not finished; it keeps the old store offered for removal until a retry
//! completes, even after the snapshots themselves are gone.

use std::fs;
use std::io;
use std::path::Path;

use wiki_pack_format::filesystem::sync_path;

use crate::pack_install::create_private_dir;
use crate::saved_articles::SAVE_STAGING_PREFIXES;
use crate::shared_media::{
    collect_unlisted_media_leased, exclusive_lease, legacy_media_dir, owe_collection,
    shared_media_dir,
};

/// Entries only the old store wrote in the data directory.
const OLD_ONLY_ENTRIES: [&str; 5] = [
    "current",
    ".current.orphan.tmp",
    ".previous.orphan.tmp",
    "verified",
    "downloads",
];
/// The old store's installed packs; saving leaves this directory empty.
const SNAPSHOTS: &str = "snapshots";
const STAGING: &str = "staging";
/// The mark of a removal that has not finished, in `staging/`.
const REMOVAL_MARK: &str = ".legacy-removal";

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Whether old packs, or the unfinished removal of them, are on disk.
/// Cheap: it reads only a few names. A saved-only library is not reported.
pub fn legacy_store_present(root: &Path) -> bool {
    OLD_ONLY_ENTRIES.iter().any(|name| exists(&root.join(name)))
        || exists(&root.join(STAGING).join(REMOVAL_MARK))
        || match fs::read_dir(root.join(SNAPSHOTS)) {
            Ok(mut entries) => entries.next().is_some(),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        }
}

fn remove_entry(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Whether a `staging/` entry is residue of an old pack install or removal.
/// A save's entries are never residue: a save may be staging or
/// downloading right now, outside the lease.
fn old_staging_residue(name: &str) -> bool {
    (name.starts_with("install-")
        || name.starts_with("remove-")
        || name.starts_with(".wpack-spool-"))
        && !SAVE_STAGING_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Remove an empty directory; a non-empty one is kept.
fn remove_if_empty(path: &Path) -> io::Result<bool> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) if exists(path) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Delete the old store: its packs, their staging residue and every image
/// no saved article lists. Saved articles, their images and anything else
/// in `root` are kept. It can be stopped and run again; an unreadable saved
/// article's image index stops it before any image is deleted.
pub fn remove_legacy_store(root: &Path) -> io::Result<()> {
    if !legacy_store_present(root) {
        return Ok(());
    }
    let lease = exclusive_lease(root)?;
    let staging = root.join(STAGING);
    create_private_dir(&staging)?;
    let mark = staging.join(REMOVAL_MARK);
    if !exists(&mark) {
        fs::File::create(&mark)?.sync_all()?;
        sync_path(&staging)?;
    }
    // Deleting the snapshots leaves their images unlisted.
    owe_collection(root, &lease)?;
    for name in OLD_ONLY_ENTRIES {
        remove_entry(&root.join(name))?;
    }
    let snapshots = root.join(SNAPSHOTS);
    if let Ok(entries) = fs::read_dir(&snapshots) {
        for entry in entries {
            remove_entry(&entry?.path())?;
        }
        sync_path(&snapshots)?;
    }
    for entry in fs::read_dir(&staging)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(old_staging_residue) {
            remove_entry(&entry.path())?;
        }
    }
    // Keeps every image a saved article lists; fails, deleting nothing, if
    // any index cannot be read.
    collect_unlisted_media_leased(root, &lease)?;
    let shared = shared_media_dir(root);
    if let Ok(prefixes) = fs::read_dir(&shared) {
        for prefix in prefixes {
            remove_if_empty(&prefix?.path())?;
        }
        remove_if_empty(&shared)?;
    }
    remove_if_empty(&legacy_media_dir(root))?;
    // Saving makes it again when it needs it.
    remove_if_empty(&snapshots)?;
    fs::remove_file(&mark)?;
    sync_path(&staging)?;
    sync_path(root)?;
    Ok(())
}

/// Bytes of `path`'s tree, reading at most `budget` more entries.
fn tree_bytes(path: &Path, budget: &mut usize) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        total += tree_bytes(&entry.path(), budget);
    }
    total
}

/// About how many bytes [`remove_legacy_store`] would free, reading at most
/// `budget` directory entries: the old store's own entries and staging
/// residue, and shared images no saved article lists. Zero for a library
/// with no old packs, so saved articles are never counted as old packs. If
/// a saved article's image list cannot be read, no shared image is counted.
pub fn legacy_store_bytes(root: &Path, mut budget: usize) -> u64 {
    if !legacy_store_present(root) {
        return 0;
    }
    let budget = &mut budget;
    let mut total: u64 = OLD_ONLY_ENTRIES
        .iter()
        .map(|name| tree_bytes(&root.join(name), budget))
        .sum();
    total += tree_bytes(&root.join(SNAPSHOTS), budget);
    if let Ok(entries) = fs::read_dir(root.join(STAGING)) {
        for entry in entries.flatten() {
            if entry.file_name().to_str().is_some_and(old_staging_residue) {
                total += tree_bytes(&entry.path(), budget);
            }
        }
    }
    let mut saved = std::collections::BTreeSet::new();
    if crate::shared_media::listed_in(&root.join(crate::saved_articles::SAVED_DIR), &mut saved)
        .is_err()
    {
        return total;
    }
    let shared = shared_media_dir(root);
    let mut dirs = vec![legacy_media_dir(root)];
    if let Ok(prefixes) = fs::read_dir(&shared) {
        dirs.extend(prefixes.flatten().map(|prefix| prefix.path()));
    }
    for dir in dirs {
        let Ok(images) = fs::read_dir(&dir) else {
            continue;
        };
        for image in images.flatten() {
            if *budget == 0 {
                return total;
            }
            *budget -= 1;
            let owned = image
                .file_name()
                .to_str()
                .is_some_and(|name| saved.contains(name));
            if !owned {
                total += image.metadata().map(|meta| meta.len()).unwrap_or(0);
            }
        }
    }
    total
}
