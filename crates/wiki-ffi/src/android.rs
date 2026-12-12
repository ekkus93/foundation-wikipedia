//! MOB-001 Android-callable API, exported through UniFFI.
//!
//! An `OfflineLibrary` owns one app data directory: it installs custom
//! `.wpack` files into inactive snapshots, activates one, and searches and
//! opens articles through the verified offline reader — the same shared Rust
//! code the desktop uses. Nothing here touches the network.
//!
//! All functions block. Kotlin must call them off the main thread (the
//! generated bindings are wrapped by `org.foundationlibrary.reader.rust`, which
//! enforces that). This module contains no hand-written `unsafe`; UniFFI's
//! generated scaffolding carries its own scoped allowance (see Cargo.toml).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use wiki_model::{Article, ArticleKey};
use wiki_pack_format::trust::TrustStatus;
use wiki_store::activation::ActiveSnapshotStore;
use wiki_store::offline_reader::VerifiedOfflineCatalogReader;
use wiki_store::pack_install::{
    install_custom_pack, install_custom_pack_stream, install_custom_pack_stream_unless_installed,
    installed_media_credits, installed_shard_inventory, installed_text_license,
    list_installed_snapshots, pack_header_names_installed, reclaim_abandoned_staging,
    remove_installed_snapshot, repair_installed_search_index, PackInstallError, PackInstallReview,
    CATALOG_OBJECT, SEARCH_OBJECT,
};
use wiki_store::search_index::TermMatch;

const MAX_PACK_BYTES: u64 = 8 << 30;
const MAX_QUERY_BYTES: usize = 1024;
const MAX_RESULTS: u32 = 100;
/// Most packs verified at once by [`OfflineLibrary::prepare_packs`].
const MAX_PREPARE_THREADS: usize = 8;

/// Typed errors surfaced to Kotlin as exceptions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum LibraryError {
    /// A path, query, identifier or limit was rejected before any work.
    InvalidInput,
    /// The pack claims official origin but arrived without its publisher
    /// signature (official packs install only from the signed catalog).
    UnsignedOfficialPack,
    /// The user has not accepted installing this custom pack.
    ConfirmationRequired,
    /// The pack or snapshot failed integrity or layout verification.
    VerificationFailed,
    AlreadyInstalled,
    /// No snapshot is active, or the requested one is not installed.
    NotInstalled,
    /// The pack's images are incomplete, mislabelled or damaged (PACK-003).
    MediaInvalid,
    /// An article is too large or too deeply nested to display safely, so
    /// the pack was refused (TRUST-003).
    ArticleTooComplex,
    /// Filesystem or database failure.
    Storage,
    /// The snapshot is active; activate another before removing it.
    SnapshotActive,
    /// The app-side pack source failed while being read.
    SourceFailed,
    /// A download failed (no connection, timeout, refused redirect, bad
    /// size). A partial pack download is kept so a retry resumes.
    Network,
    /// The user cancelled a download.
    Cancelled,
    /// The official catalog failed verification or is older than one
    /// already accepted; the previously verified catalog is kept.
    CatalogRejected,
    /// UPD-004: the pack (or installed snapshot) was made by a later app
    /// version in a format this one does not read. Nothing was changed.
    NeedsNewerApp,
    /// UPD-004: the pack is in an older format this app no longer reads.
    FormatNoLongerSupported,
}

impl From<uniffi::UnexpectedUniFFICallbackError> for LibraryError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::SourceFailed
    }
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LibraryError {}

impl From<PackInstallError> for LibraryError {
    fn from(error: PackInstallError) -> Self {
        match error.format_mismatch() {
            Some(true) => return Self::NeedsNewerApp,
            Some(false) => return Self::FormatNoLongerSupported,
            None => {}
        }
        match error {
            PackInstallError::UnsignedOfficialPack => Self::UnsignedOfficialPack,
            PackInstallError::Declined => Self::ConfirmationRequired,
            PackInstallError::AlreadyInstalled => Self::AlreadyInstalled,
            PackInstallError::Media(_) => Self::MediaInvalid,
            PackInstallError::ArticleTooComplex(_) => Self::ArticleTooComplex,
            PackInstallError::SnapshotActive => Self::SnapshotActive,
            PackInstallError::NotInstalled => Self::NotInstalled,
            PackInstallError::InvalidSnapshotId => Self::InvalidInput,
            PackInstallError::Io(_) | PackInstallError::UnsafeRoot => Self::Storage,
            _ => Self::VerificationFailed,
        }
    }
}

/// The four trust statuses every pack surface must distinguish (TRUST-002).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PackTrust {
    /// Signed by a pinned, unrevoked publisher key (ADR 0008).
    VerifiedPublisher,
    /// An unsigned custom pack whose every byte verified.
    CustomIntegrityVerified,
    /// Not verified yet, e.g. while an import is still being checked.
    NotYetChecked,
    /// Damaged, modified, or its publisher key is no longer trusted.
    VerificationFailed,
}

impl From<TrustStatus> for PackTrust {
    fn from(status: TrustStatus) -> Self {
        match status {
            TrustStatus::VerifiedPublisher => Self::VerifiedPublisher,
            TrustStatus::CustomIntegrityVerified => Self::CustomIntegrityVerified,
            TrustStatus::NotYetChecked => Self::NotYetChecked,
            TrustStatus::VerificationFailed => Self::VerificationFailed,
        }
    }
}

impl From<PackTrust> for TrustStatus {
    fn from(trust: PackTrust) -> Self {
        match trust {
            PackTrust::VerifiedPublisher => Self::VerifiedPublisher,
            PackTrust::CustomIntegrityVerified => Self::CustomIntegrityVerified,
            PackTrust::NotYetChecked => Self::NotYetChecked,
            PackTrust::VerificationFailed => Self::VerificationFailed,
        }
    }
}

/// The shared visible label, e.g. "Custom — integrity verified".
#[uniffi::export]
pub fn pack_trust_label(trust: PackTrust) -> String {
    TrustStatus::from(trust).label().to_owned()
}

/// The shared plain-language explanation for screen readers and details.
#[uniffi::export]
pub fn pack_trust_description(trust: PackTrust) -> String {
    TrustStatus::from(trust).description().to_owned()
}

/// What one [`OfflineLibrary::migrate_shared_media`] pass did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MediaMigrationReport {
    /// Images moved out of the legacy flat directory.
    pub moved: u64,
    /// Legacy copies removed because the image was already filed.
    pub duplicates: u64,
    /// Whether the legacy directory is gone: nothing is left to migrate.
    pub finished: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InstalledPack {
    pub snapshot_id: String,
    pub project: String,
    pub trust: PackTrust,
    /// Accessible trust text, e.g. "Custom — integrity verified".
    pub trust_label: String,
    pub articles: u64,
}

/// The review shown for a pack about to be installed.
fn pack_review(review: &wiki_store::pack_install::PackInstallReview<'_>) -> PackReview {
    PackReview {
        snapshot_id: review.manifest.pack_id.clone(),
        project: review.manifest.project.clone(),
        trust: review.trust.into(),
        trust_label: review.trust.label().to_owned(),
        articles: review.manifest.metadata.counts.articles,
        declared_bytes: review.declared_bytes,
        license_notice: wiki_source::attribution::pack_license_notice(
            &review.manifest.metadata.license.text_spdx,
            review.manifest.metadata.counts.media,
        ),
        identity_sha256: wiki_pack_format::signature::transcript_digest(review.manifest)
            .map(|digest| wiki_pack_format::signature::hex(&digest))
            .unwrap_or_default(),
    }
}

/// What the user reviews before an import is published.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackReview {
    pub snapshot_id: String,
    pub project: String,
    /// Always `CustomIntegrityVerified` for an installable pack; never
    /// publisher-verified (official packs are refused on this path).
    pub trust: PackTrust,
    pub trust_label: String,
    pub articles: u64,
    pub declared_bytes: u64,
    /// Plain-text licence and credits notice for the pack (SEC-002).
    pub license_notice: String,
    /// SHA-256 of the manifest identity transcript (covers every object's
    /// digest): an installer that reviews and installs in separate passes
    /// approves only the pack with this identity.
    pub identity_sha256: String,
}

/// One image credit of an installed pack, as plain text (SEC-002).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackCredit {
    /// Wikimedia file name, `Map` for a drawn map, or empty.
    pub file: String,
    pub creator: String,
    pub license: String,
    /// The file's page, or an `https` link; empty if there is none.
    pub source_link: String,
    /// What the pack did to the image; empty if nothing.
    pub note: String,
}

/// The pack-level notices of an installed pack: its declared text licence
/// and a page of its image credits (SEC-002). Everything is plain text from
/// the pack on disk; show it as text, never as markup.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackNotices {
    pub snapshot_id: String,
    /// e.g. `CC BY-SA 4.0`, or `a licence this pack does not state`.
    pub license_name: String,
    /// Deed link of a known licence; empty otherwise.
    pub license_link: String,
    /// Distinct image credits in the pack, up to the library's limit.
    pub total_credits: u64,
    /// More credits exist than the library lists.
    pub truncated: bool,
    /// Where `credits` starts in the full list.
    pub offset: u64,
    /// At most `limit` credits from `offset`, in a fixed order.
    pub credits: Vec<PackCredit>,
}

/// Most credits one [`OfflineLibrary::pack_notices`] call returns.
pub const MAX_NOTICE_PAGE: u32 = 100;

fn snapshot_dir_name(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
}

/// An installed snapshot as listed for the pack manager.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InstalledSnapshot {
    pub snapshot_id: String,
    pub project: String,
    pub trust: PackTrust,
    pub trust_label: String,
    pub articles: u64,
    pub active: bool,
    /// Its installer manifest is unreadable; it can only be removed.
    pub damaged: bool,
    /// UPD-004: whether this app reads its format. A pack another app
    /// version installed in a format this one does not read is listed (so
    /// it can be removed), never opened.
    pub format: PackFormat,
}

/// UPD-004: a pack's format compared with what this app reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PackFormat {
    Current,
    /// Made by a later app version: update the app to read it.
    NeedsNewerApp,
    /// An older format this app no longer reads: install a current pack.
    NoLongerSupported,
}

impl PackFormat {
    fn from_mismatch(mismatch: Option<bool>) -> Self {
        match mismatch {
            None => Self::Current,
            Some(true) => Self::NeedsNewerApp,
            Some(false) => Self::NoLongerSupported,
        }
    }
}

/// App-supplied pack bytes (e.g. an Android document-picker stream).
/// `read` returns at most `max_bytes`; an empty result means end of stream.
#[uniffi::export(with_foreign)]
pub trait PackSource: Send + Sync {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError>;
}

/// Asked once, after full verification and before publication. Returning
/// false discards the staged pack. Called on the installing thread.
#[uniffi::export(with_foreign)]
pub trait InstallReviewer: Send + Sync {
    fn approve(&self, review: PackReview) -> bool;
}

/// Each read crosses into the app (on Android a JNA callback and a document
/// provider read), so the stream is read in blocks of this size and
/// buffered: the verifier's own reads are often a few bytes.
const SOURCE_CHUNK: usize = 1024 * 1024;

/// Adapts a foreign `PackSource` to `std::io::Read`.
struct SourceReader(Arc<dyn PackSource>);

impl Read for SourceReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let want = buf.len().min(SOURCE_CHUNK);
        let chunk = self
            .0
            .read(want as u32)
            .map_err(|_| std::io::Error::other("pack source failed"))?;
        if chunk.len() > want {
            return Err(std::io::Error::other("pack source overran its request"));
        }
        buf[..chunk.len()].copy_from_slice(&chunk);
        Ok(chunk.len())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchHit {
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    /// The installed pack the article opens from; empty for a saved
    /// article.
    pub snapshot_id: String,
}

