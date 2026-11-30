//! One-time move of the app data directory after the identifier rename from
//! `org.foundation.wikipedia` to `org.foundationlibrary.reader`. Nothing is
//! ever copied or deleted: the old directory is renamed in place or left
//! alone.

use std::path::Path;

/// The pre-rename identifier, used only as the migration source name.
pub(crate) const LEGACY_IDENTIFIER: &str = "org.foundation.wikipedia";

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Migration {
    Migrated,
    /// Nothing to do or deliberately refused; the old data was not touched.
    Skipped(&'static str),
    /// The rename failed; the old data is still in place.
    Failed,
}

fn is_empty_dir(path: &Path) -> bool {
    std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

/// Rename `old` to `new` only when `old` is a real directory (not a symlink
/// or file) and `new` is absent or an empty directory.
pub(crate) fn migrate_dir(old: &Path, new: &Path) -> Migration {
    let Ok(old_meta) = std::fs::symlink_metadata(old) else {
        return Migration::Skipped("old directory missing");
    };
    if !old_meta.file_type().is_dir() {
        return Migration::Skipped("old path is not a plain directory");
    }
    match std::fs::symlink_metadata(new) {
        Ok(meta) => {
            if !meta.file_type().is_dir() || !is_empty_dir(new) {
                return Migration::Skipped("new directory already in use");
            }
            // An empty directory blocks rename on some platforms; remove only
            // that empty directory (remove_dir fails if it is not empty).
            if std::fs::remove_dir(new).is_err() {
                return Migration::Skipped("new directory already in use");
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Migration::Skipped("new directory not readable"),
    }
    match std::fs::rename(old, new) {
        Ok(()) => Migration::Migrated,
        Err(_) => Migration::Failed,
    }
}

/// Derive the legacy sibling of the current app data directory and migrate.
pub(crate) fn migrate_app_data(current: &Path) -> Migration {
    match current.parent() {
        Some(parent) => migrate_dir(&parent.join(LEGACY_IDENTIFIER), current),
        None => Migration::Skipped("no parent directory"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fl-migrate-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_old_to_missing_new() {
        let root = scratch("ok");
        let old = root.join(LEGACY_IDENTIFIER);
        fs::create_dir_all(old.join("offline-library")).unwrap();
        fs::write(old.join("user-state.sqlite"), b"data").unwrap();
        let new = root.join("org.foundationlibrary.reader");
        assert_eq!(migrate_app_data(&new), Migration::Migrated);
        assert!(!old.exists());
        assert_eq!(fs::read(new.join("user-state.sqlite")).unwrap(), b"data");
        // Second run is a no-op.
        assert!(matches!(migrate_app_data(&new), Migration::Skipped(_)));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn migrates_over_an_empty_new_directory() {
        let root = scratch("empty");
        let old = root.join(LEGACY_IDENTIFIER);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("f"), b"1").unwrap();
        let new = root.join("new");
        fs::create_dir_all(&new).unwrap();
        assert_eq!(migrate_dir(&old, &new), Migration::Migrated);
        assert_eq!(fs::read(new.join("f")).unwrap(), b"1");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn populated_new_directory_is_never_touched() {
        let root = scratch("populated");
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("a"), b"old").unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("b"), b"new").unwrap();
        assert!(matches!(migrate_dir(&old, &new), Migration::Skipped(_)));
        assert_eq!(fs::read(old.join("a")).unwrap(), b"old");
        assert_eq!(fs::read(new.join("b")).unwrap(), b"new");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn missing_old_is_a_no_op() {
        let root = scratch("missing");
        let new = root.join("new");
        assert!(matches!(
            migrate_dir(&root.join("old"), &new),
            Migration::Skipped(_)
        ));
        assert!(!new.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn old_file_is_refused() {
        let root = scratch("file");
        let old = root.join("old");
        fs::write(&old, b"x").unwrap();
        let new = root.join("new");
        assert!(matches!(migrate_dir(&old, &new), Migration::Skipped(_)));
        assert!(old.is_file() && !new.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn old_symlink_is_refused() {
        let root = scratch("symlink");
        let target = root.join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("f"), b"x").unwrap();
        let old = root.join("old");
        std::os::unix::fs::symlink(&target, &old).unwrap();
        let new = root.join("new");
        assert!(matches!(migrate_dir(&old, &new), Migration::Skipped(_)));
        assert!(fs::symlink_metadata(&old).unwrap().file_type().is_symlink());
        assert!(!new.exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
