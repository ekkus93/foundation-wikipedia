//! MOBPACK-001: discover official packs in the signed catalog, download one
//! resumably and install it only after its embedded publisher signature and
//! every byte verify (ADR 0008, ADR 0009, ADR 0012).
//!
//! Trust never comes from the network: the catalog must verify against the
//! pinned keyring and its sequence may not go backwards; the downloaded
//! pack must be the exact pack the catalog lists (same digest) and carry a
//! valid signature of a pinned key, and the library checks every object
//! again as it installs. An article pack's image volumes are fetched first
//! when they are not installed. Downloads go to the library's holding
//! directory and are moved into the library, never copied.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wiki_pack_format::publisher_catalog::{
    self, Catalog, CatalogError, CatalogPack, CatalogSignature, MAX_CATALOG_BYTES,
};
use wiki_pack_format::signature::{TrustedKey, MAX_SIGNATURE_FILE_BYTES};
use wiki_pack_format::v2::signature::Trust;
use wiki_store::library::{self as store, Library, PackSummary};

use crate::android::HOLDING_DIR;
use crate::pack_download::{download_resumable, fetch_small, Connector, DownloadError};

const CATALOG_DIR: &str = "official-catalog";
/// The last verified catalog: its signature file followed by its bytes.
const CATALOG_FILE: &str = "verified-catalog";
const CATALOG_SIGNATURE_LINES: usize = 4;

/// Where official packs come from and which keys are trusted.
pub struct OfficialSource {
    pub connector: Arc<dyn Connector>,
    pub keyring: Vec<TrustedKey>,
    pub catalog_url: String,
    pub catalog_signature_url: String,
}

#[derive(Debug)]
pub enum OfficialError {
    Download(DownloadError),
    Catalog(CatalogError),
    /// No verified catalog is stored, or it does not list this pack (or an
    /// image volume it needs).
    NotInCatalog,
    /// The downloaded pack is not the pack the catalog lists.
    Mismatch,
    Install(store::LibraryError),
    /// Writing the stored catalog or preparing a folder failed, with the
    /// cause (`wiki_store::diagnosis`).
    Storage(String),
}

impl From<DownloadError> for OfficialError {
    fn from(error: DownloadError) -> Self {
        Self::Download(error)
    }
}

impl From<CatalogError> for OfficialError {
    fn from(error: CatalogError) -> Self {
        Self::Catalog(error)
    }
}

impl From<store::LibraryError> for OfficialError {
    fn from(error: store::LibraryError) -> Self {
        Self::Install(error)
    }
}

fn catalog_path(root: &Path) -> PathBuf {
    root.join(CATALOG_DIR).join(CATALOG_FILE)
}

/// Split a stored record into (signature, catalog bytes).
fn split_record(record: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut newlines = 0;
    let end = record.iter().position(|b| {
        newlines += usize::from(*b == b'\n');
        newlines == CATALOG_SIGNATURE_LINES
    })? + 1;
    Some(record.split_at(end))
}

/// The last verified catalog, verified again now (the keyring may have
/// changed since it was stored). `None` if absent or no longer valid.
pub fn stored_catalog(root: &Path, keyring: &[TrustedKey]) -> Option<Catalog> {
    let path = catalog_path(root);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > (MAX_CATALOG_BYTES + MAX_SIGNATURE_FILE_BYTES) as u64 {
        return None;
    }
    let record = fs::read(&path).ok()?;
    let (signature, bytes) = split_record(&record)?;
    let signature = CatalogSignature::parse(signature).ok()?;
    publisher_catalog::verify(bytes, &signature, keyring, None).ok()
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), OfficialError> {
    let parent = path
        .parent()
        .ok_or_else(|| OfficialError::Storage("no parent directory".into()))?;
    fs::create_dir_all(parent).map_err(storage_error)?;
    let temporary = parent.join(".incoming");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)
        .map_err(storage_error)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(storage_error)?;
    fs::rename(&temporary, path).map_err(storage_error)?;
    sync_dir(parent).map_err(storage_error)
}