/// One verified image of an installed pack.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackImageFile {
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`.
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ArticlePage {
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    pub display_title: String,
    /// The article's HTML from the installed snapshot, already sanitized for
    /// display (no script, handler, frame, form or unsafe link; TRUST-003),
    /// with each pack image pointing at its local URL.
    pub html: String,
    /// Images the pack holds for this article: Wikimedia file name (as in
    /// image URLs, e.g. `Hypotenuse.svg`) → SHA-256 for [`OfflineLibrary::read_image`].
    pub images: std::collections::HashMap<String, String>,
    /// SHA-256 of each image that is only an animation's first frame; the
    /// reader labels it (PACK-003).
    pub still_images: Vec<String>,
    /// The article's attribution section (licence, revision and history
    /// links, media credits), ready to append to the sanitized page (SEC-002).
    pub attribution_html: String,
}

struct OpenSnapshot {
    id: String,
    reader: VerifiedOfflineCatalogReader,
    /// The text licence the installer recorded (SEC-002), read once here.
    text_license: Option<String>,
}

/// One installed pack, opened (and verified) once, then kept open.
type SharedSnapshot = Arc<Mutex<OpenSnapshot>>;

/// Ranked hits as (lookup order, pack ID, hit, BM25 rank).
type RankedHits = Vec<(usize, String, wiki_store::search_index::SearchHit, f64)>;

/// Most packs searched at the same time.
const SEARCH_THREADS: usize = 4;

/// Search every pack's index, several at a time: on the A54's card one pack
/// after another spent most of a search waiting for reads. Each pack has
/// its own lock and database connection. Results come back in pack order,
/// so the merge is the same as searching one after another.
fn search_packs(
    packs: &[(usize, String, SharedSnapshot)],
    query: &str,
    limit: usize,
    terms: TermMatch,
) -> Result<RankedHits, LibraryError> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, SEARCH_THREADS);
    let chunk = packs.len().div_ceil(threads).max(1);
    let results: Vec<Result<RankedHits, LibraryError>> = std::thread::scope(|scope| {
        let workers: Vec<_> = packs
            .chunks(chunk)
            .map(|group| {
                scope.spawn(move || {
                    let mut ranked = Vec::new();
                    for (order, id, snapshot) in group {
                        let snapshot = snapshot.lock().map_err(|_| LibraryError::Storage)?;
                        let hits = snapshot
                            .reader
                            .reader()
                            .search_ranked_matching(query, limit, terms)
                            .map_err(|_| LibraryError::VerificationFailed)?;
                        ranked.extend(
                            hits.into_iter()
                                .map(|(hit, rank)| (*order, id.clone(), hit, rank)),
                        );
                    }
                    Ok(ranked)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap_or(Err(LibraryError::Storage)))
            .collect()
    });
    let mut ranked = Vec::new();
    for result in results {
        ranked.extend(result?);
    }
    Ok(ranked)
}

/// One app-private offline library. Create a single instance per data
/// directory per process: it assumes exclusive ownership of that directory.
///
/// Every installed pack is part of the library: search covers all of them,
/// and an article, an article link or an image is looked for in the active
/// pack first, then in the other packs in ID order. Installed snapshots are
/// immutable, so each is verified once when first used and kept open.
#[derive(uniffi::Object)]
pub struct OfflineLibrary {
    pub(crate) root: PathBuf,
    open: Mutex<BTreeMap<String, SharedSnapshot>>,
    /// Packs that failed to open (damaged, or another format version);
    /// left out of library-wide lookups until removed.
    refused: Mutex<BTreeSet<String>>,
    /// The pack the last article was opened from: its images are looked
    /// for there before the other packs.
    last_pack: Mutex<Option<String>>,
    /// Held while [`Self::prepare_packs`] runs, so a second call waits for
    /// it rather than verifying the same packs again.
    preparing: Mutex<()>,
    /// Asks a running [`Self::migrate_shared_media`] to stop after its batch.
    migration_stop: std::sync::atomic::AtomicBool,
    /// ADR 0010: the bundled embedding model and recent articles' vectors.
    embeddings: crate::article_vectors::ArticleEmbeddings,
}

fn snapshot_license(root: &Path, id: &str) -> Option<String> {
    installed_text_license(&root.join("snapshots").join(id))
}

pub(crate) fn open_snapshot(
    root: &Path,
    id: &str,
) -> Result<VerifiedOfflineCatalogReader, LibraryError> {
    let snapshot = root.join("snapshots").join(id);
    if !snapshot.is_dir() {
        return Err(LibraryError::NotInstalled);
    }
    let inventory = installed_shard_inventory(&snapshot)?;
    let open = || {
        VerifiedOfflineCatalogReader::open_with_manifest_shards(
            &snapshot.join(CATALOG_OBJECT),
            &snapshot.join(SEARCH_OBJECT),
            &snapshot,
            &inventory,
        )
    };
    if let Ok(reader) = open() {
        return Ok(reader);
    }
    // STORE-004: the search index is derived data. Rebuild it from the
    // verified shards (no download) and retry once; a damaged catalog or
    // shard is refused by the repair and reported as a failed verification.
    repair_installed_search_index(root, id).map_err(|_| LibraryError::VerificationFailed)?;
    open().map_err(|_| LibraryError::VerificationFailed)
}

/// [`open_snapshot`], then stamp the pack as checked (MOBPACK-002).
fn check_snapshot(root: &Path, id: &str) -> Result<VerifiedOfflineCatalogReader, LibraryError> {
    let before = crate::pack_stamp::before_check(root, id);
    match open_snapshot(root, id) {
        Ok(reader) => {
            crate::pack_stamp::record(root, id, before);
            Ok(reader)
        }
        Err(error) => {
            crate::pack_stamp::forget(root, id);
            Err(error)
        }
    }
}

/// Open a pack for reading: without the whole-pack audits if it passed them
/// before and none of its files changed since (see `pack_stamp`), otherwise
/// with the full check, which then stamps it.
fn open_checked_snapshot(
    root: &Path,
    id: &str,
) -> Result<VerifiedOfflineCatalogReader, LibraryError> {
    if crate::pack_stamp::is_current(root, id) {
        let snapshot = root.join("snapshots").join(id);
        // The installer's manifest still names the pack's format.
        installed_shard_inventory(&snapshot)?;
        if let Ok(reader) = VerifiedOfflineCatalogReader::open_previously_verified(
            &snapshot.join(CATALOG_OBJECT),
            &snapshot.join(SEARCH_OBJECT),
            &snapshot,
        ) {
            return Ok(reader);
        }
    }
    check_snapshot(root, id)
}

/// The text licence of articles saved from Wikipedia (UX-004).
pub const SAVED_TEXT_LICENSE: &str = "CC-BY-SA-4.0";

#[uniffi::export]
impl OfflineLibrary {
    /// Open (creating if needed) the library at an absolute app-private
    /// directory. Clears residue an interrupted install left in staging.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, LibraryError> {
        let requested = PathBuf::from(&data_dir);
        if !requested.is_absolute() || data_dir.contains('\0') {
            return Err(LibraryError::InvalidInput);
        }
        std::fs::create_dir_all(requested.join("snapshots")).map_err(|_| LibraryError::Storage)?;
        // Resolve the app-supplied path once. Android's app directories sit
        // under /data/user/0, a system symlink to /data/data; the store
        // rejects symlinked ancestors, so it must be given the real path.
        let root = std::fs::canonicalize(&requested).map_err(|_| LibraryError::Storage)?;
        reclaim_abandoned_staging(&root)?;
        ActiveSnapshotStore::new(&root)
            .reclaim_orphaned_selector_files()
            .map_err(|_| LibraryError::Storage)?;
        Ok(Arc::new(Self {
            root,
            open: Mutex::new(BTreeMap::new()),
            refused: Mutex::new(BTreeSet::new()),
            last_pack: Mutex::new(None),
            preparing: Mutex::new(()),
            migration_stop: std::sync::atomic::AtomicBool::new(false),
            embeddings: Default::default(),
        }))
    }

    /// Verify and install a custom `.wpack` file as an inactive snapshot.
    /// `accept_custom_pack` must reflect the user's explicit confirmation of
    /// an unsigned custom pack; official-origin packs are always refused.
    pub fn install_pack(
        &self,
        pack_path: String,
        accept_custom_pack: bool,
    ) -> Result<InstalledPack, LibraryError> {
        let path = PathBuf::from(&pack_path);
        if !path.is_absolute() {
            return Err(LibraryError::InvalidInput);
        }
        let mut file = File::open(&path).map_err(|_| LibraryError::InvalidInput)?;
        let installed = install_custom_pack(&self.root, &mut file, MAX_PACK_BYTES, |_| {
            accept_custom_pack
        })?;
        Ok(InstalledPack {
            snapshot_id: installed.snapshot_id,
            project: installed.manifest.project.clone(),
            trust: installed.trust.into(),
            trust_label: installed.trust.label().to_owned(),
            articles: installed.manifest.metadata.counts.articles,
        })
    }

    /// Verify and install a pack streamed by the app (no seeking needed),
    /// spooling at most `max_bytes`. `reviewer` sees the verified pack and
    /// must approve before it is published as an inactive snapshot.
    pub fn install_pack_stream(
        &self,
        source: Arc<dyn PackSource>,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
    ) -> Result<InstalledPack, LibraryError> {
        self.stream_install(source, reviewer, max_bytes, false)
    }

    /// `install_pack_stream` for a batch (a folder import): a pack whose
    /// manifest names an installed pack returns `AlreadyInstalled` after
    /// only its manifest is read. The unverified name is used only to skip,
    /// so a damaged copy of an installed pack is skipped, not refused;
    /// anything installed is verified in full.
    pub fn install_new_pack_stream(
        &self,
        source: Arc<dyn PackSource>,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
    ) -> Result<InstalledPack, LibraryError> {
        self.stream_install(source, reviewer, max_bytes, true)
    }

    /// Whether the pack streamed by `source` names an installed pack, after
    /// reading only its framing and manifest. Unverified: a folder import
    /// uses it only to avoid copying a pack it would skip.
    pub fn pack_is_installed(
        &self,
        source: Arc<dyn PackSource>,
        max_bytes: u64,
    ) -> Result<bool, LibraryError> {
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let mut reader = std::io::BufReader::with_capacity(SOURCE_CHUNK, SourceReader(source));
        Ok(pack_header_names_installed(
            &self.root,
            &mut reader,
            max_bytes,
        )?)
    }

    /// Verify and install a pack the app already copied to a local file
    /// (a folder import's holding area). Reading the file in place needs no
    /// spool copy. `reviewer` must approve the verified pack, as for
    /// `install_pack_stream`; an installed pack returns `AlreadyInstalled`.
    pub fn install_pack_file(
        &self,
        pack_path: String,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
    ) -> Result<InstalledPack, LibraryError> {
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let path = PathBuf::from(&pack_path);
        if !path.is_absolute() {
            return Err(LibraryError::InvalidInput);
        }
        let mut file = File::open(&path).map_err(|_| LibraryError::InvalidInput)?;
        let approve = |review: &PackInstallReview<'_>| reviewer.approve(pack_review(review));
        let installed = install_custom_pack(&self.root, &mut file, max_bytes, approve)?;
        Ok(InstalledPack {
            snapshot_id: installed.snapshot_id,
            project: installed.manifest.project.clone(),
            trust: installed.trust.into(),
            trust_label: installed.trust.label().to_owned(),
            articles: installed.manifest.metadata.counts.articles,
        })
    }

    /// MOBPACK-002: move shared images from the legacy flat `media/`
    /// directory into the fanned-out `shared-images/`, a batch at a time,
    /// until none is left or [`Self::stop_media_migration`] is called (it
    /// stops after the current batch). Safe to stop and call again; installs
    /// may run meanwhile. The app runs it in the background.
    pub fn migrate_shared_media(&self) -> Result<MediaMigrationReport, LibraryError> {
        use std::sync::atomic::Ordering;
        self.migration_stop.store(false, Ordering::SeqCst);
        let done = wiki_store::shared_media::migrate_legacy_media(&self.root, |_| {
            !self.migration_stop.load(Ordering::SeqCst)
        })
        .map_err(|_| LibraryError::Storage)?;
        Ok(MediaMigrationReport {
            moved: done.moved as u64,
            duplicates: done.duplicates as u64,
            finished: done.finished,
        })
    }

    /// Ask a running [`Self::migrate_shared_media`] to stop after its batch.
    pub fn stop_media_migration(&self) {
        self.migration_stop
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Installed snapshots in ID order, with the active one marked.
    pub fn list_packs(&self) -> Result<Vec<InstalledSnapshot>, LibraryError> {
        let active = self.active_snapshot()?;
        Ok(list_installed_snapshots(&self.root)?
            .into_iter()
            .map(|info| InstalledSnapshot {
                active: active.as_deref() == Some(info.snapshot_id.as_str()),
                snapshot_id: info.snapshot_id,
                project: info.project,
                trust: info.trust.into(),
                trust_label: info.trust.label().to_owned(),
                articles: info.articles,
                damaged: info.damaged,
                format: PackFormat::from_mismatch(info.format_mismatch),
            })
            .collect())
    }

    /// Remove an inactive installed snapshot (refused while active).
    pub fn remove_pack(&self, snapshot_id: String) -> Result<(), LibraryError> {
        // Close it first: Windows cannot delete files that are still open.
        // If removal is refused (it is active), it is reopened when used.
        self.forget_snapshot(&snapshot_id)?;
        remove_installed_snapshot(&self.root, &snapshot_id)?;
        crate::pack_stamp::forget(&self.root, &snapshot_id);
        Ok(())
    }

    /// Make an installed snapshot the active one, after verified opening.
    pub fn activate(&self, snapshot_id: String) -> Result<(), LibraryError> {
        // Activation always re-verifies the pack on disk, even if open.
        self.reopen_snapshot(&snapshot_id)?;
        ActiveSnapshotStore::new(&self.root)
            .switch_to_prevalidated(&snapshot_id)
            .map_err(|_| LibraryError::Storage)?;
        Ok(())
    }

    pub fn active_snapshot(&self) -> Result<Option<String>, LibraryError> {
        ActiveSnapshotStore::new(&self.root)
            .current()
            .map_err(|_| LibraryError::Storage)
    }

    /// Verify and open every installed pack not yet open, several at once,
    /// so the first search does not wait for them one by one. A pack that
    /// passed the full check at an earlier start, with no file changed
    /// since, opens without repeating it (`pack_stamp`). Returns how
    /// many packs are open. Packs that fail are left out of library-wide
    /// lookups, as in [`Self::search`]. The app calls this in the
    /// background when it starts; search calls it too.
    pub fn prepare_packs(&self) -> Result<u32, LibraryError> {
        let _preparing = self.preparing.lock().map_err(|_| LibraryError::Storage)?;
        let waiting: Vec<String> = {
            let open = self.open.lock().map_err(|_| LibraryError::Storage)?;
            let refused = self.refused.lock().map_err(|_| LibraryError::Storage)?;
            self.pack_order()?
                .into_iter()
                .filter(|id| !open.contains_key(id) && !refused.contains(id))
                .collect()
        };
        let workers = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .clamp(1, MAX_PREPARE_THREADS)
            .min(waiting.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(id) = waiting.get(at) else { break };
                    // A failure is recorded in `refused`, or recurs (and is
                    // reported) when the pack is next used.
                    let _ = self.usable_snapshot(id, false);
                });
            }
        });
        let open = self.open.lock().map_err(|_| LibraryError::Storage)?.len();
        Ok(u32::try_from(open).unwrap_or(u32::MAX))
    }

    /// Full-text search of every installed pack, best match first, then
    /// saved articles whose title contains every word of the query (UX-004).
    /// Each pack ranks its own articles; the lists are merged with a title
    /// equal to the query first, then by rank. An article in several packs
    /// is listed once, from the pack it opens from.
    pub fn search(&self, query: String, limit: u32) -> Result<Vec<SearchHit>, LibraryError> {
        if query.trim().is_empty() || query.len() > MAX_QUERY_BYTES || limit == 0 {
            return Err(LibraryError::InvalidInput);
        }
        let limit = limit.min(MAX_RESULTS) as usize;
        self.prepare_packs()?;
        let mut packs = Vec::new();
        for (order, id) in self.pack_order()?.into_iter().enumerate() {
            if let Some(snapshot) = self.usable_snapshot(&id, order == 0)? {
                packs.push((order, id, snapshot));
            }
        }
        // Articles with every word of the query first; any word only when
        // no pack has an article with them all (MOBPACK-002, the A54).
        let mut ranked = search_packs(&packs, &query, limit, TermMatch::All)?;
        if ranked.is_empty() {
            ranked = search_packs(&packs, &query, limit, TermMatch::Any)?;
        }
        let wanted = normalized_title(&query);
        ranked.sort_by(|a, b| {
            let exact =
                |hit: &wiki_store::search_index::SearchHit| normalized_title(&hit.title) != wanted;
            exact(&a.2)
                .cmp(&exact(&b.2))
                .then(a.3.total_cmp(&b.3))
                .then(a.0.cmp(&b.0))
                .then((&a.2.key.project, a.2.key.page_id).cmp(&(&b.2.key.project, b.2.key.page_id)))
        });
        // One entry per article: from the first pack in lookup order that
        // holds it, which is the copy that opens.
        let mut first_pack = BTreeMap::new();
        for (order, _, hit, _) in &ranked {
            first_pack
                .entry((hit.key.project.clone(), hit.key.page_id))
                .and_modify(|best: &mut usize| *best = (*best).min(*order))
                .or_insert(*order);
        }
        let active = self.active_snapshot()?;
        let mut damaged = BTreeSet::new();
        let mut hits = Vec::new();
        for (order, id, hit, _) in ranked {
            if hits.len() >= limit {
                break;
            }
            let key = (hit.key.project.clone(), hit.key.page_id);
            if first_pack.get(&key) != Some(&order) || damaged.contains(&id) {
                continue;
            }
            first_pack.remove(&key);
            let article = match self.with_snapshot(&id, |snapshot| {
                snapshot
                    .reader
                    .reader()
                    .resolve_hit(&hit)
                    .map_err(|_| LibraryError::VerificationFailed)
            }) {
                Ok(article) => article,
                // A pack trusted from an earlier check (MOBPACK-002) can
                // turn out damaged only here. Leave it out, as the full
                // check would have; the active pack's damage is reported.
                Err(LibraryError::VerificationFailed) if active.as_deref() != Some(&*id) => {
                    self.forget_snapshot(&id)?;
                    self.refused
                        .lock()
                        .map_err(|_| LibraryError::Storage)?
                        .insert(id.clone());
                    damaged.insert(id);
                    continue;
                }
                Err(error) => return Err(error),
            };
            hits.push(SearchHit {
                project: article.key.project,
                page_id: article.key.page_id,
                revision_id: article.revision.revision_id,
                title: article.title,
                snapshot_id: id,
            });
        }
        let in_pack: Result<Vec<SearchHit>, LibraryError> = if self.open_packs_exist()? {
            Ok(hits)
        } else {
            Err(LibraryError::NotInstalled)
        };
        let saved = wiki_store::saved_articles::list_saved_articles(&self.root)?;
        let mut hits = match in_pack {
            Ok(hits) => hits,
            // No readable pack: saved articles can still be found (UX-004).
            Err(LibraryError::NotInstalled) if !saved.is_empty() => Vec::new(),
            Err(error) => return Err(error),
        };
        // UX-004: saved articles whose title contains every word of the query.
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        for article in saved {
            if hits.len() >= limit {
                break;
            }
            let title = article.title.to_lowercase();
            let listed = hits
                .iter()
                .any(|hit| hit.project == article.project && hit.page_id == article.page_id);
            if !listed && words.iter().all(|word| title.contains(word.as_str())) {
                hits.push(SearchHit {
                    project: article.project,
                    page_id: article.page_id,
                    revision_id: article.revision_id,
                    title: article.title,
                    snapshot_id: String::new(),
                });
            }
        }
        Ok(hits)
    }

    /// The licence and image credits of an installed pack, active or not,
    /// read from the pack on disk with no network (SEC-002). Credits are
    /// distinct, in a fixed order, at most [`MAX_NOTICE_PAGE`] per call
    /// starting at `offset`. The pack's files are verified first; a pack
    /// changed after install is refused.
    pub fn pack_notices(
        &self,
        snapshot_id: String,
        offset: u64,
        limit: u32,
    ) -> Result<PackNotices, LibraryError> {
        if !snapshot_dir_name(&snapshot_id) || limit == 0 {
            return Err(LibraryError::InvalidInput);
        }
        let snapshot = self.root.join("snapshots").join(&snapshot_id);
        if !snapshot.is_dir() {
            return Err(LibraryError::NotInstalled);
        }
        let license = wiki_source::attribution::text_license_notice(
            installed_text_license(&snapshot).as_deref(),
        );
        let found = installed_media_credits(&snapshot)?;
        let mut notices: Vec<_> = found
            .credits
            .iter()
            .map(|credit| {
                wiki_source::attribution::media_credit_notice(
                    &credit.source_url,
                    &credit.creator,
                    &credit.license,
                    credit.derivation,
                )
            })
            .collect();
        notices.sort_by_cached_key(|n| {
            (
                n.file.to_lowercase(),
                n.file.clone(),
                n.creator.clone(),
                n.license.clone(),
                n.source_link.clone(),
                n.note.clone(),
            )
        });
        let total_credits = notices.len() as u64;
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        let credits = notices
            .into_iter()
            .skip(start)
            .take(limit.min(MAX_NOTICE_PAGE) as usize)
            .map(|n| PackCredit {
                file: n.file,
                creator: n.creator,
                license: n.license,
                source_link: n.source_link.unwrap_or_default(),
                note: n.note.unwrap_or_default(),
            })
            .collect();
        Ok(PackNotices {
            snapshot_id,
            license_name: license.name,
            license_link: license.link.unwrap_or_default(),
            total_credits,
            truncated: found.truncated,
            offset,
            credits,
        })
    }

    /// One image of an installed pack (the pack of the last opened article
    /// first), or else of a saved article (UX-004), by SHA-256, re-hashed on
    /// every read; `None` if none holds it.
    pub fn read_image(&self, sha256: String) -> Result<Option<PackImageFile>, LibraryError> {
        // The pack the article came from first, then the rest.
        let mut order = self.pack_order()?;
        let last = self
            .last_pack
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .clone();
        if let Some(last) = last.filter(|id| order.contains(id)) {
            order.retain(|id| *id != last);
            order.insert(0, last);
        }
        let refused = self
            .refused
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .clone();
        for id in order.iter().filter(|id| !refused.contains(*id)) {
            let found = wiki_store::pack_media::read_pack_image(
                &self.root.join("snapshots").join(id),
                &sha256,
            )
            .map_err(|_| LibraryError::VerificationFailed)?;
            if let Some((mime, bytes)) = found {
                return Ok(Some(PackImageFile { mime, bytes }));
            }
        }
        // UX-004: an image of a saved article.
        for saved in wiki_store::saved_articles::list_saved_articles(&self.root)? {
            if let Some((mime, bytes)) =
                wiki_store::saved_articles::read_saved_image(&self.root, &saved.key(), &sha256)
                    .map_err(|_| LibraryError::VerificationFailed)?
            {
                return Ok(Some(PackImageFile { mime, bytes }));
            }
        }
        Ok(None)
    }

    /// Open one article of the active snapshot, sanitized for display with
    /// images under [`wiki_source::reader_document::READER_IMAGE_BASE`];
    /// `None` if not installed.
    pub fn open_page(
        &self,
        project: String,
        page_id: u64,
    ) -> Result<Option<ArticlePage>, LibraryError> {
        self.open_page_for_display(
            project,
            page_id,
            wiki_source::reader_document::READER_IMAGE_BASE,
        )
    }
}

impl OfflineLibrary {
    /// [`Self::open_page`] with pack images served under `image_base`. The
    /// stored HTML is never returned unsanitized (TRUST-003). An article no
    /// installed pack holds is opened from the saved articles (UX-004).
    pub fn open_page_for_display(
        &self,
        project: String,
        page_id: u64,
        image_base: &str,
    ) -> Result<Option<ArticlePage>, LibraryError> {
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let Some((article, text_license)) = self.open_article_with_license(&key)? else {
            return Ok(None);
        };
        let sources =
            wiki_source::reader_document::PackImageSources::for_article(&article, image_base);
        let html = wiki_source::reader_document::sanitize_pack_article_html(
            &article.rendered_html,
            &sources,
        );
        let mut still_images: Vec<String> = sources.stills.into_iter().collect();
        still_images.sort();
        Ok(Some(ArticlePage {
            attribution_html: wiki_source::attribution::attribution_section_for_license(
                &article,
                text_license.as_deref(),
            ),
            images: sources.by_file,
            still_images,
            project: article.key.project,
            page_id: article.key.page_id,
            revision_id: article.revision.revision_id,
            title: article.title,
            display_title: article.display_title,
            html,
        }))
    }

    /// The article from an installed pack (with that pack's text licence),
    /// or else the saved copy (Wikipedia's CC BY-SA 4.0); `None` if neither
    /// holds it.
    pub(crate) fn open_article_with_license(
        &self,
        key: &ArticleKey,
    ) -> Result<Option<(Article, Option<String>)>, LibraryError> {
        if let Some((article, license, _)) = self.find_pack_article(key)? {
            return Ok(Some((article, license)));
        }
        Ok(
            wiki_store::saved_articles::open_saved_article(&self.root, key)?
                .map(|article| (article, Some(SAVED_TEXT_LICENSE.to_owned()))),
        )
    }

    /// The article from the first installed pack holding it, in lookup
    /// order (the active pack, then the rest by ID), with that pack's text
    /// licence and ID. Remembers the pack, so its images are found first.
    pub(crate) fn find_pack_article(
        &self,
        key: &ArticleKey,
    ) -> Result<Option<(Article, Option<String>, String)>, LibraryError> {
        self.find_in_packs(|snapshot| {
            Ok(snapshot
                .reader
                .reader()
                .open_page(key)
                .map_err(|_| LibraryError::VerificationFailed)?
                .map(|article| (article, snapshot.text_license.clone(), snapshot.id.clone())))
        })
    }

    /// The article an in-app link names (a title or installed redirect),
    /// from the first installed pack holding it, in lookup order;
    /// `NotInstalled` if no pack can be read.
    pub(crate) fn find_pack_title(
        &self,
        project: &str,
        title: &str,
    ) -> Result<Option<Article>, LibraryError> {
        if !self.open_packs_exist()? {
            return Err(LibraryError::NotInstalled);
        }
        self.find_in_packs(|snapshot| {
            snapshot
                .reader
                .reader()
                .open_title(project, title)
                .map_err(|_| LibraryError::VerificationFailed)
        })
    }

    /// The first `Some` that `look` finds, over the packs in lookup order.
    /// A pack that fails to open is skipped, unless it is the active pack;
    /// a read error in an open pack fails the lookup.
    fn find_in_packs<T>(
        &self,
        look: impl Fn(&OpenSnapshot) -> Result<Option<T>, LibraryError>,
    ) -> Result<Option<T>, LibraryError> {
        for (order, id) in self.pack_order()?.into_iter().enumerate() {
            // The active pack alone first; then open the rest together.
            if order == 1 {
                self.prepare_packs()?;
            }
            let Some(snapshot) = self.usable_snapshot(&id, order == 0)? else {
                continue;
            };
            let snapshot = snapshot.lock().map_err(|_| LibraryError::Storage)?;
            if let Some(found) = look(&snapshot)? {
                *self.last_pack.lock().map_err(|_| LibraryError::Storage)? = Some(id);
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Installed packs in lookup order: the active pack, then every other
    /// pack directory in ID order.
    fn pack_order(&self) -> Result<Vec<String>, LibraryError> {
        let active = self.active_snapshot()?;
        let mut ids = Vec::new();
        let entries = match std::fs::read_dir(self.root.join("snapshots")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(LibraryError::Storage),
        };
        for entry in entries {
            let entry = entry.map_err(|_| LibraryError::Storage)?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let is_dir = entry
                .file_type()
                .map_err(|_| LibraryError::Storage)?
                .is_dir();
            if is_dir && snapshot_dir_name(&name) && active.as_deref() != Some(name.as_str()) {
                ids.push(name);
            }
        }
        ids.sort();
        if let Some(active) = active {
            ids.insert(0, active);
        }
        Ok(ids)
    }

    /// Whether any installed pack can be read (some search had a pack).
    fn open_packs_exist(&self) -> Result<bool, LibraryError> {
        let refused = self
            .refused
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .clone();
        Ok(self.pack_order()?.iter().any(|id| !refused.contains(id)))
    }

    /// A pack for a library-wide lookup: opened (once), or `None` if it
    /// cannot be opened and is not `required` (the active pack is).
    fn usable_snapshot(
        &self,
        id: &str,
        required: bool,
    ) -> Result<Option<SharedSnapshot>, LibraryError> {
        if !required
            && self
                .refused
                .lock()
                .map_err(|_| LibraryError::Storage)?
                .contains(id)
        {
            return Ok(None);
        }
        match self.snapshot(id) {
            Ok(snapshot) => Ok(Some(snapshot)),
            Err(LibraryError::Storage) => Err(LibraryError::Storage),
            Err(error) if required => Err(error),
            Err(_) => {
                self.refused
                    .lock()
                    .map_err(|_| LibraryError::Storage)?
                    .insert(id.to_owned());
                Ok(None)
            }
        }
    }

    /// An installed pack, verified and opened on first use, then kept open.
    /// The verification runs without holding the library's lock, so one
    /// pack being opened does not hold up reading another.
    fn snapshot(&self, id: &str) -> Result<SharedSnapshot, LibraryError> {
        if let Some(open) = self.open.lock().map_err(|_| LibraryError::Storage)?.get(id) {
            return Ok(Arc::clone(open));
        }
        let opened = OpenSnapshot {
            reader: open_checked_snapshot(&self.root, id)?,
            text_license: snapshot_license(&self.root, id),
            id: id.to_owned(),
        };
        self.refused
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .remove(id);
        let mut open = self.open.lock().map_err(|_| LibraryError::Storage)?;
        Ok(Arc::clone(
            open.entry(id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(opened))),
        ))
    }

    /// Verify and open a pack again, replacing any copy kept open.
    fn reopen_snapshot(&self, id: &str) -> Result<(), LibraryError> {
        let opened = OpenSnapshot {
            reader: check_snapshot(&self.root, id)?,
            text_license: snapshot_license(&self.root, id),
            id: id.to_owned(),
        };
        self.refused
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .remove(id);
        self.open
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .insert(id.to_owned(), Arc::new(Mutex::new(opened)));
        Ok(())
    }

    fn stream_install(
        &self,
        source: Arc<dyn PackSource>,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
        skip_installed: bool,
    ) -> Result<InstalledPack, LibraryError> {
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let mut reader = std::io::BufReader::with_capacity(SOURCE_CHUNK, SourceReader(source));
        let approve = |review: &PackInstallReview<'_>| reviewer.approve(pack_review(review));
        let installed = if skip_installed {
            install_custom_pack_stream_unless_installed(
                &self.root,
                &mut reader,
                max_bytes,
                approve,
            )?
        } else {
            install_custom_pack_stream(&self.root, &mut reader, max_bytes, approve)?
        };
        Ok(InstalledPack {
            snapshot_id: installed.snapshot_id,
            project: installed.manifest.project.clone(),
            trust: installed.trust.into(),
            trust_label: installed.trust.label().to_owned(),
            articles: installed.manifest.metadata.counts.articles,
        })
    }

    /// Close a pack and forget it (before its files are removed).
    fn forget_snapshot(&self, id: &str) -> Result<(), LibraryError> {
        self.open
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .remove(id);
        self.refused
            .lock()
            .map_err(|_| LibraryError::Storage)?
            .remove(id);
        let mut last = self.last_pack.lock().map_err(|_| LibraryError::Storage)?;
        if last.as_deref() == Some(id) {
            *last = None;
        }
        Ok(())
    }

    fn with_snapshot<T>(
        &self,
        id: &str,
        run: impl FnOnce(&OpenSnapshot) -> Result<T, LibraryError>,
    ) -> Result<T, LibraryError> {
        let snapshot = self.snapshot(id)?;
        let snapshot = snapshot.lock().map_err(|_| LibraryError::Storage)?;
        let result = run(&snapshot);
        if matches!(result, Err(LibraryError::VerificationFailed)) {
            // A read found damage: check the pack in full at the next start.
            crate::pack_stamp::forget(&self.root, id);
        }
        result
    }
}

/// A title compared as a reader would: case and spacing ignored.
fn normalized_title(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------------------------------------------------------------------
// AI-003 hosted models on Android.
//
// The app owns API keys (Android Keystore-encrypted storage) and passes one
// in per explicit request; nothing here stores, logs or returns a key. TLS
// uses the shared rustls transport with Android's certificate verifier,
// which the app must initialise first (`RustTls.init`, see android_tls.rs).

const MAX_MODEL_BYTES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HostedAiProvider {
    Anthropic,
    OpenAi,
}

impl From<HostedAiProvider> for wiki_ai::hosted_codec::HostedProvider {
    fn from(provider: HostedAiProvider) -> Self {
        match provider {
            HostedAiProvider::Anthropic => Self::Anthropic,
            HostedAiProvider::OpenAi => Self::OpenAi,
        }
    }
}

/// Hosted-model failures. None carries key material or response text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum HostedAiError {
    /// The key is empty, too long, or has whitespace or control characters.
    InvalidKey,
    /// The model name or request was rejected before any network traffic.
    InvalidRequest,
    /// The OS certificate verifier has not been initialised on this device.
    NotReady,
    /// The provider refused the request (for example an invalid key).
    Rejected,
    Timeout,
    /// Connection, TLS or certificate failure.
    Network,
    InvalidResponse,
}

impl std::fmt::Display for HostedAiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for HostedAiError {}

impl From<wiki_ai::ProviderError> for HostedAiError {
    fn from(error: wiki_ai::ProviderError) -> Self {
        use wiki_ai::ProviderError as E;
        match error {
            E::InvalidRequest | E::DestinationNotAllowed => Self::InvalidRequest,
            E::Unsupported => Self::NotReady,
            E::Rejected => Self::Rejected,
            E::Timeout | E::Cancelled => Self::Timeout,
            E::Transport => Self::Network,
            E::InvalidResponse => Self::InvalidResponse,
        }
    }
}

/// Reply to an explicit connection check.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HostedAiCheck {
    pub reply: String,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

/// Whether hosted HTTPS can verify certificates (Android: after `RustTls.init`).
#[uniffi::export]
pub fn hosted_ai_ready() -> bool {
    wiki_ai::hosted_http::platform_verifier_ready()
}

/// Validate a key's shape before the app stores it. No network traffic.
#[uniffi::export]
pub fn hosted_ai_key_is_valid(api_key: String) -> bool {
    wiki_ai::hosted_codec::ApiKey::new(api_key).is_ok()
}

/// Send one tiny prompt to the user's hosted model with `api_key`. This IS
/// cloud traffic: call it only from an explicit user action that says so.
#[uniffi::export]
pub fn check_hosted_ai_connection(
    provider: HostedAiProvider,
    api_key: String,
    model: String,
) -> Result<HostedAiCheck, HostedAiError> {
    validate_model(&model)?;
    let key = wiki_ai::hosted_codec::ApiKey::new(api_key).map_err(|_| HostedAiError::InvalidKey)?;
    let hosted = wiki_ai::hosted_http::HostedChatProvider::new(provider.into(), key)?;
    run_hosted_check(&hosted, model)
}

fn validate_model(model: &str) -> Result<(), HostedAiError> {
    if model.is_empty()
        || model.len() > MAX_MODEL_BYTES
        || !model.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(HostedAiError::InvalidRequest);
    }
    Ok(())
}

/// The connection check against any provider (host tests use a fake one).
pub fn run_hosted_check(
    provider: &dyn wiki_ai::LlmProvider,
    model: String,
) -> Result<HostedAiCheck, HostedAiError> {
    use wiki_ai::{GenerateRequest, Message, MessageRole, OutboundPolicy, StreamEvent};
    validate_model(&model)?;
    let request = GenerateRequest {
        model,
        messages: vec![Message {
            role: MessageRole::User,
            content: "Reply with the single word OK.".into(),
        }],
        max_output_tokens: 16,
    };
    let mut check = HostedAiCheck {
        reply: String::new(),
        input_tokens: None,
        output_tokens: None,
    };
    wiki_ai::stream_selected(
        provider,
        &request,
        &wiki_ai::CancellationToken::default(),
        OutboundPolicy::AllowCloud,
        &mut |event| {
            match event {
                StreamEvent::TextDelta(text) => check.reply.push_str(&text),
                StreamEvent::Completed {
                    input_tokens,
                    output_tokens,
                } => {
                    check.input_tokens = input_tokens;
                    check.output_tokens = output_tokens;
                }
            }
            Ok(())
        },
    )?;
    Ok(check)
}

// ---------------------------------------------------------------------------
// AI-003 article chat with a hosted model, grounded in an installed pack.
//
// `prepare_hosted_chat` builds the exact passages, model and host that would
// be sent, without any network I/O, for the app to disclose. `send` contacts
// the provider only with the user's consent to THAT preview; the reply is
// shown only after its citations are validated against the same verified
// article revision. With a `ChatHistory`, a supported answer is saved to its
// exact-revision thread with the cited evidence, and a follow-up question
// resends that thread's recent turns (disclosed in the preview).

const CHAT_PASSAGE_LIMIT: usize = wiki_ai::rag::APP_PASSAGE_LIMIT;
const CHAT_CONTEXT_WORDS: usize = wiki_ai::rag::APP_CONTEXT_WORDS;
const CHAT_MAX_OUTPUT_TOKENS: u32 = 1024;
const MAX_CHAT_QUESTION_BYTES: usize = 2048;

/// Article-chat failures. None carries key material, passages or reply text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum ChatError {
    /// The question, model or article identity was rejected before any work.
    InvalidInput,
    InvalidKey,
    /// No pack is active, or the article is not in it.
    NotInstalled,
    /// The installed article failed verification.
    VerificationFailed,
    /// The article has no passage relevant to the question; nothing was sent.
    NoEvidence,
    /// The user did not consent to sending the disclosed passages.
    ConsentRequired,
    /// The preview no longer matches the article or selection; prepare again.
    PreviewChanged,
    /// This preview was already sent; prepare a new one for another request.
    AlreadySent,
    Cancelled,
    /// The OS certificate verifier has not been initialised (`RustTls.init`).
    NotReady,
    /// The provider refused the request (for example an invalid key or model).
    Rejected,
    Timeout,
    Network,
    InvalidResponse,
    /// The reply's citations did not match the evidence, so it is not shown.
    Unverifiable,
    /// The selected text is not within exactly one passage of the article.
    SelectionNotFound,
    /// Chat history could not be read or written.
    Storage,
    /// The on-device model cannot answer now; nothing was sent anywhere
    /// and no other model was asked (LOCAL-003).
    OnDeviceUnavailable {
        reason: OnDeviceChatProblem,
    },
    /// The on-device model failed while answering (most likely too little
    /// memory). Nothing was sent anywhere; no other model was asked.
    OnDeviceFailed,
    /// The question and passages alone fill the model's context window,
    /// even with no earlier exchanges: ask a shorter question or select
    /// less text. Nothing was sent.
    ConversationTooLong,
}

/// Why the on-device model cannot answer now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OnDeviceChatProblem {
    /// No on-device model is chosen in Settings.
    NoModelChosen,
    /// The chosen model's file is gone or changed since it was verified.
    ModelMissing,
    /// This phone does not qualify for the model.
    PhoneUnqualified,
    /// Too little memory is free right now to load it.
    LowMemory,
    /// The phone is too hot; try again once it has cooled down.
    TooHot,
    /// The model file could not be loaded.
    LoadFailed,
}

impl From<crate::on_device_models::OnDeviceModelError> for OnDeviceChatProblem {
    fn from(error: crate::on_device_models::OnDeviceModelError) -> Self {
        use crate::on_device_models::{OnDeviceModelError as E, OnDeviceProblem as P};
        match error {
            E::NotInstalled | E::VerificationFailed => Self::ModelMissing,
            E::Unqualified { problems } => {
                if problems.contains(&P::TooHot) {
                    Self::TooHot
                } else if problems
                    .iter()
                    .any(|p| matches!(p, P::TooLittleFreeMemory { .. }))
                {
                    Self::LowMemory
                } else {
                    Self::PhoneUnqualified
                }
            }
            _ => Self::LoadFailed,
        }
    }
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ChatError {}

impl From<wiki_ai::ProviderError> for ChatError {
    fn from(error: wiki_ai::ProviderError) -> Self {
        use wiki_ai::ProviderError as E;
        match error {
            E::Cancelled => Self::Cancelled,
            E::InvalidRequest | E::DestinationNotAllowed => Self::InvalidInput,
            other => match HostedAiError::from(other) {
                HostedAiError::NotReady => Self::NotReady,
                HostedAiError::Rejected => Self::Rejected,
                HostedAiError::Timeout => Self::Timeout,
                HostedAiError::Network => Self::Network,
                HostedAiError::InvalidResponse => Self::InvalidResponse,
                HostedAiError::InvalidKey | HostedAiError::InvalidRequest => Self::InvalidInput,
            },
        }
    }
}

impl From<wiki_ai::article_destination::ArticleInferenceError> for ChatError {
    fn from(error: wiki_ai::article_destination::ArticleInferenceError) -> Self {
        use wiki_ai::article_destination::ArticleInferenceError as E;
        use wiki_ai::rag::RagError as R;
        match error {
            E::PassageConsentRequired => Self::ConsentRequired,
            E::ModelMismatch | E::PreviewMismatch => Self::PreviewChanged,
            E::Rag(R::Provider(error)) => error.into(),
            E::Rag(R::InvalidArticle(_)) => Self::VerificationFailed,
            E::Rag(
                R::InvalidQuestion
                | R::InvalidSelection
                | R::SelectionTooLarge
                | R::InvalidPriorTurn
                | R::ContextTooLarge,
            ) => Self::InvalidInput,
            E::Rag(R::ConversationTooLong) => Self::ConversationTooLong,
            E::Rag(R::IncompleteStream | R::ResponseTooLarge) => Self::InvalidResponse,
            E::Rag(R::Citation(_) | R::MalformedCitation) | E::Display(_) => Self::Unverifiable,
        }
    }
}

/// What to ask, of which article of the active pack, and where.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HostedChatRequest {
    pub project: String,
    pub page_id: u64,
    pub question: String,
    pub provider: HostedAiProvider,
    pub model: String,
    /// Continue this saved thread (needs chat history); `None` starts one.
    pub thread_id: Option<i64>,
    /// Text the user selected in the reader. It must lie within one
    /// passage of the article, which is then always sent.
    pub selection: Option<String>,
    /// Have the model summarise every earlier exchange of the thread but
    /// the most recent, and send the summary in their place.
    #[uniffi(default = false)]
    pub compact_history: bool,
}

// ---------------------------------------------------------------------------
// MOB-003 local or LAN model servers (for example Ollama on a computer on the
// same network, or `http://10.0.2.2:11434` from an Android emulator). Only
// IP literals or `localhost` are accepted, never DNS names or public hosts.

