//! MOBPACK-004: filesystems that cannot store POSIX permissions.
//!
//! The store refuses databases and staging directories that other local
//! users could read, by checking permission bits. A FAT or exFAT volume (a
//! microSD card) has no permission bits: every file shows the same fixed
//! mode, so that check can only ever fail there. On Android the card is
//! reached through the platform's FUSE layer, which also keeps each app's
//! private folder closed to other apps. Only on such a filesystem are the
//! permission-bit checks skipped; everything else (links, symlinks, hashes,
//! identities) is checked as before.

use std::path::Path;

/// Linux `f_type` values (`linux/magic.h`).
#[cfg(unix)]
const MSDOS_SUPER_MAGIC: u64 = 0x4d44;
#[cfg(unix)]
const EXFAT_SUPER_MAGIC: u64 = 0x2011_bab0;
#[cfg(target_os = "android")]
const FUSE_SUPER_MAGIC: u64 = 0x6573_5546;

/// Whether `path` (an existing file or directory) is on a filesystem that
/// does not store POSIX permission bits.
pub fn permissions_unenforced(path: &Path) -> bool {
    #[cfg(unix)]
    {
        let Ok(stat) = rustix::fs::statfs(path) else {
            return false;
        };
        #[allow(clippy::unnecessary_cast)]
        let kind = stat.f_type as u64;
        let fat = kind == MSDOS_SUPER_MAGIC || kind == EXFAT_SUPER_MAGIC;
        #[cfg(target_os = "android")]
        let fat = fat || kind == FUSE_SUPER_MAGIC;
        fat
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// Whether `path` is on a filesystem whose file times cannot identify an
/// unchanged file: FAT and exFAT, and on Android the FUSE layer over a card.
/// There the kernel first reports a just-written file's times to the
/// nanosecond, then, once the cached attributes are refreshed from the card,
/// rounded ones (the change time to the second, the modification time even
/// a second earlier), though nothing changed. Seen on a Galaxy A54's exFAT
/// card (MOBPACK-004). Device, inode, link count and size still identify the
/// file there.
pub fn timestamps_unreliable(path: &Path) -> bool {
    permissions_unenforced(path)
}

/// Whether two metadata readings are of the same, unchanged regular file:
/// same device, inode, single link and size, and the same modification and
/// change times unless [`timestamps_unreliable`] holds for it (pass
/// `compare_times: false`).
pub fn same_file_identity(
    before: &std::fs::Metadata,
    after: &std::fs::Metadata,
    compare_times: bool,
) -> bool {
    if !before.is_file() || !after.is_file() || before.len() != after.len() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        before.dev() == after.dev()
            && before.ino() == after.ino()
            && before.nlink() == 1
            && after.nlink() == 1
            && (!compare_times
                || (before.mtime() == after.mtime()
                    && before.mtime_nsec() == after.mtime_nsec()
                    && before.ctime() == after.ctime()
                    && before.ctime_nsec() == after.ctime_nsec()))
    }
    #[cfg(not(unix))]
    {
        let _ = compare_times;
        before.modified().ok() == after.modified().ok()
            && before.created().ok() == after.created().ok()
    }
}

/// Whether `mode` lets other users write, on a filesystem that enforces it.
pub fn writable_by_others(mode: u32, path: &Path) -> bool {
    mode & 0o022 != 0 && !permissions_unenforced(path)
}

/// Whether `mode` lets group or other users in, on a filesystem that
/// enforces it.
pub fn shared_with_others(mode: u32, path: &Path) -> bool {
    mode & 0o077 != 0 && !permissions_unenforced(path)
}

/// Make a file's contents, or a directory's entries, durable.
///
/// On Windows a directory cannot be opened to flush it and NTFS journals
/// directory entries itself, so a directory is not flushed there; and
/// flushing a file needs a handle with write access (a read-only handle is
/// refused with `Access is denied`), so the file is opened for writing,
/// never truncated. A file Windows marks read-only cannot be opened that
/// way; its bytes were flushed when it was written, so it is skipped.
pub fn sync_path(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let meta = std::fs::metadata(path)?;
        if meta.is_dir() || meta.permissions().readonly() {
            return Ok(());
        }
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)?
            .sync_all()
    }
    #[cfg(not(windows))]
    {
        std::fs::File::open(path)?.sync_all()
    }
}

/// TRUST-003: whether a symlink found among a path's ancestors redirects it
/// somewhere the user did not choose. Only symlinks that the system itself
/// owns are allowed: on Unix, one owned by root that resolves to a directory,
/// such as macOS's `/tmp` and `/var` (to `/private/...`). Another user, or
/// a hostile pack, cannot create a root-owned symlink. On other platforms
/// every symlink, junction included, is refused.
pub fn untrusted_symlink(path: &Path, meta: &std::fs::Metadata) -> bool {
    if !meta.file_type().is_symlink() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        !(meta.uid() == 0 && std::fs::metadata(path).is_ok_and(|target| target.is_dir()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// Whether `path`, with its `symlink_metadata` `meta`, may stand as an
/// ancestor directory: a real directory, or a system-owned symlink to one
/// ([`untrusted_symlink`]).
pub fn safe_ancestor_dir(path: &Path, meta: &std::fs::Metadata) -> bool {
    meta.is_dir() || (meta.file_type().is_symlink() && !untrusted_symlink(path, meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_system_owned_symlinks_to_directories_are_trusted_ancestors() {
        let base = std::env::temp_dir().join(format!("fs-ancestor-{}", std::process::id()));
        let real = base.join("real");
        std::fs::create_dir_all(&real).unwrap();
        let meta = std::fs::symlink_metadata(&real).unwrap();
        assert!(safe_ancestor_dir(&real, &meta));
        assert!(!untrusted_symlink(&real, &meta));
        #[cfg(unix)]
        {
            // A symlink the user made is never trusted, even to a directory.
            let alias = base.join("alias");
            std::os::unix::fs::symlink(&real, &alias).unwrap();
            let meta = std::fs::symlink_metadata(&alias).unwrap();
            let by_root = {
                use std::os::unix::fs::MetadataExt;
                meta.uid() == 0
            };
            assert_eq!(untrusted_symlink(&alias, &meta), !by_root);
            assert_eq!(safe_ancestor_dir(&alias, &meta), by_root);
            // macOS's /tmp is a root-owned symlink to /private/tmp.
            if cfg!(target_os = "macos") {
                let tmp = Path::new("/tmp");
                assert!(safe_ancestor_dir(
                    tmp,
                    &std::fs::symlink_metadata(tmp).unwrap()
                ));
            }
        }
        let file = base.join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(!safe_ancestor_dir(
            &file,
            &std::fs::symlink_metadata(&file).unwrap()
        ));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn ordinary_temporary_storage_enforces_permissions() {
        // The development and CI machines keep temp files on ext4, btrfs,
        // xfs, tmpfs or APFS, all of which store permission bits.
        assert!(!permissions_unenforced(&std::env::temp_dir()));
        assert!(shared_with_others(0o644, &std::env::temp_dir()));
        assert!(!shared_with_others(0o600, &std::env::temp_dir()));
        assert!(writable_by_others(0o664, &std::env::temp_dir()));
        assert!(!writable_by_others(0o644, &std::env::temp_dir()));
    }
}
