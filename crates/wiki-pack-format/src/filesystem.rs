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

/// Whether `mode` lets other users write, on a filesystem that enforces it.
pub fn writable_by_others(mode: u32, path: &Path) -> bool {
    mode & 0o022 != 0 && !permissions_unenforced(path)
}

/// Whether `mode` lets group or other users in, on a filesystem that
/// enforces it.
pub fn shared_with_others(mode: u32, path: &Path) -> bool {
    mode & 0o077 != 0 && !permissions_unenforced(path)
}

#[cfg(test)]
mod tests {
    use super::*;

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