/// The protocol of a local model server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LocalAiProtocol {
    Ollama,
    OpenAiCompatible,
}

impl From<LocalAiProtocol> for wiki_ai::local_selection::LocalProtocol {
    fn from(protocol: LocalAiProtocol) -> Self {
        match protocol {
            LocalAiProtocol::Ollama => Self::Ollama,
            LocalAiProtocol::OpenAiCompatible => Self::OpenAiCompatible,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum LocalAiError {
    /// Not an `http://` URL with a private-network or loopback IP literal.
    InvalidEndpoint,
    /// Nothing answered at the address, or the connection failed.
    Unreachable,
    Timeout,
    /// The server answered, but not like the chosen protocol.
    InvalidResponse,
    /// The server lists no models.
    NoModels,
    Cancelled,
}

impl std::fmt::Display for LocalAiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LocalAiError {}

impl From<wiki_ai::local_selection::SelectionError> for LocalAiError {
    fn from(error: wiki_ai::local_selection::SelectionError) -> Self {
        use wiki_ai::local_selection::SelectionError as S;
        use wiki_ai::ProviderError as P;
        match error {
            S::InvalidEndpoint(_) | S::UnknownModel => Self::InvalidEndpoint,
            S::Provider(P::Cancelled) => Self::Cancelled,
            S::Provider(P::Timeout) => Self::Timeout,
            S::Provider(P::Transport) => Self::Unreachable,
            S::Provider(P::InvalidRequest | P::DestinationNotAllowed | P::Unsupported) => {
                Self::InvalidEndpoint
            }
            S::Provider(P::Rejected | P::InvalidResponse) => Self::InvalidResponse,
        }
    }
}

/// Where a local server is, as disclosed to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChatLocality {
    /// A hosted provider on the internet.
    Cloud,
    /// Another device on the local network (or the emulator's host).
    LocalNetwork,
    /// A server on this device.
    ThisDevice,
    /// A downloaded model running inside the app itself (LOCAL-002): no
    /// server and no network at all.
    OnDevice,
}

impl From<wiki_ai::Locality> for ChatLocality {
    fn from(locality: wiki_ai::Locality) -> Self {
        match locality {
            wiki_ai::Locality::Cloud => Self::Cloud,
            wiki_ai::Locality::LocalNetwork => Self::LocalNetwork,
            wiki_ai::Locality::Localhost => Self::ThisDevice,
            wiki_ai::Locality::OnDevice => Self::OnDevice,
        }
    }
}

/// A local model server whose model list was just read (`discover_local_ai`).
#[derive(uniffi::Object)]
pub struct LocalAiServer {
    inventory: wiki_ai::local_selection::LocalModelInventory,
}

#[uniffi::export]
impl LocalAiServer {
    pub fn endpoint(&self) -> String {
        self.inventory.endpoint().to_owned()
    }

    pub fn locality(&self) -> ChatLocality {
        self.inventory.locality().into()
    }

    /// The model IDs the server offers; only these can be selected.
    pub fn models(&self) -> Vec<String> {
        self.inventory
            .models()
            .iter()
            .map(|model| model.id.clone())
            .collect()
    }
}

/// Read the model list of the local server at `endpoint`. This is a single
/// GET of the model list: no question or article text is sent.
#[uniffi::export]
pub fn discover_local_ai(
    protocol: LocalAiProtocol,
    endpoint: String,
) -> Result<Arc<LocalAiServer>, LocalAiError> {
    let endpoint = endpoint.trim().trim_end_matches('/');
    if !endpoint.starts_with("http://") {
        return Err(LocalAiError::InvalidEndpoint);
    }
    let inventory = wiki_ai::local_selection::discover_local_models(protocol.into(), endpoint)?;
    if inventory.models().is_empty() {
        return Err(LocalAiError::NoModels);
    }
    Ok(Arc::new(LocalAiServer { inventory }))
}

/// What to ask a local server about an article of the active pack.
#[derive(Clone, uniffi::Record)]
pub struct LocalChatRequest {
    pub project: String,
    pub page_id: u64,
    pub question: String,
    pub server: Arc<LocalAiServer>,
    /// One of `server.models()`.
    pub model: String,
    pub thread_id: Option<i64>,
    pub selection: Option<String>,
    /// Have the model summarise every earlier exchange of the thread but
    /// the most recent, and send the summary in their place.
    #[uniffi(default = false)]
    pub compact_history: bool,
}

// ---------------------------------------------------------------------------
// Progress of a sent request, for a progress bar, a time estimate and an
// unchecked draft. The answer itself is still returned only after its
// citations are validated; the draft must be labelled as unchecked and
// replaced (or, if the check fails, discarded) when `send` returns.

/// A snapshot of a request in flight.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatProgressUpdate {
    /// Since the request started (before connecting).
    pub elapsed_ms: u64,
    /// When the first output arrived; `None` while the model reads the prompt.
    pub first_output_ms: Option<u64>,
    /// Output received so far, in characters (≈ 4 per token).
    pub output_chars: u64,
    /// True once the model finished; validation follows.
    pub finished: bool,
    /// The output so far for an unchecked draft (`wiki_ai::rag::draft_display`):
    /// citation markers are placeholders, never evidence IDs or links.
    pub draft: String,
}

/// Receives progress on the sending thread, at most every 250 ms.
#[uniffi::export(with_foreign)]
pub trait ChatProgress: Send + Sync {
    fn on_progress(&self, update: ChatProgressUpdate);
}

const PROGRESS_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
const MAX_DRAFT_BYTES: usize = 64 * 1024;

/// Where an article chat goes, plus the progress sink of its one request.
#[derive(Clone)]
struct ChatDestination {
    target: ChatTarget,
    progress: Arc<Mutex<Option<Arc<dyn ChatProgress>>>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ChatTarget {
    Hosted(wiki_ai::hosted_selection::SelectedHostedModel),
    Local(wiki_ai::local_selection::SelectedLocalModel),
    /// LOCAL-002: a downloaded model running on the phone.
    OnDevice(wiki_local_model::runtime::OnDeviceModel),
}

/// What chat discloses as the destination of an on-device model.
const ON_DEVICE_DESTINATION: &str = "this device";

impl ChatDestination {
    fn new(target: ChatTarget) -> Self {
        Self {
            target,
            progress: Arc::new(Mutex::new(None)),
        }
    }
}

// Consent binds the destination, never the progress sink.
impl PartialEq for ChatDestination {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
    }
}

impl std::fmt::Debug for ChatDestination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.target.fmt(f)
    }
}