fn storage_error(error: std::io::Error) -> OfficialError {
    OfficialError::Storage(wiki_store::diagnosis::io_cause(&error))
}

/// Flush a folder's entries to disk. Windows cannot open a folder as a file
/// (NTFS journals the rename), so there is nothing to do there.
fn sync_dir(path: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(path)?.sync_all()
}

/// Fetch and verify the current catalog. An older catalog than the one
/// already stored is refused (rollback); the verified one replaces it.
pub fn refresh_catalog(
    root: &Path,
    source: &OfficialSource,
    cancelled: &dyn Fn() -> bool,
) -> Result<Catalog, OfficialError> {
    let accepted = stored_catalog(root, &source.keyring).map(|catalog| catalog.sequence);
    let signature_bytes = fetch_small(
        source.connector.as_ref(),
        &source.catalog_signature_url,
        MAX_SIGNATURE_FILE_BYTES,
        cancelled,
    )?;
    let signature = CatalogSignature::parse(&signature_bytes)
        .map_err(|error| OfficialError::Catalog(CatalogError::Signature(error)))?;
    let bytes = fetch_small(
        source.connector.as_ref(),
        &source.catalog_url,
        MAX_CATALOG_BYTES,
        cancelled,
    )?;
    let catalog = publisher_catalog::verify(&bytes, &signature, &source.keyring, accepted)?;
    let mut record = signature_bytes;
    record.extend_from_slice(&bytes);
    write_atomically(&catalog_path(root), &record)?;
    Ok(catalog)
}

/// Only plain names become download file names.
fn download_name(pack_id: &str) -> Option<String> {
    let ok = !pack_id.is_empty()
        && pack_id.len() <= 128
        && !pack_id.starts_with('.')
        && pack_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    ok.then(|| format!("{pack_id}.download"))
}

/// The partial download of `pack_id`, if any, for progress display.
pub fn partial_bytes(root: &Path, pack_id: &str) -> u64 {
    download_name(pack_id)
        .and_then(|name| fs::metadata(root.join(HOLDING_DIR).join(name)).ok())
        .map_or(0, |meta| meta.len())
}

/// Whether the library has this exact catalog pack.
pub fn is_installed(library: &Library, pack: &CatalogPack) -> bool {
    // Installed and usable: a missing or damaged copy is restored by
    // downloading it again (REM-005).
    library
        .pack(&pack.digest)
        .ok()
        .flatten()
        .is_some_and(|installed| installed.available)
}

/// The catalog pack ID of the official image volume of `lineage` (its
/// newest version), so an installed article pack's missing volume can be
/// downloaded on its own (REM-014; owner decision 5). `None` if the catalog
/// lists no such volume.
pub fn volume_pack_id<'a>(catalog: &'a Catalog, lineage: &str) -> Option<&'a str> {
    catalog
        .packs
        .iter()
        .filter(|pack| {
            pack.lineage == lineage
                && pack.pack_kind() == Some(wiki_pack_format::v2::manifest::PackKind::Images)
        })
        .max_by_key(|pack| pack.version)
        .map(|pack| pack.pack_id.as_str())
}

/// What downloading `pack_id` fetches, in order: the image volumes it needs
/// that are not installed at the catalog's version or newer, then the pack.
pub fn plan(
    library: &Library,
    catalog: &Catalog,
    pack_id: &str,
) -> Result<Vec<CatalogPack>, OfficialError> {
    let entry = catalog
        .packs
        .iter()
        .find(|pack| pack.pack_id == pack_id)
        .ok_or(OfficialError::NotInCatalog)?;
    let installed = library.packs()?;
    let mut files = Vec::new();
    for lineage in &entry.image_volumes {
        let volume = catalog
            .packs
            .iter()
            .find(|pack| &pack.lineage == lineage)
            .ok_or(OfficialError::NotInCatalog)?;
        // Only this publisher's verified volume of the same project counts
        // (REM-004): a custom or other publisher's volume claiming the
        // lineage does not.
        let current = installed.iter().any(|pack| {
            &pack.lineage == lineage
                && pack.kind == wiki_pack_format::v2::manifest::PackKind::Images
                && pack.project == volume.project
                && pack.publisher.as_deref() == Some(catalog.publisher.as_str())
                && pack.trust == store::InstalledTrust::VerifiedPublisher
                && pack.version >= volume.version
                && pack.available
        });
        if !current {
            files.push(volume.clone());
        }
    }
    files.push(entry.clone());
    Ok(files)
}

