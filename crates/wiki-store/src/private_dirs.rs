//! The private directories the per-folder saved-article layout and the
//! old-store removal write into: `staging/`, and `snapshots/`, which saving
//! leaves empty.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use wiki_pack_format::filesystem::{sync_path, untrusted_symlink};

#[derive(Debug)]
pub(crate) enum RootError {
    Io(io::Error),
    /// The library root or its directories are not safe to use.
    Unsafe,
}

impl From<io::Error> for RootError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

fn real_directory(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.is_dir() && !meta.file_type().is_symlink()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn prepare_root(root: &Path) -> Result<(PathBuf, PathBuf), RootError> {
    for ancestor in root.ancestors() {
        if ancestor.as_os_str().is_empty() {
            continue;
        }
        if untrusted_symlink(ancestor, &fs::symlink_metadata(ancestor)?) {
            return Err(RootError::Unsafe);
        }
    }
    if !real_directory(root)? {
        return Err(RootError::Unsafe);
    }
    let snapshots = root.join("snapshots");
    let staging = root.join("staging");
    for dir in [&snapshots, &staging] {
        create_private_dir(dir)?;
        if !real_directory(dir)? {
            return Err(RootError::Unsafe);
        }
    }
    Ok((snapshots, staging))
}

pub(crate) fn sync_dir(path: &Path) -> io::Result<()> {
    sync_path(path)
}