impl wiki_ai::article_destination::ArticleDestination for ChatDestination {
    fn model(&self) -> &str {
        match &self.target {
            ChatTarget::Hosted(selected) => selected.model(),
            ChatTarget::Local(selected) => {
                wiki_ai::article_destination::ArticleDestination::model(selected)
            }
            ChatTarget::OnDevice(model) => model.id(),
        }
    }

    fn locality(&self) -> wiki_ai::Locality {
        match &self.target {
            ChatTarget::Hosted(selected) => selected.locality(),
            ChatTarget::Local(selected) => selected.locality(),
            ChatTarget::OnDevice(_) => wiki_ai::Locality::OnDevice,
        }
    }

    fn destination(&self) -> &str {
        match &self.target {
            ChatTarget::Hosted(selected) => selected.destination(),
            ChatTarget::Local(selected) => selected.destination(),
            ChatTarget::OnDevice(_) => ON_DEVICE_DESTINATION,
        }
    }

    fn context_window(&self) -> Option<u32> {
        use wiki_ai::LlmProvider;
        match &self.target {
            ChatTarget::Hosted(selected) => selected.context_window(),
            ChatTarget::Local(selected) => selected.context_window(),
            ChatTarget::OnDevice(model) => model.context_window(model.id()),
        }
    }