/// Download `pack_id` from the stored verified catalog (its missing image
/// volumes first) and install it as an official pack. `confirm` sees each
/// pack once its signature verified, before its content is read. A partial
/// download is kept after a network failure so a retry resumes; it is
/// deleted once the pack installs, fails verification or is declined.
/// Installing a newer version of an installed pack's lineage replaces it.
pub fn download_and_install(
    root: &Path,
    library: &Library,
    source: &OfficialSource,
    pack_id: &str,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(u64, u64),
    confirm: &mut dyn FnMut(&PackSummary) -> bool,
) -> Result<Vec<store::InstalledPack>, OfficialError> {
    let catalog = stored_catalog(root, &source.keyring).ok_or(OfficialError::NotInCatalog)?;
    let files = plan(library, &catalog, pack_id)?;
    let entry = files.last().expect("a plan ends with the pack");
    if is_installed(library, entry) {
        return Err(store::LibraryError::AlreadyInstalled.into());
    }
    let total: u64 = files.iter().map(|file| file.bytes).sum();
    let holding = root.join(HOLDING_DIR);
    fs::create_dir_all(&holding).map_err(storage_error)?;
    let mut installed = Vec::new();
    let mut done = 0;
    for file in &files {
        let name = download_name(&file.pack_id).ok_or(OfficialError::Mismatch)?;
        let partial = holding.join(name);
        let before = done;
        download_resumable(
            source.connector.as_ref(),
            &file.url,
            file.bytes,
            &partial,
            cancelled,
            &|got, _| progress(before + got, total),
        )?;
        done += file.bytes;
        let mut mismatch = false;
        let result = library.install_file(&partial, file.bytes, |summary| {
            if !is_catalog_pack(summary, file) {
                mismatch = true;
                return false;
            }
            confirm(summary)
        });
        // Every outcome past the byte download is final for these bytes.
        let _ = fs::remove_file(&partial);
        match result {
            Ok(pack) => installed.push(pack),
            Err(_) if mismatch => return Err(OfficialError::Mismatch),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(installed)
}

/// Whether the verified pack is the catalog's pack, signed by a pinned key.
fn is_catalog_pack(summary: &PackSummary, pack: &CatalogPack) -> bool {
    summary.digest == pack.digest
        && summary.pack_id == pack.pack_id
        && summary.lineage == pack.lineage
        && summary.version == pack.version
        && summary.project == pack.project
        && Some(summary.kind) == pack.pack_kind()
        && matches!(summary.trust, Trust::Official { .. })
}

/// An installed official pack and the newer catalog version of its lineage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackUpdate {
    pub installed: store::InstalledPack,
    pub pack: CatalogPack,
}

/// Updates the verified `catalog` offers: for each installed official pack
/// still verified under the library's keyring, the catalog's version of its
/// lineage when that is newer. Custom packs, and official packs that failed
/// verification or could not be checked, are never updated (REM-003).
pub fn available_updates(library: &Library, catalog: &Catalog) -> Vec<PackUpdate> {
    let Ok(installed) = library.packs() else {
        return Vec::new();
    };
    installed
        .into_iter()
        .filter(|pack| pack.trust == store::InstalledTrust::VerifiedPublisher)
        // Only the catalog publisher's own family (REM-004).
        .filter(|pack| pack.publisher.as_deref() == Some(catalog.publisher.as_str()))
        .filter_map(|pack| {
            let newer = catalog.packs.iter().find(|offered| {
                offered.lineage == pack.lineage
                    && offered.project == pack.project
                    && offered.pack_kind() == Some(pack.kind)
                    && offered.version > pack.version
            })?;
            Some(PackUpdate {
                pack: newer.clone(),
                installed: pack,
            })
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
