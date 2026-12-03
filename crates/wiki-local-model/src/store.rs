//! Downloaded on-device models on disk (LOCAL-002).
//!
//! One directory holds, per listed model:
//!
//! - `<id>.gguf.part`: a download in progress, resumed later;
//! - `<id>.gguf`: the installed file, moved into place only after its size
//!   and SHA-256 matched the catalog;
//! - `<id>.verified`: what was verified (digest, size, modification time),
//!   so a later start can tell the file is the one checked without hashing
//!   hundreds of megabytes again. A file that no longer matches its record
//!   is not used until it is verified again.
//!
//! and `selected`, the model the user chose, which survives restarts.
//! Files that belong to no listed model are removed by [`ModelStore::clean_up`].

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};

use crate::catalog::{self, ModelSpec};

/// Where a listed model stands on this phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelState {
    NotDownloaded,
    /// Part of the file is downloaded; the download can resume.
    Partial {
        bytes: u64,
    },
    /// Downloaded, verified and unchanged since.
    Installed,
    /// A model file is present but no longer matches what was verified.
    NeedsCheck,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// Reading or writing the model directory failed.
    Io(String),
    /// The downloaded file is not the listed size.
    SizeMismatch,
    /// The downloaded file's SHA-256 is not the listed one; it was deleted.
    DigestMismatch,
    /// The model is not installed and verified.
    NotInstalled,
    Cancelled,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for StoreError {}

fn io(error: std::io::Error) -> StoreError {
    StoreError::Io(error.to_string())
}

const SELECTED: &str = "selected";
const HASH_CHUNK: usize = 1 << 20;

/// The models directory.
#[derive(Clone, Debug)]
pub struct ModelStore {
    dir: PathBuf,
}

/// What was verified about an installed file.
fn record(path: &Path, spec: &ModelSpec) -> Result<String, StoreError> {
    let meta = fs::metadata(path).map_err(io)?;
    let modified = meta
        .modified()
        .map_err(io)?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StoreError::Io("modification time before 1970".into()))?;
    Ok(format!(
        "{} {} {}.{:09}\n",
        spec.sha256,
        meta.len(),
        modified.as_secs(),
        modified.subsec_nanos()
    ))
}

/// Whether a stored record still describes the file: same digest and size,
/// and the same modification time unless `compare_time` is false. On a
/// memory card (FAT/exFAT, or Android's FUSE layer over one) a file's time
/// reads differently a moment after it is written, and a move copies the
/// file with a new time after checking its SHA-256 (MOBPACK-004), so there
/// digest and size identify the file checked.
fn records_match(recorded: &str, current: &str, compare_time: bool) -> bool {
    let recorded: Vec<&str> = recorded.split_whitespace().collect();
    let current: Vec<&str> = current.split_whitespace().collect();
    recorded.len() == 3
        && current.len() == 3
        && recorded[..2] == current[..2]
        && (!compare_time || recorded[2] == current[2])
}

/// SHA-256 of a file, checking `cancelled` and reporting progress as it goes.
fn sha256_file(
    path: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(u64, u64),
) -> Result<(String, u64), StoreError> {
    let mut file = File::open(path).map_err(io)?;
    let total = file.metadata().map_err(io)?.len();
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_CHUNK];
    let mut done = 0u64;
    loop {
        if cancelled() {
            return Err(StoreError::Cancelled);
        }
        let n = file.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done, total);
    }
    Ok((format!("{:x}", hasher.finalize()), done))
}

/// Write `contents` to `path` so a crash leaves the old or the new file.
fn write_atomically(path: &Path, contents: &str) -> Result<(), StoreError> {
    let tmp = path.with_extension("tmp");
    {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(io)?;
        file.write_all(contents.as_bytes()).map_err(io)?;
        file.sync_all().map_err(io)?;
    }
    fs::rename(&tmp, path).map_err(io)
}

fn remove_if_present(path: &Path) -> Result<(), StoreError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io(error)),
    }
}