    fn count_prompt_tokens(&self, request: &wiki_ai::GenerateRequest) -> Option<usize> {
        use wiki_ai::LlmProvider;
        match &self.target {
            ChatTarget::OnDevice(model) => model.count_prompt_tokens(request),
            _ => None,
        }
    }

    fn connect(&self) -> Result<Box<dyn wiki_ai::LlmProvider>, wiki_ai::ProviderError> {
        let inner = match &self.target {
            ChatTarget::Hosted(selected) => selected.connect()?,
            ChatTarget::Local(selected) => selected.connect()?,
            ChatTarget::OnDevice(model) => Box::new(model.clone()),
        };
        let sink = self.progress.lock().ok().and_then(|sink| sink.clone());
        Ok(match sink {
            Some(sink) => Box::new(ProgressProvider { inner, sink }),
            None => inner,
        })
    }
}

/// Reports output counts and timings of the wrapped provider's stream.
struct ProgressProvider {
    inner: Box<dyn wiki_ai::LlmProvider>,
    sink: Arc<dyn ChatProgress>,
}

impl wiki_ai::LlmProvider for ProgressProvider {
    fn locality(&self) -> wiki_ai::Locality {
        self.inner.locality()
    }

    fn capabilities(&self) -> wiki_ai::ProviderCapabilities {
        self.inner.capabilities()
    }

    fn list_models(&self) -> Result<Vec<wiki_ai::ModelInfo>, wiki_ai::ProviderError> {
        self.inner.list_models()
    }

    fn test_connection(&self) -> Result<(), wiki_ai::ProviderError> {
        self.inner.test_connection()
    }

    fn stream(
        &self,
        request: &wiki_ai::GenerateRequest,
        cancellation: &wiki_ai::CancellationToken,
        on_event: &mut dyn FnMut(wiki_ai::StreamEvent) -> Result<(), wiki_ai::ProviderError>,
    ) -> Result<(), wiki_ai::ProviderError> {
        let start = std::time::Instant::now();
        let millis = |at: std::time::Instant| {
            u64::try_from(at.duration_since(start).as_millis()).unwrap_or(u64::MAX)
        };
        let mut update = ChatProgressUpdate {
            elapsed_ms: 0,
            first_output_ms: None,
            output_chars: 0,
            finished: false,
            draft: String::new(),
        };
        self.sink.on_progress(update.clone());
        let mut reported = start;
        let mut raw = String::new();
        self.inner.stream(request, cancellation, &mut |event| {
            let now = std::time::Instant::now();
            match &event {
                wiki_ai::StreamEvent::TextDelta(text) => {
                    update.output_chars = update
                        .output_chars
                        .saturating_add(text.chars().count() as u64);
                    // The pipeline rejects longer output; stop growing the draft.
                    if raw.len() + text.len() <= MAX_DRAFT_BYTES {
                        raw.push_str(text);
                    }
                    let first = update.first_output_ms.is_none();
                    update.first_output_ms.get_or_insert(millis(now));
                    if first || now.duration_since(reported) >= PROGRESS_INTERVAL {
                        update.elapsed_ms = millis(now);
                        update.draft = wiki_ai::rag::draft_display(&raw);
                        self.sink.on_progress(update.clone());
                        reported = now;
                    }
                }
                wiki_ai::StreamEvent::Completed { .. } => {
                    update.elapsed_ms = millis(now);
                    update.finished = true;
                    update.draft = wiki_ai::rag::draft_display(&raw);
                    self.sink.on_progress(update.clone());
                }
            }
            on_event(event)
        })
    }
}

/// One passage that will be sent, shown to the user before consent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatPassage {
    pub block_id: String,
    pub heading_path: Vec<String>,
    pub excerpt: String,
}

