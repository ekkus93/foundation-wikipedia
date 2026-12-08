//! MOBPACK-002: a record that an installed pack passed the full check.
//!
//! Verifying a pack in full (every shard hashed, every article decoded to
//! audit the search index, the FTS index audited) took about 4.5 minutes
//! for 74 packs on the owner's phone, and the first search waited for it at
//! every start. The owner chose (2026-12-08) to check a pack once and then
//! trust it while its files are unchanged.
//!
//! After a full check passes, the library writes a stamp: the stamp format,
//! this library's version, the snapshot's absolute path, and each of its
//! files' relative path, size and modification time. A later open whose
//! files match the stamp skips the whole-pack audits. Anything else (a
//! changed, added or removed file, a moved library, another app version, an
//! unreadable or missing stamp) means the full check again.
//!
//! What still runs on a trusted open: the installer's manifest is read and
//! its format checked, both databases are opened read-only with their exact
//! schemas checked, every article read checks its frame digest, and every
//! image read is re-hashed. Activating a pack always runs the full check.
//!
//! The stamp is not a security boundary against someone who can write the
//! library's files: they could rewrite the stamp as well (and before this,
//! the installer's manifest). It guards against accidents, such as a file
//! changed or replaced after the check.

use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Change this when what the full check covers changes, so older stamps
/// are no longer trusted.
const STAMP_FORMAT: &str = "foundation-verified-pack 1";
const STAMPS_DIR: &str = "verified";
/// A pack has a few dozen files; this bounds a damaged stamp's read.
const MAX_STAMP_BYTES: u64 = 1 << 20;
const MAX_FILES: usize = 10_000;
/// A file changed this recently could change again within the same
/// timestamp tick without its modification time moving; such a pack is not
/// stamped yet, so the next start checks it in full and stamps it then.
const SETTLE: Duration = Duration::from_secs(2);

/// The description of a snapshot's files that a stamp records, or `None`
/// if it cannot be described safely (a link, an odd name, too many files,
/// an unreadable time, or a file changed in the last [`SETTLE`]).
fn describe(snapshot: &Path) -> Option<String> {
    let mut files = Vec::new();
    collect(snapshot, "", &mut files)?;
    files.sort();
    let now = SystemTime::now();
    let mut text = format!(
        "{STAMP_FORMAT}\nlibrary {}\nsnapshot {}\n",
        env!("CARGO_PKG_VERSION"),
        snapshot.to_str()?,
    );
    for (path, bytes, modified) in files {
        if modified + SETTLE > now {
            return None;
        }
        let since = modified.duration_since(UNIX_EPOCH).ok()?;
        writeln!(
            text,
            "{path}\t{bytes}\t{}.{:09}",
            since.as_secs(),
            since.subsec_nanos()
        )
        .ok()?;
    }
    Some(text)
}

fn collect(dir: &Path, prefix: &str, files: &mut Vec<(String, u64, SystemTime)>) -> Option<()> {
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        if name.contains(['\t', '\n', '\r']) {
            return None;
        }
        let path = format!("{prefix}{name}");
        let meta = fs::symlink_metadata(entry.path()).ok()?;
        if meta.is_dir() {
            collect(&entry.path(), &format!("{path}/"), files)?;
        } else if meta.is_file() {
            files.push((path, meta.len(), meta.modified().ok()?));
        } else {
            return None;
        }
        if files.len() > MAX_FILES {
            return None;
        }
    }
    Some(())
}

fn stamp_path(root: &Path, id: &str) -> std::path::PathBuf {
    root.join(STAMPS_DIR).join(id)
}

/// True if `id` passed the full check and none of its files changed since.
pub(crate) fn is_current(root: &Path, id: &str) -> bool {
    let Ok(file) = fs::File::open(stamp_path(root, id)) else {
        return false;
    };
    let mut recorded = String::new();
    if file
        .take(MAX_STAMP_BYTES)
        .read_to_string(&mut recorded)
        .is_err()
    {
        return false;
    }
    describe(&root.join("snapshots").join(id)).is_some_and(|now| now == recorded)
}

/// What to stamp once a full check passes: the files as they were just
/// before it, so a change made during the check is not trusted.
pub(crate) fn before_check(root: &Path, id: &str) -> Option<String> {
    describe(&root.join("snapshots").join(id))
}

/// Record a passed full check, if no file changed while it ran. Failing to
/// write the stamp only means the full check runs again at the next start.
pub(crate) fn record(root: &Path, id: &str, before: Option<String>) {
    let Some(before) = before else { return };
    if describe(&root.join("snapshots").join(id)).as_ref() != Some(&before) {
        return;
    }
    let dir = root.join(STAMPS_DIR);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let staged = dir.join(format!(".{id}.{}.tmp", std::process::id()));
    if fs::write(&staged, before).is_ok() && fs::rename(&staged, stamp_path(root, id)).is_ok() {
        return;
    }
    let _ = fs::remove_file(&staged);
}

/// Forget a pack's stamp (it was removed, or failed a check).
pub(crate) fn forget(root: &Path, id: &str) {
    let _ = fs::remove_file(stamp_path(root, id));
}