impl ModelStore {
    /// Open (creating if needed) the models directory.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, StoreError> {
        let dir = dir.into();
        fs::create_dir_all(&dir).map_err(io)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Where a download of `spec` is written while it is in progress.
    pub fn partial_path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(format!("{}.gguf.part", spec.id))
    }

    /// Where the verified file of `spec` lives.
    pub fn model_path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(format!("{}.gguf", spec.id))
    }

    fn record_path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(format!("{}.verified", spec.id))
    }

    /// Bytes of `spec` downloaded so far (0 when none or installed).
    pub fn partial_bytes(&self, spec: &ModelSpec) -> u64 {
        fs::metadata(self.partial_path(spec))
            .map(|meta| meta.len())
            .unwrap_or(0)
    }

    pub fn state(&self, spec: &ModelSpec) -> ModelState {
        let path = self.model_path(spec);
        if path.is_file() {
            let recorded = fs::read_to_string(self.record_path(spec)).ok();
            let current = record(&path, spec).ok();
            return match (recorded, current) {
                (Some(recorded), Some(current))
                    if records_match(
                        &recorded,
                        &current,
                        !wiki_pack_format::filesystem::timestamps_unreliable(&path),
                    ) && fs::metadata(&path).map(|m| m.len()).ok() == Some(spec.bytes) =>
                {
                    ModelState::Installed
                }
                _ => ModelState::NeedsCheck,
            };
        }
        match self.partial_bytes(spec) {
            0 => ModelState::NotDownloaded,
            bytes => ModelState::Partial { bytes },
        }
    }

    /// Verify a finished download of `spec` and move it into place. A file
    /// of the wrong size is kept for the download to repair; a file with
    /// the wrong digest is deleted.
    pub fn install_downloaded(
        &self,
        spec: &ModelSpec,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<(), StoreError> {
        let partial = self.partial_path(spec);
        if fs::metadata(&partial).map_err(io)?.len() != spec.bytes {
            return Err(StoreError::SizeMismatch);
        }
        let (digest, _) = sha256_file(&partial, cancelled, progress)?;
        if digest != spec.sha256 {
            remove_if_present(&partial)?;
            return Err(StoreError::DigestMismatch);
        }
        let target = self.model_path(spec);
        remove_if_present(&self.record_path(spec))?;
        fs::rename(&partial, &target).map_err(io)?;
        write_atomically(&self.record_path(spec), &record(&target, spec)?)?;
        // Make the rename and the record durable before reporting success.
        if let Ok(dir) = File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    /// Hash the installed file again. A file that still matches the catalog
    /// is marked installed; one that does not is deleted (and deselected).
    pub fn verify(
        &self,
        spec: &ModelSpec,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<bool, StoreError> {
        let path = self.model_path(spec);
        if !path.is_file() {
            return Err(StoreError::NotInstalled);
        }
        let (digest, bytes) = sha256_file(&path, cancelled, progress)?;
        if digest == spec.sha256 && bytes == spec.bytes {
            write_atomically(&self.record_path(spec), &record(&path, spec)?)?;
            Ok(true)
        } else {
            self.remove(spec)?;
            Ok(false)
        }
    }

    /// Delete everything of `spec`: the model, its record and any partial
    /// download. If it was the selected model, nothing is selected after.
    pub fn remove(&self, spec: &ModelSpec) -> Result<(), StoreError> {
        if self.selected_id().as_deref() == Some(spec.id) {
            remove_if_present(&self.dir.join(SELECTED))?;
        }
        remove_if_present(&self.record_path(spec))?;
        remove_if_present(&self.model_path(spec))?;
        remove_if_present(&self.partial_path(spec))
    }

    /// Choose the model chat uses on this device (`None`: no model). Only
    /// an installed, verified model can be chosen.
    pub fn select(&self, spec: Option<&ModelSpec>) -> Result<(), StoreError> {
        match spec {
            Some(spec) => {
                if self.state(spec) != ModelState::Installed {
                    return Err(StoreError::NotInstalled);
                }
                write_atomically(&self.dir.join(SELECTED), &format!("{}\n", spec.id))
            }
            None => remove_if_present(&self.dir.join(SELECTED)),
        }
    }

    fn selected_id(&self) -> Option<String> {
        let text = fs::read_to_string(self.dir.join(SELECTED)).ok()?;
        Some(text.trim_end_matches('\n').to_owned())
    }

    /// The chosen model, if it is listed and still installed and verified.
    pub fn selected(&self) -> Option<&'static ModelSpec> {
        let spec = catalog::find(&self.selected_id()?)?;
        (self.state(spec) == ModelState::Installed).then_some(spec)
    }

    /// Bytes all files in the directory take.
    pub fn used_bytes(&self) -> u64 {
        fs::read_dir(&self.dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .filter_map(|entry| entry.metadata().ok())
                    .filter(fs::Metadata::is_file)
                    .map(|meta| meta.len())
                    .sum()
            })
            .unwrap_or(0)
    }

    /// Delete files that belong to no listed model (for example a model
    /// dropped from the catalog by an app update, or a leftover temporary
    /// file). Returns the bytes freed.
    pub fn clean_up(&self) -> Result<u64, StoreError> {
        let mut keep = vec![SELECTED.to_owned()];
        for spec in catalog::MODELS {
            keep.push(format!("{}.gguf", spec.id));
            keep.push(format!("{}.gguf.part", spec.id));
            keep.push(format!("{}.verified", spec.id));
        }
        let mut freed = 0;
        for entry in fs::read_dir(&self.dir).map_err(io)? {
            let entry = entry.map_err(io)?;
            let meta = entry.metadata().map_err(io)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if meta.is_file() && !keep.contains(&name) {
                fs::remove_file(entry.path()).map_err(io)?;
                freed += meta.len();
            }
        }
        Ok(freed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{QWEN35_0_8B, QWEN35_2B};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn scratch() -> PathBuf {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "wiki-local-model-store-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    /// A catalog entry for small test bytes.
    fn spec_for(bytes: &[u8]) -> ModelSpec {
        let digest: &'static str =
            Box::leak(format!("{:x}", Sha256::digest(bytes)).into_boxed_str());
        ModelSpec {
            bytes: bytes.len() as u64,
            sha256: digest,
            ..QWEN35_0_8B
        }
    }

    const NEVER: &dyn Fn() -> bool = &|| false;
    const QUIET: &dyn Fn(u64, u64) = &|_, _| {};

    /// MOBPACK-004: digest and size must always match; the modification time
    /// only where file times are reliable (not on a memory card).
    #[test]
    fn a_record_matches_on_digest_and_size_and_on_time_only_where_reliable() {
        let digest = "a".repeat(64);
        let checked = format!("{digest} 563036064 1796122298.889032619\n");
        let moved = format!("{digest} 563036064 1796288761.000000000\n");
        assert!(records_match(&checked, &checked, true));
        assert!(
            !records_match(&checked, &moved, true),
            "internal storage: time counts"
        );
        assert!(
            records_match(&checked, &moved, false),
            "on a card: digest and size"
        );
        let other_size = format!("{digest} 563036065 1796122298.889032619\n");
        let other_digest = format!("{} 563036064 1796122298.889032619\n", "b".repeat(64));
        for compare_time in [true, false] {
            assert!(!records_match(&checked, &other_size, compare_time));
            assert!(!records_match(&checked, &other_digest, compare_time));
            assert!(!records_match("damaged", &checked, compare_time));
        }
    }

    #[test]
    fn a_verified_download_is_installed_selected_and_survives_reopening() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        let spec = spec_for(b"model bytes");
        assert_eq!(store.state(&spec), ModelState::NotDownloaded);
        fs::write(store.partial_path(&spec), b"model").unwrap();
        assert_eq!(store.state(&spec), ModelState::Partial { bytes: 5 });
        assert_eq!(
            store.install_downloaded(&spec, NEVER, QUIET),
            Err(StoreError::SizeMismatch)
        );
        assert_eq!(store.select(Some(&spec)), Err(StoreError::NotInstalled));
        fs::write(store.partial_path(&spec), b"model bytes").unwrap();
        store.install_downloaded(&spec, NEVER, QUIET).unwrap();
        assert_eq!(store.state(&spec), ModelState::Installed);
        assert!(!store.partial_path(&spec).exists());
        store.select(Some(&spec)).unwrap();

        // Restart: a new store over the same directory.
        let reopened = ModelStore::open(&dir).unwrap();
        assert_eq!(reopened.state(&spec), ModelState::Installed);
        assert_eq!(reopened.selected_id().as_deref(), Some(spec.id));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_download_with_the_wrong_digest_is_deleted_not_installed() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        let spec = spec_for(b"model bytes");
        fs::write(store.partial_path(&spec), b"MODEL BYTES").unwrap();
        assert_eq!(
            store.install_downloaded(&spec, NEVER, QUIET),
            Err(StoreError::DigestMismatch)
        );
        assert_eq!(store.state(&spec), ModelState::NotDownloaded);
        assert!(!store.model_path(&spec).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_changed_model_file_needs_a_check_and_a_bad_one_is_removed() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        let spec = spec_for(b"model bytes");
        fs::write(store.partial_path(&spec), b"model bytes").unwrap();
        store.install_downloaded(&spec, NEVER, QUIET).unwrap();
        store.select(Some(&spec)).unwrap();

        // Rewritten in place with other bytes of the same size.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(store.model_path(&spec), b"MODEL BYTES").unwrap();
        assert_eq!(store.state(&spec), ModelState::NeedsCheck);
        assert_eq!(store.verify(&spec, NEVER, QUIET), Ok(false));
        assert_eq!(store.state(&spec), ModelState::NotDownloaded);
        assert_eq!(store.selected_id(), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_touched_but_identical_file_passes_its_check_again() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        let spec = spec_for(b"model bytes");
        fs::write(store.partial_path(&spec), b"model bytes").unwrap();
        store.install_downloaded(&spec, NEVER, QUIET).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(store.model_path(&spec), b"model bytes").unwrap();
        assert_eq!(store.state(&spec), ModelState::NeedsCheck);
        assert_eq!(store.verify(&spec, NEVER, QUIET), Ok(true));
        assert_eq!(store.state(&spec), ModelState::Installed);
        assert_eq!(
            store.verify(&spec, &|| true, QUIET),
            Err(StoreError::Cancelled)
        );
        assert_eq!(store.state(&spec), ModelState::Installed);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn removing_deletes_every_file_and_the_selection() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        let spec = spec_for(b"model bytes");
        fs::write(store.partial_path(&spec), b"model bytes").unwrap();
        store.install_downloaded(&spec, NEVER, QUIET).unwrap();
        store.select(Some(&spec)).unwrap();
        fs::write(store.partial_path(&QWEN35_2B), b"half").unwrap();
        store.remove(&spec).unwrap();
        assert_eq!(store.state(&spec), ModelState::NotDownloaded);
        assert_eq!(store.selected_id(), None);
        assert_eq!(store.used_bytes(), 4);
        store.remove(&QWEN35_2B).unwrap();
        assert_eq!(store.used_bytes(), 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_selection_is_ignored_unless_listed_and_installed() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        fs::write(dir.join(SELECTED), "qwen3.5-9b\n").unwrap();
        assert_eq!(store.selected(), None);
        fs::write(dir.join(SELECTED), "qwen3.5-0.8b-q4_0\n").unwrap();
        assert_eq!(store.selected(), None, "not downloaded");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clean_up_removes_only_files_of_no_listed_model() {
        let dir = scratch();
        let store = ModelStore::open(&dir).unwrap();
        fs::write(dir.join("old-model.gguf"), b"12345").unwrap();
        fs::write(dir.join("selected.tmp"), b"x").unwrap();
        fs::write(store.partial_path(&QWEN35_0_8B), b"keep").unwrap();
        fs::write(dir.join(SELECTED), "qwen3.5-0.8b-q4_0\n").unwrap();
        assert_eq!(store.clean_up(), Ok(6));
        assert_eq!(store.partial_bytes(&QWEN35_0_8B), 4);
        assert!(dir.join(SELECTED).exists());
        assert!(!dir.join("old-model.gguf").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