impl From<&wiki_search::EvidenceHit> for ChatPassage {
    fn from(hit: &wiki_search::EvidenceHit) -> Self {
        Self {
            block_id: hit.block_id.clone(),
            heading_path: hit.heading_path.clone(),
            excerpt: hit.excerpt.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ChatAnswerPart {
    Text {
        text: String,
    },
    /// A validated citation of a passage of the same article revision.
    Citation {
        passage: ChatPassage,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ChatAnswer {
    Supported {
        parts: Vec<ChatAnswerPart>,
    },
    /// The model said the passages do not answer the question.
    InsufficientEvidence,
}

/// A disclosed, not-yet-sent question about one installed article, to a
/// hosted provider or a local model server.
#[derive(uniffi::Object)]
pub struct ArticleChat {
    article: Article,
    selected: ChatDestination,
    policy: wiki_ai::OutboundPolicy,
    /// The passage containing the user's reader selection, always sent.
    selection: Option<wiki_search::EvidenceHit>,
    question: String,
    preview: wiki_ai::article_destination::ArticlePreview<ChatDestination>,
    cancellation: wiki_ai::CancellationToken,
    sent: Mutex<bool>,
    /// Where a supported answer is saved, with the thread and the personal
    /// data generation observed when the preview was prepared.
    history: Option<Arc<ChatHistory>>,
    thread_id: Option<i64>,
    generation: u64,
    /// The thread's summary and the earlier exchanges after it.
    thread: crate::article_chat::ThreadHistory,
    compact_history: bool,
    snapshot_id: Option<String>,
    /// Semantic passage ranking used for the preview, reused at send so the
    /// passages sent are exactly those disclosed (ADR 0010).
    semantic_ranking: Option<Vec<String>>,
}

/// How one question is asked; the same values at preview and at send.
struct QuestionSettings<'a> {
    question: &'a str,
    model: &'a str,
    prior: &'a [(String, String)],
    summary: Option<&'a str>,
    compact_history: bool,
    policy: wiki_ai::OutboundPolicy,
    selection: Option<&'a wiki_search::EvidenceHit>,
    semantic: Option<&'a [String]>,
}

impl ArticleChat {
    /// The question's settings with `thread` as the earlier conversation.
    fn settings_with<'a>(
        &'a self,
        thread: &'a crate::article_chat::ThreadHistory,
    ) -> QuestionSettings<'a> {
        QuestionSettings {
            question: &self.question,
            model: self.preview.model(),
            prior: &thread.turns,
            summary: thread.summary.as_deref(),
            compact_history: self.compact_history,
            policy: self.policy,
            selection: self.selection.as_ref(),
            semantic: self.semantic_ranking.as_deref(),
        }
    }

    fn with_question<T>(
        settings: QuestionSettings<'_>,
        run: impl FnOnce(&wiki_ai::rag::ArticleQuestion<'_>) -> T,
    ) -> T {
        let QuestionSettings {
            question,
            model,
            prior,
            summary,
            compact_history,
            policy,
            selection,
            semantic,
        } = settings;
        let prior_turns: Vec<wiki_ai::rag::PriorTurn<'_>> = prior
            .iter()
            .map(|(question, answer)| wiki_ai::rag::PriorTurn { question, answer })
            .collect();
        run(&wiki_ai::rag::ArticleQuestion {
            question,
            model,
            passage_limit: CHAT_PASSAGE_LIMIT,
            context_word_budget: CHAT_CONTEXT_WORDS,
            selected_evidence: selection,
            max_output_tokens: CHAT_MAX_OUTPUT_TOKENS,
            outbound_policy: policy,
            prior_turns: &prior_turns,
            semantic_ranking: semantic,
            summary,
            compact_history,
        })
    }
}

#[uniffi::export]
impl ArticleChat {
    /// The host (or local server URL) the passages and question go to.
    pub fn destination(&self) -> String {
        use wiki_ai::article_destination::ArticleDestination;
        self.selected.destination().to_owned()
    }

    pub fn locality(&self) -> ChatLocality {
        use wiki_ai::article_destination::ArticleDestination;
        self.selected.locality().into()
    }

    /// Size of what is sent before the model answers (question, passages
    /// and earlier turns), for estimating how long the model takes to read it.
    pub fn prompt_chars(&self) -> u64 {
        let history: usize = self
            .preview
            .history()
            .iter()
            .map(|(question, answer)| question.chars().count() + answer.chars().count())
            .sum();
        let summary = self
            .preview
            .summary()
            .map_or(0, |text| text.chars().count());
        (self.preview.user_message().chars().count() + history + summary) as u64
    }

    /// How many of the oldest earlier exchanges the model summarises before
    /// answering, because they do not fit its context window or the user
    /// asked (`compact_history`). They go to the same model; the summary is
    /// saved with the thread and sent in their place. Disclose this.
    pub fn summarise_turns(&self) -> u32 {
        u32::try_from(self.preview.summarise_turns()).unwrap_or(u32::MAX)
    }

    /// The thread's saved summary of earlier exchanges that will be sent.
    pub fn summary(&self) -> Option<String> {
        self.preview.summary().map(str::to_owned)
    }

    /// The most the model may write, in tokens.
    pub fn max_output_tokens(&self) -> u32 {
        CHAT_MAX_OUTPUT_TOKENS
    }

    /// The passage holding the user's reader selection, if one was given.
    pub fn selected_passage(&self) -> Option<ChatPassage> {
        self.selection.as_ref().map(ChatPassage::from)
    }

    pub fn model(&self) -> String {
        self.preview.model().to_owned()
    }

    pub fn article_title(&self) -> String {
        self.article.display_title.clone()
    }

    pub fn revision_id(&self) -> u64 {
        self.article.revision.revision_id
    }

    /// Exactly the passages that `send` would share.
    pub fn passages(&self) -> Vec<ChatPassage> {
        self.preview
            .passages()
            .iter()
            .map(ChatPassage::from)
            .collect()
    }

    /// Stop an in-flight `send` (it returns `Cancelled`).
    pub fn cancel(&self) {
        self.cancellation.cancel();
    }

    /// Earlier turns of the thread that will be sent before the question
    /// (citation markers removed), oldest first. Disclose them too.
    pub fn prior_turns(&self) -> Vec<ChatTurn> {
        self.preview
            .history()
            .iter()
            .map(|(question, answer)| ChatTurn {
                question: question.clone(),
                answer: answer.clone(),
            })
            .collect()
    }

    /// Send the disclosed request. `share_article_passages` must be the
    /// user's explicit consent to this preview. Usable once. With chat
    /// history, a supported answer is saved and its thread returned.
    pub fn send(
        &self,
        share_article_passages: bool,
        progress: Option<Arc<dyn ChatProgress>>,
    ) -> Result<ChatReply, ChatError> {
        let reply = self.send_once(share_article_passages, progress);
        match (&self.selected.target, reply) {
            // The on-device runtime reports its own failures as a broken
            // stream; there was no network involved (LOCAL-003).
            (ChatTarget::OnDevice(_), Err(ChatError::Network)) => Err(ChatError::OnDeviceFailed),
            (_, reply) => reply,
        }
    }
}

impl ArticleChat {
    fn send_once(
        &self,
        share_article_passages: bool,
        progress: Option<Arc<dyn ChatProgress>>,
    ) -> Result<ChatReply, ChatError> {
        if !share_article_passages {
            return Err(ChatError::ConsentRequired);
        }
        {
            let mut sent = self.sent.lock().map_err(|_| ChatError::InvalidInput)?;
            if *sent {
                return Err(ChatError::AlreadySent);
            }
            *sent = true;
        }
        if self.cancellation.is_cancelled() {
            return Err(ChatError::Cancelled);
        }
        let thread = self.summarise_earlier_turns()?;
        if let Ok(mut sink) = self.selected.progress.lock() {
            *sink = progress;
        }
        let Some(history) = &self.history else {
            let answer = Self::with_question(self.settings_with(&thread), |question| {
                wiki_ai::article_destination::answer_article_with_preview_display(
                    &self.selected,
                    &self.article,
                    question,
                    &self.preview,
                    true,
                    &self.cancellation,
                )
            })?;
            return Ok(ChatReply {
                answer: display_answer(answer),
                thread_id: None,
            });
        };
        // A fresh connection: the request may take minutes and must not
        // block history reads; SQLite serializes the final write.
        let mut state = history.open()?;
        let outcome = Self::with_question(self.settings_with(&thread), |question| {
            crate::article_chat::answer_and_save_article(
                &mut state,
                self.generation,
                crate::article_chat::ArticleChatRequest {
                    article: &self.article,
                    question,
                    selected: &self.selected,
                    preview: &self.preview,
                    share_article_passages: true,
                    existing_thread: self.thread_id,
                    evidence_snapshot: self.snapshot_id.as_deref(),
                    cancellation: &self.cancellation,
                },
            )
        })?;
        Ok(match outcome {
            crate::article_chat::SavedArticleChatOutcome::InsufficientEvidence => ChatReply {
                answer: ChatAnswer::InsufficientEvidence,
                thread_id: self.thread_id,
            },
            crate::article_chat::SavedArticleChatOutcome::Supported {
                parts, thread_id, ..
            } => ChatReply {
                answer: display_answer(
                    wiki_ai::article_destination::ArticleDisplayAnswer::Supported(parts),
                ),
                thread_id: Some(thread_id),
            },
        })
    }
}

impl ArticleChat {
    /// When the preview planned it, have the chosen model summarise the
    /// oldest earlier exchanges (with the thread's current summary), save
    /// the summary with the thread, and return the history to send instead.
    /// The exchanges go only to the destination the user consented to.
    fn summarise_earlier_turns(&self) -> Result<crate::article_chat::ThreadHistory, ChatError> {
        use wiki_ai::article_destination::ArticleDestination;
        let count = self.preview.summarise_turns();
        if count == 0 {
            return Ok(self.thread.clone());
        }
        let (Some(history), Some(thread_id)) = (&self.history, self.thread_id) else {
            return Err(ChatError::InvalidInput);
        };
        let (Some(turns), Some(&through)) = (
            self.thread.turns.get(..count),
            self.thread.answer_ids.get(count - 1),
        ) else {
            return Err(ChatError::InvalidInput);
        };
        let turns: Vec<wiki_ai::rag::PriorTurn<'_>> = turns
            .iter()
            .map(|(question, answer)| wiki_ai::rag::PriorTurn { question, answer })
            .collect();
        let provider = self.selected.connect().map_err(ChatError::from)?;
        let summary = wiki_ai::rag::summarise_conversation(
            provider.as_ref(),
            self.selected.model(),
            self.policy,
            self.thread.summary.as_deref(),
            &turns,
            self.selected.context_window(),
            &self.cancellation,
        )
        .map_err(|error| {
            ChatError::from(wiki_ai::article_destination::ArticleInferenceError::Rag(
                error,
            ))
        })?;
        let mut state = history.open()?;
        let saved = state
            .set_chat_summary_for_generation(
                self.generation,
                &self.article.key,
                self.article.revision.revision_id,
                thread_id,
                &summary,
                through,
            )
            .map_err(|_| ChatError::Storage)?;
        if !saved {
            return Err(crate::article_chat::ArticleChatError::StalePersonalData.into());
        }
        Ok(crate::article_chat::ThreadHistory {
            summary: Some(summary),
            turns: self.thread.turns[count..].to_vec(),
            answer_ids: self.thread.answer_ids[count..].to_vec(),
        })
    }
}

fn display_answer(answer: wiki_ai::article_destination::ArticleDisplayAnswer) -> ChatAnswer {
    match answer {
        wiki_ai::article_destination::ArticleDisplayAnswer::InsufficientEvidence => {
            ChatAnswer::InsufficientEvidence
        }
        wiki_ai::article_destination::ArticleDisplayAnswer::Supported(parts) => {
            ChatAnswer::Supported {
                parts: parts
                    .into_iter()
                    .map(|part| match part {
                        wiki_ai::rag::ArticleAnswerDisplayPart::Text(text) => {
                            ChatAnswerPart::Text { text }
                        }
                        wiki_ai::rag::ArticleAnswerDisplayPart::Citation(target) => {
                            ChatAnswerPart::Citation {
                                passage: ChatPassage::from(&target.evidence),
                            }
                        }
                    })
                    .collect(),
            }
        }
    }
}

/// The result of a sent question.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatReply {
    pub answer: ChatAnswer,
    /// The saved thread (new or continued); `None` without chat history or
    /// for an unsaved abstention on a new thread.
    pub thread_id: Option<i64>,
}

/// An earlier exchange resent as context.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatTurn {
    pub question: String,
    pub answer: String,
}

impl From<crate::article_chat::ArticleChatError> for ChatError {
    fn from(error: crate::article_chat::ArticleChatError) -> Self {
        use crate::article_chat::ArticleChatError as E;
        match error {
            E::Inference(error) => error.into(),
            E::Store(error) => store_error(error),
            E::Cancelled => Self::Cancelled,
            E::InvalidSavedMessage => Self::InvalidInput,
            E::StalePersonalData | E::HistoryMismatch => Self::PreviewChanged,
        }
    }
}

// ---------------------------------------------------------------------------
// Android chat history: exact-revision threads in the shared user-state
// SQLite (the same schema the desktop uses), in an app-private directory.

const MAX_LISTED_THREADS: usize = 200;
const MAX_LISTED_EXCHANGES: usize = 200;

/// One saved part of an answer. Citations are historical: they show the
/// evidence saved with the answer, which may differ from a newer revision.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SavedAnswerPart {
    Text {
        text: String,
    },
    Citation {
        block_id: String,
        passage: Option<ChatPassage>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SavedExchange {
    pub question_id: i64,
    pub answer_id: i64,
    pub question: String,
    pub answer: Vec<SavedAnswerPart>,
}

#[derive(uniffi::Object)]
pub struct ChatHistory {
    database: PathBuf,
}

impl ChatHistory {
    /// Use an existing private user-state database file, so saved chats share
    /// that store's consent and privacy resets (the desktop's reader state).
    /// The caller must have created it in a private app directory.
    pub fn open_database(database: PathBuf) -> Result<Arc<Self>, ChatError> {
        if !database.is_absolute() || !database.is_file() {
            return Err(ChatError::InvalidInput);
        }
        let history = Self { database };
        history.open()?;
        Ok(Arc::new(history))
    }

    fn open(&self) -> Result<wiki_store::user_state::UserState, ChatError> {
        wiki_store::user_state::UserState::open(&self.database).map_err(|_| ChatError::Storage)
    }

    fn generation(&self) -> Result<u64, ChatError> {
        self.open()?
            .personal_generation()
            .map_err(|_| ChatError::Storage)
    }
}

fn article_key(project: String, page_id: u64) -> Result<ArticleKey, ChatError> {
    let key = ArticleKey { project, page_id };
    key.validate().map_err(|_| ChatError::InvalidInput)?;
    Ok(key)
}

fn store_error(error: wiki_store::user_state::UserStateError) -> ChatError {
    match error {
        wiki_store::user_state::UserStateError::InvalidValue => ChatError::InvalidInput,
        _ => ChatError::Storage,
    }
}

/// Split stored answer text at its `[[cite:BLOCK]]` markers.
fn saved_parts(
    text: &str,
    citations: &[wiki_store::user_state::StoredCitation],
) -> Vec<SavedAnswerPart> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[cite:") {
        let after = &rest[start + 7..];
        let Some(end) = after.find("]]") else {
            break;
        };
        if start > 0 {
            parts.push(SavedAnswerPart::Text {
                text: rest[..start].to_owned(),
            });
        }
        let block_id = after[..end].to_owned();
        let passage = citations
            .iter()
            .find(|citation| citation.block_id == block_id)
            .map(|citation| ChatPassage {
                block_id: citation.block_id.clone(),
                heading_path: citation.heading_path.clone(),
                excerpt: citation.excerpt.clone(),
            });
        parts.push(SavedAnswerPart::Citation { block_id, passage });
        rest = &after[end + 2..];
    }
    if !rest.is_empty() {
        parts.push(SavedAnswerPart::Text {
            text: rest.to_owned(),
        });
    }
    parts
}

#[uniffi::export]
impl ChatHistory {
    /// Open (creating if needed) chat history in an absolute app-private
    /// directory (Android: under `noBackupFilesDir`).
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, ChatError> {
        let requested = PathBuf::from(&data_dir);
        if !requested.is_absolute() || data_dir.contains('\0') {
            return Err(ChatError::InvalidInput);
        }
        std::fs::create_dir_all(&requested).map_err(|_| ChatError::Storage)?;
        let root = std::fs::canonicalize(&requested).map_err(|_| ChatError::Storage)?;
        let history = Self {
            database: root.join("chat-history.sqlite"),
        };
        history.open()?;
        Ok(Arc::new(history))
    }

    /// Thread IDs saved for one exact article revision, newest first.
    pub fn threads(
        &self,
        project: String,
        page_id: u64,
        revision_id: u64,
    ) -> Result<Vec<i64>, ChatError> {
        let key = article_key(project, page_id)?;
        self.open()?
            .list_chat_threads(&key, revision_id, MAX_LISTED_THREADS)
            .map_err(store_error)
    }

    /// The saved exchanges of a thread, oldest first.
    pub fn exchanges(
        &self,
        project: String,
        page_id: u64,
        revision_id: u64,
        thread_id: i64,
    ) -> Result<Vec<SavedExchange>, ChatError> {
        let key = article_key(project, page_id)?;
        let state = self.open()?;
        state
            .recent_chat_exchanges(&key, revision_id, thread_id, MAX_LISTED_EXCHANGES)
            .map_err(store_error)?
            .into_iter()
            .map(|exchange| {
                let citations = state
                    .chat_citations(&key, revision_id, thread_id, exchange.answer.id)
                    .map_err(store_error)?;
                Ok(SavedExchange {
                    question_id: exchange.question.id,
                    answer_id: exchange.answer.id,
                    question: exchange.question.content,
                    answer: saved_parts(&exchange.answer.content, &citations),
                })
            })
            .collect()
    }

    /// Delete one thread and its messages. Returns whether it existed.
    pub fn delete_thread(
        &self,
        project: String,
        page_id: u64,
        revision_id: u64,
        thread_id: i64,
    ) -> Result<bool, ChatError> {
        let key = article_key(project, page_id)?;
        let state = self.open()?;
        let generation = state.personal_generation().map_err(store_error)?;
        state
            .delete_chat_thread_for_generation(generation, &key, revision_id, thread_id)
            .map_err(store_error)
    }

    /// Delete every saved chat. Questions prepared earlier can no longer be
    /// saved (they fail with `PreviewChanged`).
    pub fn clear_all(&self) -> Result<(), ChatError> {
        let mut state = self.open()?;
        let generation = state.personal_generation().map_err(store_error)?;
        if state
            .clear_personal_reading_data_for_generation(generation)
            .map_err(store_error)?
        {
            Ok(())
        } else {
            Err(ChatError::PreviewChanged)
        }
    }
}

/// The article-side half of a chat request, shared by every destination.
struct ChatQuestion {
    project: String,
    page_id: u64,
    question: String,
    thread_id: Option<i64>,
    selection: Option<String>,
    compact_history: bool,
}

const MAX_SELECTION_BYTES: usize = 4096;

impl OfflineLibrary {
    fn prepare_chat(
        &self,
        ask: ChatQuestion,
        selected: ChatDestination,
        policy: wiki_ai::OutboundPolicy,
        history: Option<Arc<ChatHistory>>,
    ) -> Result<Arc<ArticleChat>, ChatError> {
        let ChatQuestion {
            project,
            page_id,
            question,
            thread_id,
            selection,
            compact_history,
        } = ask;
        if thread_id.is_some() && history.is_none() {
            return Err(ChatError::InvalidInput);
        }
        let question = question.trim().to_owned();
        if question.is_empty() || question.len() > MAX_CHAT_QUESTION_BYTES {
            return Err(ChatError::InvalidInput);
        }
        if selection
            .as_ref()
            .is_some_and(|text| text.len() > MAX_SELECTION_BYTES)
        {
            return Err(ChatError::InvalidInput);
        }
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| ChatError::InvalidInput)?;
        let article = self
            .find_pack_article(&key)
            .map(|found| found.map(|(article, _, _)| article))
            .map_err(|error| match error {
                LibraryError::NotInstalled => ChatError::NotInstalled,
                LibraryError::InvalidInput => ChatError::InvalidInput,
                _ => ChatError::VerificationFailed,
            })?
            .ok_or(ChatError::NotInstalled)?;
        // A selection is resolved to the one passage containing it, from the
        // verified article itself: the app's text is never sent as evidence.
        let selection = match selection.filter(|text| !text.trim().is_empty()) {
            Some(text) => Some(
                wiki_search::ArticleLexicalIndex::build(&article)
                    .map_err(|_| ChatError::VerificationFailed)?
                    .evidence_containing(&text)
                    .ok_or(ChatError::SelectionNotFound)?,
            ),
            None => None,
        };
        let snapshot_id = self.active_snapshot().map_err(|_| ChatError::Storage)?;
        // Capture the privacy generation BEFORE reading the thread, so a
        // concurrent "clear all" makes the later save fail closed.
        let (generation, thread) = match &history {
            Some(history) => {
                let generation = history.generation()?;
                let prior = match thread_id {
                    Some(id) => {
                        let state = history.open()?;
                        crate::article_chat::prior_turns_for_thread(&state, &article, id)
                            .map_err(ChatError::from)?
                    }
                    None => crate::article_chat::ThreadHistory::default(),
                };
                (generation, prior)
            }
            None => (0, crate::article_chat::ThreadHistory::default()),
        };
        let model = wiki_ai::article_destination::ArticleDestination::model(&selected).to_owned();
        // Hybrid ranking when this article's vectors are ready; never waits.
        let semantic_ranking = self.embeddings.ranking(&article, &question);
        let settings = QuestionSettings {
            question: &question,
            model: &model,
            prior: &thread.turns,
            summary: thread.summary.as_deref(),
            compact_history,
            policy,
            selection: selection.as_ref(),
            semantic: semantic_ranking.as_deref(),
        };
        let preview = ArticleChat::with_question(settings, |question| {
            wiki_ai::article_destination::prepare_article_preview(&selected, &article, question)
        })?
        .ok_or(ChatError::NoEvidence)?;
        Ok(Arc::new(ArticleChat {
            article,
            selected,
            policy,
            selection,
            question,
            preview,
            cancellation: wiki_ai::CancellationToken::default(),
            sent: Mutex::new(false),
            history,
            thread_id,
            generation,
            thread,
            compact_history,
            snapshot_id,
            semantic_ranking,
        }))
    }
}

/// ADR 0010: on-device passage vectors for hybrid article chat.
#[uniffi::export]
impl OfflineLibrary {
    /// Load the embedding model bundled with the app (an absolute path to
    /// its file). Any other file is refused. Until it is loaded, chat uses
    /// lexical retrieval alone.
    pub fn set_embedding_model(&self, path: String) -> Result<(), LibraryError> {
        self.embeddings
            .load_model(&path)
            .map_err(|error| match error {
                crate::article_vectors::ModelLoadError::InvalidPath => LibraryError::InvalidInput,
                crate::article_vectors::ModelLoadError::Rejected => {
                    LibraryError::VerificationFailed
                }
            })
    }

    /// Prepare an article's passage vectors so later questions about it use
    /// hybrid retrieval. Blocking (seconds for a long article): call it off
    /// the main thread when the reader opens an article. Kept in memory
    /// only. `false` when no model is loaded.
    pub fn prepare_article_vectors(
        &self,
        project: String,
        page_id: u64,
    ) -> Result<bool, LibraryError> {
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let (article, _, _) = self
            .find_pack_article(&key)?
            .ok_or(LibraryError::NotInstalled)?;
        self.embeddings
            .prepare(&article)
            .map_err(|_| LibraryError::Storage)
    }
}

#[uniffi::export]
impl OfflineLibrary {
    /// Prepare (no network) a hosted question about an article of the active
    /// pack. `api_key` comes from the app's secure storage and is kept only
    /// in memory by the returned object.
    pub fn prepare_hosted_chat(
        &self,
        request: HostedChatRequest,
        api_key: String,
        history: Option<Arc<ChatHistory>>,
    ) -> Result<Arc<ArticleChat>, ChatError> {
        let HostedChatRequest {
            project,
            page_id,
            question,
            provider,
            model,
            thread_id,
            selection,
            compact_history,
        } = request;
        let key = wiki_ai::hosted_codec::ApiKey::new(api_key).map_err(|_| ChatError::InvalidKey)?;
        let selected =
            wiki_ai::hosted_selection::SelectedHostedModel::new(provider.into(), model.trim(), key)
                .map_err(|_| ChatError::InvalidInput)?;
        self.prepare_chat(
            ChatQuestion {
                project,
                page_id,
                question,
                thread_id,
                selection,
                compact_history,
            },
            ChatDestination::new(ChatTarget::Hosted(selected)),
            wiki_ai::OutboundPolicy::AllowCloud,
            history,
        )
    }

    /// Prepare (no network) a question for a model of a discovered local
    /// server. Only that server's listed models can be chosen, and the
    /// request may go only to a loopback or private-network address.
    pub fn prepare_local_chat(
        &self,
        request: LocalChatRequest,
        history: Option<Arc<ChatHistory>>,
    ) -> Result<Arc<ArticleChat>, ChatError> {
        let LocalChatRequest {
            project,
            page_id,
            question,
            server,
            model,
            thread_id,
            selection,
            compact_history,
        } = request;
        let selected = server
            .inventory
            .select(model.trim())
            .map_err(|_| ChatError::InvalidInput)?;
        self.prepare_chat(
            ChatQuestion {
                project,
                page_id,
                question,
                thread_id,
                selection,
                compact_history,
            },
            ChatDestination::new(ChatTarget::Local(selected)),
            wiki_ai::OutboundPolicy::AllowLocalEndpoints,
            history,
        )
    }
}

/// A question for the on-device model chosen in Settings (LOCAL-002).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnDeviceChatRequest {
    pub project: String,
    pub page_id: u64,
    pub question: String,
    pub thread_id: Option<i64>,
    pub selection: Option<String>,
    /// Have the model summarise every earlier exchange of the thread but
    /// the most recent, and send the summary in their place.
    #[uniffi(default = false)]
    pub compact_history: bool,
}

#[uniffi::export]
impl OfflineLibrary {
    /// Prepare a question for the chosen on-device model, loading it if
    /// needed (a second or two; call off the main thread). Nothing leaves
    /// the phone: the request may go only to an on-device model, and there
    /// is no fallback to a network model.
    pub fn prepare_on_device_chat(
        &self,
        request: OnDeviceChatRequest,
        models: Arc<crate::on_device_models::OnDeviceModels>,
        measurements: crate::on_device_models::DeviceMeasurements,
        history: Option<Arc<ChatHistory>>,
    ) -> Result<Arc<ArticleChat>, ChatError> {
        let OnDeviceChatRequest {
            project,
            page_id,
            question,
            thread_id,
            selection,
            compact_history,
        } = request;
        let model = models
            .chat_model(measurements)
            .map_err(|error| ChatError::OnDeviceUnavailable {
                reason: error.into(),
            })?
            .ok_or(ChatError::OnDeviceUnavailable {
                reason: OnDeviceChatProblem::NoModelChosen,
            })?;
        self.prepare_chat(
            ChatQuestion {
                project,
                page_id,
                question,
                thread_id,
                selection,
                compact_history,
            },
            ChatDestination::new(ChatTarget::OnDevice(model)),
            wiki_ai::OutboundPolicy::OnDeviceOnly,
            history,
        )
    }
}

// ---------------------------------------------------------------------------
// MOB-002 article reader: script-free, re-sanitized documents for the
// article WebView, opened by page ID (search) or by title (in-app links).

/// A verified article revision ready for the article WebView.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReaderPage {
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    pub display_title: String,
    /// Complete sanitized HTML document (see `wiki_source::reader_document`).
    pub document: String,
    /// The document's URL in the reserved reader origin (title
    /// percent-encoded). The app serves `document` for exactly this URL.
    pub base_url: String,
}

/// Percent-encode a title as a URL path (spaces become `_`, as on
/// Wikipedia), so `?`, `#`, `%` and non-ASCII never change the URL's meaning.
pub(crate) fn encode_title_path(title: &str) -> String {
    let mut path = String::with_capacity(title.len());
    for byte in title.replace(' ', "_").bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:()!,'*".contains(&byte) {
            path.push(byte as char);
        } else {
            path.push_str(&format!("%{byte:02X}"));
        }
    }
    path
}

fn reader_theme(dark: bool) -> wiki_source::reader_document::ReaderTheme {
    use wiki_source::reader_document::ReaderTheme;
    if dark {
        ReaderTheme::Dark
    } else {
        ReaderTheme::Light
    }
}

fn reader_page(article: Article, dark: bool) -> ReaderPage {
    let document = wiki_source::reader_document::reader_document(&article, reader_theme(dark));
    reader_page_with(article, document)
}

fn reader_page_with(article: Article, document: String) -> ReaderPage {
    use wiki_source::reader_document::{ARTICLE_PATH, READER_ORIGIN};
    ReaderPage {
        base_url: format!(
            "{READER_ORIGIN}{ARTICLE_PATH}{}",
            encode_title_path(&article.title)
        ),
        project: article.key.project,
        page_id: article.key.page_id,
        revision_id: article.revision.revision_id,
        title: article.title,
        display_title: article.display_title,
        document,
    }
}

/// A reader document with one cited passage highlighted (MOB-003).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CitedReaderPage {
    pub page: ReaderPage,
    /// Load `page.base_url#fragment` to scroll to the highlighted passage.
    pub fragment: String,
    /// True when the paragraph itself is highlighted in the article text;
    /// false when its text is shown, labelled, at the top of the page
    /// because it matched no single paragraph of the rendered article.
    pub located: bool,
}

#[uniffi::export]
impl OfflineLibrary {
    /// Open the article revision a chat citation points to, with the cited
    /// passage highlighted. `None` if the active pack does not hold exactly
    /// that revision or the passage is not one of its blocks: a citation
    /// is never shown against different text.
    pub fn open_reader_citation(
        &self,
        project: String,
        page_id: u64,
        revision_id: u64,
        block_id: String,
        dark: bool,
    ) -> Result<Option<CitedReaderPage>, LibraryError> {
        use wiki_source::reader_document::{reader_document_with_citation, CitedPassage};
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        if block_id.is_empty() || block_id.len() > 512 {
            return Err(LibraryError::InvalidInput);
        }
        let article = self.find_pack_article(&key)?.map(|(article, _, _)| article);
        let Some(article) = article.filter(|article| article.revision.revision_id == revision_id)
        else {
            return Ok(None);
        };
        let Some((document, passage)) =
            reader_document_with_citation(&article, reader_theme(dark), &block_id)
        else {
            return Ok(None);
        };
        Ok(Some(CitedReaderPage {
            page: reader_page_with(article, document),
            fragment: wiki_source::reader_document::CITED_FRAGMENT.to_owned(),
            located: passage == CitedPassage::Located,
        }))
    }

    /// Open an article of an installed pack, or else a saved article (UX-004),
    /// by page ID as a reader document.
    pub fn open_reader_page(
        &self,
        project: String,
        page_id: u64,
        dark: bool,
    ) -> Result<Option<ReaderPage>, LibraryError> {
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        Ok(self
            .open_article_with_license(&key)?
            .map(|(article, _)| reader_page(article, dark)))
    }

    /// Resolve an in-app article link (a title or installed redirect) within
    /// the installed packs (the active pack first). `None` means no
    /// installed pack has it.
    pub fn open_reader_title(
        &self,
        project: String,
        title: String,
        dark: bool,
    ) -> Result<Option<ReaderPage>, LibraryError> {
        let probe = ArticleKey {
            project: project.clone(),
            page_id: 1,
        };
        probe.validate().map_err(|_| LibraryError::InvalidInput)?;
        if !wiki_model::valid_navigation_title(&title) {
            return Err(LibraryError::InvalidInput);
        }
        self.find_pack_title(&project, &title)
            .map(|article| article.map(|article| reader_page(article, dark)))
    }
}

#[cfg(test)]
mod reader_url_tests {
    use super::encode_title_path;

    #[test]
    fn titles_are_encoded_so_they_cannot_become_queries_or_fragments() {
        assert_eq!(encode_title_path("Isaac Newton"), "Isaac_Newton");
        assert_eq!(encode_title_path("AC/DC"), "AC/DC");
        assert_eq!(encode_title_path("C#"), "C%23");
        assert_eq!(encode_title_path("What? 100%"), "What%3F_100%25");
        assert_eq!(encode_title_path("Éclair"), "%C3%89clair");
    }
}

// ---------------------------------------------------------------------------
// MOBPACK-001: official catalog, verified downloads and installation.

use crate::official_packs::{self, OfficialError, OfficialSource};
use crate::pack_download::{DownloadError, TlsConnector, CATALOG_SIGNATURE_URL, CATALOG_URL};
use wiki_pack_format::publisher_catalog::Catalog;
use wiki_pack_format::signature::OFFICIAL_KEYS;

impl From<OfficialError> for LibraryError {
    fn from(error: OfficialError) -> Self {
        match error {
            OfficialError::Download(DownloadError::Cancelled) => Self::Cancelled,
            OfficialError::Download(DownloadError::Storage) | OfficialError::Storage => {
                Self::Storage
            }
            OfficialError::Download(_) => Self::Network,
            OfficialError::Catalog(_) => Self::CatalogRejected,
            OfficialError::NotInCatalog | OfficialError::NotAnUpdate => Self::InvalidInput,
            OfficialError::Mismatch => Self::VerificationFailed,
            OfficialError::Install(error) => error.into(),
        }
    }
}

/// One pack the verified official catalog offers.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfficialPackInfo {
    pub pack_id: String,
    pub project: String,
    /// `YYYYMMDD` Wikimedia snapshot.
    pub snapshot: String,
    pub title: String,
    /// Exact download size.
    pub bytes: u64,
    /// Already downloaded by an interrupted earlier attempt.
    pub downloaded_bytes: u64,
    /// Free space needed to finish: the rest of the download plus the
    /// installed copy (verification unpacks it before the download is
    /// deleted).
    pub required_free_bytes: u64,
    pub installed: bool,
    /// UPD-002: the installed pack this one would update (it replaces it
    /// with a newer snapshot), if any.
    pub updates_installed: Option<String>,
}

/// UPD-002: what an update did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackUpdateOutcome {
    pub installed: InstalledPack,
    /// The earlier version. It is kept installed so the user can switch
    /// back to it or remove it.
    pub previous_id: String,
    /// The earlier version was active, and the new one now is.
    pub switched: bool,
}

/// The verified official catalog.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfficialCatalogInfo {
    pub publisher: String,
    pub sequence: u64,
    /// `YYYYMMDD` publication date.
    pub generated: String,
    pub packs: Vec<OfficialPackInfo>,
}

/// Progress and cancellation for catalog refreshes and pack downloads.
/// Called on the downloading thread.
#[uniffi::export(with_foreign)]
pub trait DownloadObserver: Send + Sync {
    fn progress(&self, done_bytes: u64, total_bytes: u64);
    fn is_cancelled(&self) -> bool;
}

fn production_source() -> Result<OfficialSource, LibraryError> {
    let connector = TlsConnector::platform().map_err(|_| LibraryError::Network)?;
    Ok(OfficialSource {
        connector: Arc::new(connector),
        keyring: OFFICIAL_KEYS.to_vec(),
        catalog_url: CATALOG_URL.to_owned(),
        catalog_signature_url: CATALOG_SIGNATURE_URL.to_owned(),
    })
}

impl OfflineLibrary {
    fn catalog_info(&self, catalog: Catalog) -> OfficialCatalogInfo {
        let updates = official_packs::available_updates(&self.root, &catalog, OFFICIAL_KEYS);
        let packs = catalog
            .packs
            .into_iter()
            .map(|pack| {
                let downloaded = official_packs::partial_bytes(&self.root, &pack.pack_id);
                OfficialPackInfo {
                    installed: self.root.join("snapshots").join(&pack.pack_id).is_dir(),
                    updates_installed: updates
                        .iter()
                        .find(|update| update.pack.pack_id == pack.pack_id)
                        .map(|update| update.installed_id.clone()),
                    downloaded_bytes: downloaded.min(pack.bytes),
                    required_free_bytes: (pack.bytes - downloaded.min(pack.bytes))
                        .saturating_add(pack.bytes),
                    pack_id: pack.pack_id,
                    project: pack.project,
                    snapshot: pack.snapshot,
                    title: pack.title,
                    bytes: pack.bytes,
                }
            })
            .collect();
        OfficialCatalogInfo {
            publisher: catalog.publisher,
            sequence: catalog.sequence,
            generated: catalog.generated,
            packs,
        }
    }

    fn update_from(
        &self,
        source: &OfficialSource,
        installed_id: &str,
        pack_id: &str,
        observer: &dyn DownloadObserver,
        reviewer: &dyn InstallReviewer,
    ) -> Result<PackUpdateOutcome, LibraryError> {
        let was_active = self.active_snapshot()?.as_deref() == Some(installed_id);
        let installed = official_packs::download_update(
            &self.root,
            source,
            installed_id,
            pack_id,
            &|| observer.is_cancelled(),
            &|done, total| observer.progress(done, total),
            |review| reviewer.approve(pack_review(review)),
        )?;
        let id = installed.snapshot_id.clone();
        if was_active {
            // The switch is one atomic pointer replacement after a verified
            // open; if it fails, the earlier version is still the active one
            // and the unusable new copy is removed.
            if let Err(error) = self.activate(id.clone()) {
                let _ = self.remove_pack(id);
                return Err(error);
            }
        }
        Ok(PackUpdateOutcome {
            installed: InstalledPack {
                snapshot_id: installed.snapshot_id,
                project: installed.manifest.project.clone(),
                trust: installed.trust.into(),
                trust_label: installed.trust.label().to_owned(),
                articles: installed.manifest.metadata.counts.articles,
            },
            previous_id: installed_id.to_owned(),
            switched: was_active,
        })
    }
}

#[uniffi::export]
impl OfflineLibrary {
    /// UPD-002: download, verify and install `pack_id` as the update of the
    /// installed `installed_id`, keeping the earlier version installed. If
    /// the earlier version was active, the new one becomes active once it
    /// opens verified. Any failure leaves the earlier version as it was.
    pub fn update_official_pack(
        &self,
        installed_id: String,
        pack_id: String,
        observer: Arc<dyn DownloadObserver>,
        reviewer: Arc<dyn InstallReviewer>,
    ) -> Result<PackUpdateOutcome, LibraryError> {
        let source = production_source()?;
        self.update_from(
            &source,
            &installed_id,
            &pack_id,
            observer.as_ref(),
            reviewer.as_ref(),
        )
    }

    /// The last verified official catalog, re-verified against the pinned
    /// keys, without any network access. `None` before the first refresh.
    pub fn official_catalog(&self) -> Option<OfficialCatalogInfo> {
        official_packs::stored_catalog(&self.root, OFFICIAL_KEYS)
            .map(|catalog| self.catalog_info(catalog))
    }

    /// Download and verify the official catalog from the release host. The
    /// caller must already have the user's consent and an allowed network.
    pub fn refresh_official_catalog(
        &self,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<OfficialCatalogInfo, LibraryError> {
        let source = production_source()?;
        let catalog =
            official_packs::refresh_catalog(&self.root, &source, &|| observer.is_cancelled())?;
        Ok(self.catalog_info(catalog))
    }

    /// Download (resuming any earlier attempt) and install an official pack
    /// listed in the verified catalog. `reviewer` sees it, labelled Verified
    /// publisher, only after its signature and every byte verified.
    pub fn download_official_pack(
        &self,
        pack_id: String,
        observer: Arc<dyn DownloadObserver>,
        reviewer: Arc<dyn InstallReviewer>,
    ) -> Result<InstalledPack, LibraryError> {
        let source = production_source()?;
        let installed = official_packs::download_and_install(
            &self.root,
            &source,
            &pack_id,
            &|| observer.is_cancelled(),
            &|done, total| observer.progress(done, total),
            |review| reviewer.approve(pack_review(review)),
        )?;
        Ok(InstalledPack {
            snapshot_id: installed.snapshot_id,
            project: installed.manifest.project.clone(),
            trust: installed.trust.into(),
            trust_label: installed.trust.label().to_owned(),
            articles: installed.manifest.metadata.counts.articles,
        })
    }
}

#[cfg(test)]
mod pack_update_tests {
    use super::*;
    use crate::official_packs::tests::{installed_with_update, temp};

    struct Quiet;
    impl DownloadObserver for Quiet {
        fn progress(&self, _: u64, _: u64) {}
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    struct Approve(bool);
    impl InstallReviewer for Approve {
        fn approve(&self, _: PackReview) -> bool {
            self.0
        }
    }

    #[test]
    fn an_update_of_the_active_pack_switches_to_it_and_keeps_the_previous_version() {
        let dir = temp("ffi-update");
        let (root, _published, source) = installed_with_update(&dir);
        let library = OfflineLibrary::new(root.to_string_lossy().into_owned()).unwrap();
        assert_eq!(
            library.active_snapshot().unwrap().as_deref(),
            Some("science")
        );

        // A declined review changes nothing; the active pack still searches.
        assert!(matches!(
            library.update_from(
                &source,
                "science",
                "science-20261201",
                &Quiet,
                &Approve(false)
            ),
            Err(LibraryError::ConfirmationRequired)
        ));
        assert_eq!(
            library.active_snapshot().unwrap().as_deref(),
            Some("science")
        );
        assert_eq!(library.search("Atom".into(), 5).unwrap()[0].title, "Atom");

        let outcome = library
            .update_from(
                &source,
                "science",
                "science-20261201",
                &Quiet,
                &Approve(true),
            )
            .unwrap();
        assert!(outcome.switched);
        assert_eq!(outcome.previous_id, "science");
        assert_eq!(outcome.installed.snapshot_id, "science-20261201");
        assert_eq!(
            library.active_snapshot().unwrap().as_deref(),
            Some("science-20261201")
        );
        assert_eq!(library.search("Atom".into(), 5).unwrap()[0].title, "Atom");
        let ids: Vec<_> = library
            .list_packs()
            .unwrap()
            .into_iter()
            .map(|pack| (pack.snapshot_id, pack.active))
            .collect();
        assert_eq!(
            ids,
            [("science".into(), false), ("science-20261201".into(), true)]
        );
        // Rolling back is switching to the kept version.
        library.activate("science".into()).unwrap();
        assert_eq!(
            library.active_snapshot().unwrap().as_deref(),
            Some("science")
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// UPD-004 accept: a simulated app update. The library and the user's
    /// state written by one app instance are opened by a fresh one, with no
    /// network: installed packs, the active pack, the verified official
    /// catalog and bookmarks carry over, and a derived search index the new
    /// app cannot use is rebuilt from the pack's own verified articles. A
    /// snapshot in a format this app does not read is listed as such and
    /// refused clearly; it is never shown as damaged and can be removed.
    #[test]
    fn an_app_update_keeps_packs_and_state_and_names_other_formats() {
        use crate::reader_state::ReaderState;
        let dir = temp("app-update");
        let (root, _published, source) = installed_with_update(&dir);
        let user = dir.join("user");
        std::fs::create_dir_all(&user).unwrap();
        let user = user.to_string_lossy().into_owned();
        let open = || OfflineLibrary::new(root.to_string_lossy().into_owned()).unwrap();
        {
            // The app before the update.
            let old = open();
            assert_eq!(old.search("Atom".into(), 5).unwrap()[0].title, "Atom");
            let state = ReaderState::new(user.clone()).unwrap();
            assert!(state
                .toggle_bookmark("enwiki".into(), 1, 9001, None)
                .unwrap());
        }
        // The update changed the search index format: the old file is gone.
        let search = root.join("snapshots/science").join(SEARCH_OBJECT);
        std::fs::remove_file(&search).unwrap();

        let updated = open();
        assert_eq!(
            updated.active_snapshot().unwrap().as_deref(),
            Some("science")
        );
        assert_eq!(updated.search("Atom".into(), 5).unwrap()[0].title, "Atom");
        assert!(
            search.is_file(),
            "rebuilt locally from the verified articles"
        );
        assert!(
            official_packs::stored_catalog(&root, &source.keyring).is_some(),
            "the verified catalog is kept"
        );
        let packs = updated.list_packs().unwrap();
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].format, PackFormat::Current);
        assert!(ReaderState::new(user.clone())
            .unwrap()
            .is_bookmarked("enwiki".into(), 1)
            .unwrap());

        // A second pack, then the kept earlier one marked as a later app's
        // format: listed as such, refused clearly, still removable.
        updated
            .update_from(
                &source,
                "science",
                "science-20261201",
                &Quiet,
                &Approve(true),
            )
            .unwrap();
        let set_format = |id: &str, version: u64| {
            let record = root.join("snapshots").join(id).join("manifest.json");
            let text = std::fs::read_to_string(&record).unwrap();
            let key = "\"format_version\":";
            let at = text.find(key).unwrap() + key.len();
            let value_start = at + (text[at..].len() - text[at..].trim_start().len());
            let value_end = value_start
                + text[value_start..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap();
            let edited = format!("{}{version}{}", &text[..value_start], &text[value_end..]);
            std::fs::write(&record, edited).unwrap();
        };
        set_format("science", 3);
        let listed = updated.list_packs().unwrap();
        let science = listed.iter().find(|p| p.snapshot_id == "science").unwrap();
        assert_eq!(science.format, PackFormat::NeedsNewerApp);
        assert!(!science.damaged);
        assert_eq!(
            updated.activate("science".into()),
            Err(LibraryError::NeedsNewerApp)
        );
        assert_eq!(
            updated.active_snapshot().unwrap().as_deref(),
            Some("science-20261201"),
            "the working pack stays active"
        );
        updated.remove_pack("science".into()).unwrap();

        // The active pack in a format this app no longer reads: the next
        // start says so instead of calling it damaged.
        set_format("science-20261201", 1);
        drop(updated);
        let restarted = open();
        assert_eq!(
            restarted.search("Atom".into(), 5),
            Err(LibraryError::FormatNoLongerSupported)
        );
        assert_eq!(
            restarted.list_packs().unwrap()[0].format,
            PackFormat::NoLongerSupported
        );
        std::fs::remove_dir_all(dir).ok();
    }

    /// MOBPACK-002: a library from before the image fan-out migrates its
    /// legacy flat image directory on request.
    #[test]
    fn legacy_shared_images_migrate_on_request_and_stop_when_asked() {
        let dir = temp("ffi-media-migration");
        let root = dir.join("library");
        std::fs::create_dir_all(root.join("media")).unwrap();
        let bytes = b"one legacy image".to_vec();
        let sha256 = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&bytes));
        std::fs::write(root.join("media").join(&sha256), &bytes).unwrap();
        let library = OfflineLibrary::new(root.to_string_lossy().into_owned()).unwrap();

        // A stop asked before a call does not carry over: each call clears
        // it (a stop only ends the call already running).
        library.stop_media_migration();
        let done = library.migrate_shared_media().unwrap();
        assert_eq!(
            done,
            MediaMigrationReport {
                moved: 1,
                duplicates: 0,
                finished: true
            }
        );
        let root = std::fs::canonicalize(&root).unwrap();
        assert_eq!(
            std::fs::read(root.join("shared-images").join(&sha256[..2]).join(&sha256)).unwrap(),
            bytes
        );
        assert!(!root.join("media").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
