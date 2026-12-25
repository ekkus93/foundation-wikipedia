//! MOB-001 Android-callable API, exported through UniFFI.
//!
//! An `OfflineLibrary` owns one app data directory. Its installed packs
//! live in one library (ADR 0012, `wiki_store::library`): `FWPACK02` article
//! packs and image volumes kept whole and indexed by one database, so
//! search ranks every installed article together and a read is one lookup.
//! The same shared Rust code runs on the desktop. Nothing here touches the
//! network.
//!
//! All functions block. Kotlin must call them off the main thread (the
//! generated bindings are wrapped by `org.foundationlibrary.reader.rust`, which
//! enforces that). This module contains no hand-written `unsafe`; UniFFI's
//! generated scaffolding carries its own scoped allowance (see Cargo.toml).

use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use wiki_model::{Article, ArticleKey};
use wiki_pack_format::signature::OFFICIAL_KEYS;
use wiki_pack_format::trust::TrustStatus;
use wiki_pack_format::v2::container::ContainerError;
use wiki_pack_format::v2::manifest::PackKind as StoreKind;
use wiki_pack_format::v2::signature::Trust;
use wiki_store::library::{self as store, Library, PackSummary};
use wiki_store::search_index::SearchError;

const MAX_PACK_BYTES: u64 = 8 << 30;
const MAX_QUERY_BYTES: usize = 1024;
const MAX_RESULTS: u32 = 100;
/// Saved titles holding the query's words that are considered for a search:
/// more than the results, so the one the query names is among them.
const MAX_SAVED_CANDIDATES: usize = 500;
/// The library's directory inside the app data directory.
pub(crate) const LIBRARY_DIR: &str = "library";
/// Where downloads and folder-import copies wait, on the library's file
/// system so installing moves them instead of copying (ADR 0012).
pub(crate) const HOLDING_DIR: &str = "library-holding";
/// How long opening the library may spend moving old saves in (REM-008).
const SAVED_MIGRATION_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);
/// Typed errors surfaced to Kotlin as exceptions.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum LibraryError {
    /// A path, query, identifier or limit was rejected before any work.
    InvalidInput,
    /// The pack claims official origin but carries no valid publisher
    /// signature.
    UnsignedOfficialPack,
    /// The user has not accepted installing this pack.
    ConfirmationRequired,
    /// The pack failed integrity or layout verification, or an installed
    /// pack's file no longer matches.
    VerificationFailed,
    AlreadyInstalled,
    /// A newer version of this pack is installed; nothing was changed.
    NewerVersionInstalled,
    /// No such pack is installed.
    NotInstalled,
    /// The pack's images are incomplete, mislabelled or damaged (PACK-003).
    MediaInvalid,
    /// An article is too large or too deeply nested to display safely, so
    /// the pack was refused (TRUST-003).
    ArticleTooComplex,
    /// These images are still used by installed article packs.
    ImagesInUse,
    /// Filesystem or database failure. `detail` is one line saying what
    /// failed and with which SQLite or operating-system code (REM-021.6),
    /// fit to show and to report: it holds no directory, title or content.
    Storage {
        detail: String,
    },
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
    /// UPD-004: the pack was made by a later app version in a format this
    /// one does not read. Nothing was changed.
    NeedsNewerApp,
    /// UPD-004: the pack is in an older format this app no longer reads.
    FormatNoLongerSupported,
    /// REM-006: the search index is missing, stale, incomplete or damaged,
    /// so search would miss articles. Reading still works; rebuild it with
    /// `rebuild_search`.
    SearchNeedsRebuild,
    /// UPD-004: the offline library was written by a later app version.
    /// It is not opened and nothing in it is changed.
    LibraryNeedsNewerApp,
    /// REM-021.4: the library must be upgraded before it opens, and its
    /// storage has too little free space. Nothing was changed.
    NoRoomToUpgrade {
        needed_bytes: u64,
        free_bytes: u64,
    },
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

impl From<store::LibraryError> for LibraryError {
    fn from(error: store::LibraryError) -> Self {
        use store::LibraryError as E;
        let cause = error.storage_cause();
        match error {
            E::Io(error) if error.kind() == std::io::ErrorKind::Other => Self::SourceFailed,
            // REM-009.3: bytes that end early are an incomplete pack, not a
            // full disk.
            E::Io(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                Self::VerificationFailed
            }
            E::NoRoomToUpgrade { needed, free } => Self::NoRoomToUpgrade {
                needed_bytes: needed,
                free_bytes: free,
            },
            E::Container(ContainerError::UnsupportedFormat { newer: true }) => Self::NeedsNewerApp,
            E::Container(ContainerError::UnsupportedFormat { newer: false }) => {
                Self::FormatNoLongerSupported
            }
            E::Signature(wiki_pack_format::signature::SignatureError::Unsigned) => {
                Self::UnsignedOfficialPack
            }
            E::AlreadyInstalled => Self::AlreadyInstalled,
            E::Superseded { .. } => Self::NewerVersionInstalled,
            E::Declined => Self::ConfirmationRequired,
            E::InvalidReplacement(_) => Self::InvalidInput,
            E::SearchNeedsRebuild(_) => Self::SearchNeedsRebuild,
            E::Cancelled => Self::Cancelled,
            E::BadImage(_) => Self::MediaInvalid,
            E::ArticleTooComplex(_) => Self::ArticleTooComplex,
            E::VolumeInUse(_) => Self::ImagesInUse,
            E::NotInstalled => Self::NotInstalled,
            E::NewerLibrary { .. } => Self::LibraryNeedsNewerApp,
            E::Saved(error) => error.into(),
            // REM-021.6: storage failures, the search index's own among
            // them, carry their cause.
            E::Io(_)
            | E::Sql(_)
            | E::UnsafeDirectory(_)
            | E::Search(SearchError::Io(_) | SearchError::Sql(_)) => {
                storage::failed(&cause.unwrap_or_default())
            }
            E::Container(_)
            | E::Signature(_)
            | E::Records(_)
            | E::Record(_)
            | E::Search(_)
            | E::ArticleMismatch(_)
            | E::Corrupt(_) => Self::VerificationFailed,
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

/// What a pack holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PackKind {
    /// Articles, with the search entries and titles that lead to them.
    Articles,
    /// Images, shared by the article packs that name this volume.
    Images,
}

impl From<StoreKind> for PackKind {
    fn from(kind: StoreKind) -> Self {
        match kind {
            StoreKind::Articles => Self::Articles,
            StoreKind::Images => Self::Images,
        }
    }
}

/// The shared trust status for an installed pack, as the library decided it
/// under the current keyring when it opened (REM-003). An official pack that
/// no longer verifies is "Verification failed", never custom.
fn trust_of(trust: store::InstalledTrust) -> TrustStatus {
    match trust {
        store::InstalledTrust::VerifiedPublisher => TrustStatus::VerifiedPublisher,
        store::InstalledTrust::Custom => TrustStatus::CustomIntegrityVerified,
        store::InstalledTrust::Failed => TrustStatus::VerificationFailed,
        store::InstalledTrust::Unchecked => TrustStatus::NotYetChecked,
    }
}

/// Whether search covers the library (REM-006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SearchIndexState {
    /// Every readable article is searchable (an empty library included).
    Ready,
    /// The index is gone while articles are installed.
    Missing,
    /// The index is not the one this app makes.
    Incompatible,
    /// The index was made by an app version that built it differently.
    Stale,
    /// Some articles have no search entry, or entries point nowhere.
    Incomplete,
    /// The index is damaged.
    Corrupt,
}

impl From<store::SearchHealth> for SearchIndexState {
    fn from(health: store::SearchHealth) -> Self {
        use store::SearchProblem as P;
        match health {
            store::SearchHealth::Ready => Self::Ready,
            store::SearchHealth::NeedsRebuild(P::Missing) => Self::Missing,
            store::SearchHealth::NeedsRebuild(P::Incompatible) => Self::Incompatible,
            store::SearchHealth::NeedsRebuild(P::Stale) => Self::Stale,
            store::SearchHealth::NeedsRebuild(P::Incomplete) => Self::Incomplete,
            store::SearchHealth::NeedsRebuild(P::Corrupt) => Self::Corrupt,
        }
    }
}

/// What rebuilding search did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchRebuildResult {
    /// Articles now searchable.
    pub articles: u64,
    /// Packs whose stored articles could not be read: now recorded as
    /// damaged (not read); importing the same pack again restores each.
    pub damaged_packs: Vec<String>,
}

/// What merging the search index did (REM-017.3).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchMergeResult {
    /// Index segments before the call, 0 if they could not be counted.
    pub segments_before: u32,
    /// Index segments after it.
    pub segments_after: u32,
    /// Merge steps that did work.
    pub steps: u32,
    /// Whether nothing was left to merge (false if stopped).
    pub settled: bool,
}

/// What warming the search index read (REM-017.3).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SearchWarmResult {
    /// Article length records read.
    pub length_rows: u64,
    /// Term-index rows read.
    pub index_rows: u64,
    /// Whether it was stopped before reading everything.
    pub stopped: bool,
}

/// Why an installed pack is or is not read (REM-005).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PackCondition {
    Ready,
    /// Its file has gone. Importing the same pack again restores it.
    Missing,
    /// It no longer verifies under this app's publisher keys.
    FailedVerification,
    /// A full check found its file damaged. Importing the same pack again
    /// restores it.
    Damaged,
}

impl From<store::PackState> for PackCondition {
    fn from(state: store::PackState) -> Self {
        match state {
            store::PackState::Ready => Self::Ready,
            store::PackState::Missing => Self::Missing,
            store::PackState::Untrusted => Self::FailedVerification,
            store::PackState::Damaged => Self::Damaged,
        }
    }
}

/// The state of one image volume an article pack needs (REM-014). Text,
/// trust and image availability are separate facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VolumeStatus {
    Present,
    /// No volume of that lineage is installed.
    NotInstalled,
    /// Installed, but its file has gone; importing it again restores it.
    FileMissing,
    /// Installed, but a full check found its file damaged.
    Damaged,
    /// Installed, but it no longer verifies under this app's keys.
    FailedVerification,
    /// Only another source's volume of that lineage is installed: present,
    /// but not used for this pack (REM-004; owner decision 6).
    OtherSource,
}

impl From<store::VolumeStatus> for VolumeStatus {
    fn from(status: store::VolumeStatus) -> Self {
        match status {
            store::VolumeStatus::Present => Self::Present,
            store::VolumeStatus::NotInstalled => Self::NotInstalled,
            store::VolumeStatus::FileMissing => Self::FileMissing,
            store::VolumeStatus::Damaged => Self::Damaged,
            store::VolumeStatus::FailedVerification => Self::FailedVerification,
            store::VolumeStatus::OtherAuthority => Self::OtherSource,
        }
    }
}

/// One image volume an article pack names, and its state.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VolumeDependency {
    /// The volume's lineage, e.g. `enwiki/images/biology/02`.
    pub lineage: String,
    pub status: VolumeStatus,
}

/// What can be done about a volume an article pack needs that is not
/// present (REM-014; owner decision 5). Both apps show these as named
/// actions; neither derives them itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RepairKind {
    /// Download the official volume from the verified catalog, after the
    /// usual per-download confirmation. Offered only for an official pack.
    DownloadOfficialVolume,
    /// Import the volume from a file. Always offered: it works with no
    /// connection.
    ImportVolumeFile,
    /// Import the same volume file again to restore one whose file went
    /// missing or was damaged.
    RestoreVolumeFile,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RepairAction {
    pub kind: RepairKind,
    /// The volume it concerns.
    pub lineage: String,
}

/// The repair actions for `volumes`, in order: download first where
/// offered, then importing a file.
fn repair_actions_for(official: bool, volumes: &[VolumeDependency]) -> Vec<RepairAction> {
    let mut actions = Vec::new();
    for volume in volumes {
        let file = match volume.status {
            VolumeStatus::Present => continue,
            VolumeStatus::FileMissing | VolumeStatus::Damaged => RepairKind::RestoreVolumeFile,
            VolumeStatus::NotInstalled
            | VolumeStatus::FailedVerification
            | VolumeStatus::OtherSource => RepairKind::ImportVolumeFile,
        };
        if official {
            actions.push(RepairAction {
                kind: RepairKind::DownloadOfficialVolume,
                lineage: volume.lineage.clone(),
            });
        }
        actions.push(RepairAction {
            kind: file,
            lineage: volume.lineage.clone(),
        });
    }
    actions
}

/// The note an article shows where an image of `volume` cannot be shown.
fn unavailable_image_note(volume: Option<&VolumeDependency>) -> String {
    match volume {
        None => "Image not installed: its image volume is not installed.".to_owned(),
        Some(VolumeDependency { lineage, status }) => match status {
            VolumeStatus::Present | VolumeStatus::NotInstalled => {
                format!("Image not installed: it is in image volume {lineage}.")
            }
            VolumeStatus::FileMissing => {
                format!("Image unavailable: image volume {lineage} is missing from storage.")
            }
            VolumeStatus::Damaged => format!("Image unavailable: image volume {lineage} is damaged."),
            VolumeStatus::FailedVerification => {
                format!("Image unavailable: image volume {lineage} failed verification.")
            }
            VolumeStatus::OtherSource => format!(
                "Image not installed: image volume {lineage} is present, but from another source, so it is not used."
            ),
        },
    }
}

/// An image an article uses that cannot be shown, and why.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UnavailableImage {
    /// Wikimedia file name, as in [`ArticlePage::images`]; empty if the
    /// article names the image only by digest.
    pub file: String,
    pub sha256: String,
    /// The volume that should hold it, with its state; `None` for an older
    /// pack naming several volumes and no per-image map.
    pub volume: Option<VolumeDependency>,
}

/// Why a visual was deliberately left out of a pack (REM-014.2): the
/// closed list of accepted categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OmissionCategory {
    /// The file states no licence.
    NoLicence,
    /// The file did not match what the wiki states.
    Unverifiable,
    /// Too large to pack, even as a rendering.
    TooLarge,
    /// It could not be converted for offline reading.
    NotConvertible,
    /// An interactive map the builder did not draw.
    MapNotDrawn,
}

impl From<wiki_model::OmissionCategory> for OmissionCategory {
    fn from(category: wiki_model::OmissionCategory) -> Self {
        use wiki_model::OmissionCategory as C;
        match category {
            C::NoLicence => Self::NoLicence,
            C::Unverifiable => Self::Unverifiable,
            C::TooLarge => Self::TooLarge,
            C::NotConvertible => Self::NotConvertible,
            C::MapNotDrawn => Self::MapNotDrawn,
        }
    }
}

/// A visual the pack deliberately left out, under an accepted category
/// (REM-014.2). Never a missing image: no volume holds it and there is
/// nothing to install or repair.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OmittedImage {
    /// The file title (`File:…`), or `map:<n>` for the n-th map.
    pub file: String,
    pub category: OmissionCategory,
    /// The reader's note for it, as shown in the article.
    pub reason: String,
    /// A short label for summaries, e.g. "too large to pack".
    pub label: String,
}

fn omitted_images(article: &Article) -> Vec<OmittedImage> {
    article
        .omitted_media
        .iter()
        .map(|omission| OmittedImage {
            file: omission.file.clone(),
            category: omission.category.into(),
            reason: wiki_source::reader_document::omission_note(omission.category).to_owned(),
            label: omission.category.label().to_owned(),
        })
        .collect()
}

/// One installed pack.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LibraryPack {
    /// The pack's identity (its manifest digest), used to remove it.
    pub digest: String,
    pub pack_id: String,
    pub kind: PackKind,
    pub project: String,
    /// `YYYYMMDD` Wikimedia snapshot.
    pub snapshot: String,
    /// Its place in a series, e.g. `enwiki/biology/03`; a newer version of
    /// the same lineage replaces it.
    pub lineage: String,
    pub version: u64,
    pub trust: PackTrust,
    pub trust_label: String,
    pub articles: u64,
    pub images: u64,
    pub bytes: u64,
    /// Article packs: image volumes they use that are not present. Kept for
    /// one release beside [`Self::volumes`] (owner decision 4).
    pub missing_volumes: Vec<String>,
    /// Article packs: every image volume they name, with its state.
    pub volumes: Vec<VolumeDependency>,
    /// Its text is installed and read (`condition` is `Ready`). Says nothing
    /// about images or trust.
    pub text_installed: bool,
    /// Every image volume it names is present (true for an image volume).
    pub images_complete: bool,
    /// What can be done about each volume that is not present.
    pub repair_actions: Vec<RepairAction>,
    /// False when the pack's file has gone (e.g. its storage was removed),
    /// or it failed verification under the current keys: its articles are
    /// not found until it returns or verifies again.
    pub available: bool,
    /// Why it is or is not read.
    pub condition: PackCondition,
}

/// `installed`: every installed pack, as [`store::Library::packs`] lists
/// them. An article pack's volume is present only if a ready one of its own
/// project and authority is (REM-004): another publisher's or a custom
/// volume of the same lineage does not stand in.
fn library_pack(pack: store::InstalledPack, installed: &[store::InstalledPack]) -> LibraryPack {
    let trust = trust_of(pack.trust);
    let volumes: Vec<VolumeDependency> = store::volume_dependencies(&pack, installed)
        .into_iter()
        .map(|dependency| VolumeDependency {
            lineage: dependency.lineage,
            status: dependency.status.into(),
        })
        .collect();
    LibraryPack {
        missing_volumes: volumes
            .iter()
            .filter(|volume| volume.status != VolumeStatus::Present)
            .map(|volume| volume.lineage.clone())
            .collect(),
        text_installed: pack.state == store::PackState::Ready,
        images_complete: volumes
            .iter()
            .all(|volume| volume.status == VolumeStatus::Present),
        repair_actions: repair_actions_for(pack.publisher.is_some(), &volumes),
        volumes,
        digest: pack.digest,
        pack_id: pack.pack_id,
        kind: pack.kind.into(),
        project: pack.project,
        snapshot: pack.snapshot,
        lineage: pack.lineage,
        version: pack.version,
        trust: trust.into(),
        trust_label: trust.label().to_owned(),
        articles: pack.articles,
        images: pack.images,
        bytes: pack.bytes,
        available: pack.available,
        condition: pack.state.into(),
    }
}

/// What the person is shown before a pack is installed: its header is
/// verified (and its signature, for an official pack) before any of its
/// content is read; every byte is then checked as it installs.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackReview {
    pub digest: String,
    pub pack_id: String,
    pub kind: PackKind,
    pub project: String,
    pub lineage: String,
    pub version: u64,
    pub trust: PackTrust,
    pub trust_label: String,
    pub articles: u64,
    pub images: u64,
    pub declared_bytes: u64,
    /// Plain-language licence of the pack's text and images (SEC-002).
    pub license_notice: String,
    /// It is installed but missing or damaged, and installing it restores
    /// that pack (REM-005).
    pub restores: bool,
}

pub(crate) fn pack_review(summary: &PackSummary) -> PackReview {
    let trust = match &summary.trust {
        Trust::Official { .. } => TrustStatus::VerifiedPublisher,
        Trust::Custom => TrustStatus::CustomIntegrityVerified,
    };
    PackReview {
        digest: summary.digest.clone(),
        pack_id: summary.pack_id.clone(),
        kind: summary.kind.into(),
        project: summary.project.clone(),
        lineage: summary.lineage.clone(),
        version: summary.version,
        trust: trust.into(),
        trust_label: trust.label().to_owned(),
        articles: summary.articles,
        images: summary.images,
        declared_bytes: summary.bytes,
        restores: summary.restores,
        license_notice: wiki_source::attribution::pack_license_notice(
            &summary.text_license,
            summary.images,
            &summary.image_volumes,
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackCredit {
    /// The Wikimedia file name, e.g. `Hypotenuse.svg`.
    pub file: String,
    pub creator: String,
    pub license: String,
    /// The file's Wikimedia description page; empty if unknown.
    pub source_link: String,
    /// How the stored image was derived from the original; empty if not.
    pub note: String,
}

/// The licence and image credits of an installed pack (SEC-002).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackNotices {
    pub digest: String,
    /// The text licence's display name.
    pub license_name: String,
    pub license_link: String,
    /// Distinct credits in the pack (at most the collection limit).
    pub total_credits: u64,
    /// More distinct credits existed than were collected.
    pub truncated: bool,
    pub offset: u64,
    pub credits: Vec<PackCredit>,
}

/// Most credits returned per [`OfflineLibrary::pack_notices`] call.
pub const MAX_NOTICE_PAGE: u32 = 100;
/// Most distinct credits gathered from one pack.
const MAX_NOTICE_CREDITS: usize = 20_000;

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// App-supplied pack bytes (e.g. an Android document-picker stream).
/// `read` returns at most `max_bytes`; an empty result means end of stream.
#[uniffi::export(with_foreign)]
pub trait PackSource: Send + Sync {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError>;
}

/// Asked once, after the pack's header (and signature) verified and before
/// any of its content is read. Returning false installs nothing. Called on
/// the installing thread.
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
    /// The digest of the installed pack the article opens from; empty for
    /// a saved article.
    pub pack: String,
}

/// One verified image of an installed pack.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PackImageFile {
    /// `image/png`, `image/jpeg`, `image/gif`, `image/webp` or
    /// `image/svg+xml`.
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
    /// Images it uses that cannot be shown, each with the volume that should
    /// hold it (REM-014). In `html` each has lost its source and shows a note
    /// instead. Empty for a saved article (its images are its own).
    pub unavailable_images: Vec<UnavailableImage>,
    /// Visuals deliberately left out of the pack, each with its accepted
    /// category and the note the article shows for it (REM-014.2). Empty
    /// for packs built before omissions were recorded.
    pub omitted_images: Vec<OmittedImage>,
}

/// The canonical library directory for `data_dir`, created if needed.
fn library_root(data_dir: String) -> Result<PathBuf, LibraryError> {
    let _doing = storage::operation("opening the library");
    let requested = PathBuf::from(&data_dir);
    if !requested.is_absolute() || data_dir.contains('\0') {
        return Err(LibraryError::InvalidInput);
    }
    std::fs::create_dir_all(&requested).map_err(storage::io_failed)?;
    // Resolve the app-supplied path once. Android's app directories sit
    // under /data/user/0, a system symlink to /data/data.
    std::fs::canonicalize(&requested).map_err(storage::io_failed)
}

/// One app-private offline library. Create a single instance per data
/// directory per process: it assumes exclusive ownership of that directory.
#[derive(uniffi::Object)]
pub struct OfflineLibrary {
    pub(crate) root: PathBuf,
    pub(crate) library: Library,
    /// Held while [`Self::remove_legacy_packs`] runs.
    legacy_removal: Mutex<()>,
    /// ADR 0010: the bundled embedding model and recent articles' vectors.
    embeddings: crate::article_vectors::ArticleEmbeddings,
}

/// The text licence of articles saved from Wikipedia (UX-004).
pub const SAVED_TEXT_LICENSE: &str = "CC-BY-SA-4.0";

impl OfflineLibrary {
    /// The library at `root` (already canonical), trusting `keyring`.
    pub(crate) fn open_with_keyring(
        root: PathBuf,
        keyring: &[wiki_pack_format::signature::TrustedKey],
    ) -> Result<Arc<Self>, LibraryError> {
        Self::open_reporting(root, keyring, &|_, _| {})
    }

    /// [`Self::open_with_keyring`], reporting the upgrade of an older library.
    fn open_reporting(
        root: PathBuf,
        keyring: &[wiki_pack_format::signature::TrustedKey],
        progress: &dyn Fn(u64, u64),
    ) -> Result<Arc<Self>, LibraryError> {
        let _doing = storage::operation("opening the library");
        std::fs::create_dir_all(root.join(HOLDING_DIR)).map_err(storage::io_failed)?;
        let library = Library::open_with_progress(&root.join(LIBRARY_DIR), keyring, progress)?;
        // REM-008: saves of earlier versions move into the library, a bounded
        // amount per open; any left (or a failure) stay readable where they
        // are and move on a later open.
        library.use_old_saves(&root);
        let started = std::time::Instant::now();
        let _ = library.migrate_saved(&|| started.elapsed() > SAVED_MIGRATION_BUDGET, &mut |_| {});
        Ok(Arc::new(Self {
            root,
            library,
            legacy_removal: Mutex::new(()),
            embeddings: Default::default(),
        }))
    }

    fn installed(&self, pack: store::InstalledPack) -> Result<LibraryPack, LibraryError> {
        Ok(library_pack(pack, &self.library.packs()?))
    }
}

#[uniffi::export]
impl OfflineLibrary {
    /// Open (creating if needed) the library at an absolute app-private
    /// directory. Clears what an interrupted install left behind.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, LibraryError> {
        Self::open_with_keyring(library_root(data_dir)?, OFFICIAL_KEYS)
    }

    /// [`Self::new`], telling `observer` how far the upgrade of a library an
    /// earlier app version wrote has got (REM-021.4). It can take many
    /// minutes; an app that opens the library for a person uses this one.
    #[uniffi::constructor]
    pub fn new_reporting_upgrade(
        data_dir: String,
        observer: Arc<dyn LibraryUpgradeObserver>,
    ) -> Result<Arc<Self>, LibraryError> {
        Self::open_reporting(library_root(data_dir)?, OFFICIAL_KEYS, &|done, total| {
            observer.progress(done, total)
        })
    }

    /// Verify and install a pack streamed by the app (no seeking needed),
    /// reading at most `max_bytes`. `reviewer` sees the pack once its header
    /// verified and must approve before any content is read. A pack whose
    /// exact copy or newer version is installed is refused after its header.
    pub fn install_pack_stream(
        &self,
        source: Arc<dyn PackSource>,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
    ) -> Result<LibraryPack, LibraryError> {
        let _doing = storage::operation("installing a pack");
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let reader = std::io::BufReader::with_capacity(SOURCE_CHUNK, SourceReader(source));
        let installed = self.library.install(reader, max_bytes, |summary| {
            reviewer.approve(pack_review(summary))
        })?;
        self.installed(installed)
    }

    /// Verify and install a pack the app already has in a local file (a
    /// folder import's copy). On the library's storage the file is moved
    /// into the library, not copied; if refused, it is left where it was.
    pub fn install_pack_file(
        &self,
        pack_path: String,
        reviewer: Arc<dyn InstallReviewer>,
        max_bytes: u64,
    ) -> Result<LibraryPack, LibraryError> {
        let _doing = storage::operation("installing a pack");
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let path = PathBuf::from(&pack_path);
        if !path.is_absolute() || !path.is_file() {
            return Err(LibraryError::InvalidInput);
        }
        let installed = self.library.install_file(&path, max_bytes, |summary| {
            reviewer.approve(pack_review(summary))
        })?;
        self.installed(installed)
    }

    /// Whether installing the pack `source` streams would change nothing
    /// (its exact copy or a newer version is installed), after reading only
    /// its header. A folder import uses it to skip copying such a pack.
    pub fn pack_is_installed(
        &self,
        source: Arc<dyn PackSource>,
        max_bytes: u64,
    ) -> Result<bool, LibraryError> {
        let _doing = storage::operation("checking a pack");
        if max_bytes == 0 || max_bytes > MAX_PACK_BYTES {
            return Err(LibraryError::InvalidInput);
        }
        let reader = std::io::BufReader::with_capacity(SOURCE_CHUNK, SourceReader(source));
        Ok(self.library.is_installed(reader, max_bytes)?)
    }

    /// The directory where the app should put a pack copy before calling
    /// [`Self::install_pack_file`]: on the library's storage, so installing
    /// moves it rather than copying it.
    pub fn holding_dir(&self) -> String {
        self.root.join(HOLDING_DIR).to_string_lossy().into_owned()
    }

    /// Installed packs, article packs and image volumes, by lineage then
    /// version.
    pub fn list_packs(&self) -> Result<Vec<LibraryPack>, LibraryError> {
        let _doing = storage::operation("listing packs");
        let installed = self.library.packs()?;
        Ok(installed
            .iter()
            .cloned()
            .map(|pack| library_pack(pack, &installed))
            .collect())
    }

    /// Whether search covers the library, as checked when it opened (or
    /// last checked or rebuilt). Anything but `Ready` means search returns
    /// `SearchNeedsRebuild` until [`Self::rebuild_search`] runs.
    pub fn search_state(&self) -> SearchIndexState {
        self.library.search_health().into()
    }

    /// Check the search index again. `deep` also runs SQLite's integrity
    /// check of the whole index (slower; for a diagnostics screen).
    pub fn check_search(&self, deep: bool) -> SearchIndexState {
        self.library.check_search(deep).into()
    }

    /// Rebuild the search index from the installed packs, with no network
    /// (REM-006). Run off the main thread; `observer` gets (articles done,
    /// articles in all) and can stop it, leaving the old index as it was.
    /// Packs whose articles no longer read are recorded as damaged and
    /// listed in the result.
    pub fn rebuild_search(
        &self,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<SearchRebuildResult, LibraryError> {
        let _doing = storage::operation("rebuilding search");
        let report = self
            .library
            .rebuild_search(&|| observer.is_cancelled(), &|done, total| {
                observer.progress(done, total)
            })?;
        Ok(SearchRebuildResult {
            articles: report.articles,
            damaged_packs: report.damaged_packs,
        })
    }

    /// Merge the search index's segments so the first search after a launch
    /// reads fewer of them (REM-017.3). Call it off the main thread after
    /// the last of a batch of installs or removals, and once after opening.
    /// It runs in short steps that each commit, so searching, reading and
    /// installing carry on while it runs; it changes no search result;
    /// `observer.is_cancelled()` stops it between steps; and a crash or a
    /// stop leaves a whole index that a later call carries on from. On a
    /// merged library it returns at once. Does nothing while search needs
    /// a rebuild.
    pub fn merge_search_index(
        &self,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<SearchMergeResult, LibraryError> {
        let _doing = storage::operation("merging the search index");
        let report = self
            .library
            .merge_search_index(&|| observer.is_cancelled())?;
        Ok(SearchMergeResult {
            segments_before: report.segments_before.unwrap_or(0),
            segments_after: report.segments_after.unwrap_or(0),
            steps: report.steps,
            settled: report.settled,
        })
    }

    /// Read the search index's article lengths and term index once, so the
    /// first search after opening finds them in memory instead of reading
    /// a page of the file for each article it ranks (REM-017.3). Call it
    /// off the main thread right after opening; it changes nothing, holds
    /// the library for one short step at a time, and
    /// `observer.is_cancelled()` stops it between steps.
    pub fn warm_search_index(
        &self,
        observer: Arc<dyn DownloadObserver>,
    ) -> Result<SearchWarmResult, LibraryError> {
        let _doing = storage::operation("warming the search index");
        let report = self.library.warm_search(&|| observer.is_cancelled())?;
        Ok(SearchWarmResult {
            length_rows: report.length_rows,
            index_rows: report.index_rows,
            stopped: report.stopped,
        })
    }

    /// Remove an installed pack. An image volume still used by installed
    /// article packs is refused with `ImagesInUse`.
    pub fn remove_pack(&self, digest: String) -> Result<(), LibraryError> {
        let _doing = storage::operation("removing a pack");
        if !valid_digest(&digest) {
            return Err(LibraryError::InvalidInput);
        }
        Ok(self.library.remove(&digest)?)
    }

    /// Whether packs in the format before ADR 0012 are still on the device.
    /// This app cannot read them; [`Self::remove_legacy_packs`] frees their
    /// space. Cheap: it only looks for their directories.
    pub fn has_legacy_packs(&self) -> bool {
        wiki_store::legacy_store::legacy_store_present(&self.root)
    }

    /// Delete the packs in the format before ADR 0012 (and the images only
    /// they used). It can take minutes for a large old library; it can be
    /// stopped and run again. Installed packs, saved articles (with their
    /// images) and settings are kept; if a saved article's image list
    /// cannot be read, nothing is deleted that it might own (REM-001).
    pub fn remove_legacy_packs(&self) -> Result<(), LibraryError> {
        let _doing = storage::operation("removing old packs");
        let _running = self
            .legacy_removal
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        wiki_store::legacy_store::remove_legacy_store(&self.root).map_err(storage::io_failed)
    }

    /// Full-text search of every installed article, best match first, then
    /// saved articles whose title contains every word of the query (UX-004).
    /// One index ranks the whole library; an article several packs hold is
    /// listed once, from the copy that opens.
    pub fn search(&self, query: String, limit: u32) -> Result<Vec<SearchHit>, LibraryError> {
        let _doing = storage::operation("searching");
        if query.trim().is_empty() || query.len() > MAX_QUERY_BYTES || limit == 0 {
            return Err(LibraryError::InvalidInput);
        }
        let limit = limit.min(MAX_RESULTS) as usize;
        // UX-004: saved articles whose title contains every word of the query
        // are ranked with the packs' articles (REM-022.2).
        let words: Vec<String> = query
            .split(|c: char| c.is_whitespace() || c == '_')
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect();
        let mut saved = self
            .library
            .saved_titles_matching(&words, MAX_SAVED_CANDIDATES)?;
        if self.library.old_saves_remain()? {
            saved.extend(wiki_store::saved_articles::list_saved_articles(&self.root)?);
        }
        let mut hits = Vec::new();
        // The library's order is the result. It takes articles with every
        // word of the query first, any word only when no pack has them all
        // (MOBPACK-002), titles first (REM-017.3).
        for hit in self.library.search_with_saved(&query, limit, &saved)? {
            let pack = self
                .library
                .article_pack(&hit.key.project, hit.key.page_id)?
                .unwrap_or_default();
            hits.push(SearchHit {
                project: hit.key.project,
                page_id: hit.key.page_id,
                revision_id: hit.revision_id,
                title: hit.title,
                pack,
            });
        }
        Ok(hits)
    }

    /// The licence and image credits of an installed pack, read from the
    /// pack on disk with no network (SEC-002). Credits are distinct, in a
    /// fixed order, at most [`MAX_NOTICE_PAGE`] per call starting at
    /// `offset`. Every article read is checked against its digest.
    pub fn pack_notices(
        &self,
        digest: String,
        offset: u64,
        limit: u32,
    ) -> Result<PackNotices, LibraryError> {
        let _doing = storage::operation("reading pack notices");
        if !valid_digest(&digest) || limit == 0 {
            return Err(LibraryError::InvalidInput);
        }
        let pack = self
            .library
            .pack(&digest)?
            .ok_or(LibraryError::NotInstalled)?;
        let license = wiki_source::attribution::text_license_notice(Some(&pack.text_license));
        let found = match pack.kind {
            StoreKind::Articles => self.library.media_credits(&digest, MAX_NOTICE_CREDITS)?,
            StoreKind::Images => store::MediaCredits::default(),
        };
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
            digest,
            license_name: license.name,
            license_link: license.link.unwrap_or_default(),
            total_credits,
            truncated: found.truncated,
            offset,
            credits,
        })
    }

    /// One image of an installed pack, or else of a saved article (UX-004),
    /// by SHA-256, re-hashed on every read; `None` if none holds it.
    pub fn read_image(&self, sha256: String) -> Result<Option<PackImageFile>, LibraryError> {
        let _doing = storage::operation("reading an image");
        // Volumes, then the saves' own store, by index (REM-008).
        if let Some((mime, bytes)) = self.library.image(&sha256)? {
            return Ok(Some(PackImageFile { mime, bytes }));
        }
        // Saves of earlier versions not moved in yet.
        if !self.library.old_saves_remain()? {
            return Ok(None);
        }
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

    /// Open one article, sanitized for display with images under
    /// [`wiki_source::reader_document::READER_IMAGE_BASE`]; `None` if neither
    /// an installed pack nor the saved articles hold it.
    pub fn open_page(
        &self,
        project: String,
        page_id: u64,
    ) -> Result<Option<ArticlePage>, LibraryError> {
        let _doing = storage::operation("reading an article");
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
        let _doing = storage::operation("reading an article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let Some((article, text_license, pack)) = self.open_article_with_source(&key)? else {
            return Ok(None);
        };
        let sources =
            wiki_source::reader_document::PackImageSources::for_article(&article, image_base);
        let html = wiki_source::reader_document::sanitize_pack_article_html(
            &article.rendered_html,
            &sources,
        );
        let unavailable_images =
            self.unavailable_images(&article.key, pack.as_deref(), &sources.by_file)?;
        let notes: std::collections::HashMap<String, String> = unavailable_images
            .iter()
            .map(|image| {
                (
                    image.sha256.clone(),
                    unavailable_image_note(image.volume.as_ref()),
                )
            })
            .collect();
        let html = wiki_source::reader_document::mark_unavailable_images(&html, image_base, &notes);
        let mut still_images: Vec<String> = sources.stills.into_iter().collect();
        still_images.sort();
        Ok(Some(ArticlePage {
            unavailable_images,
            omitted_images: omitted_images(&article),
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

    /// The article from an installed pack (with that pack's text licence and
    /// digest), or else the saved copy (Wikipedia's CC BY-SA 4.0, no pack);
    /// `None` if neither holds it.
    pub(crate) fn open_article_with_source(
        &self,
        key: &ArticleKey,
    ) -> Result<Option<SourcedArticle>, LibraryError> {
        let _doing = storage::operation("reading an article");
        if let Some((article, license, pack)) = self.find_pack_article(key)? {
            return Ok(Some((article, license, Some(pack))));
        }
        let Some(article) = self.saved_copy(key)? else {
            return Ok(None);
        };
        // A save made from a pack keeps that pack's text licence.
        let license = self
            .library
            .saved_text_license(key)?
            .unwrap_or_else(|| SAVED_TEXT_LICENSE.to_owned());
        Ok(Some((article, Some(license), None)))
    }

    /// Of an article's images (`by_file`: file name → SHA-256), those no
    /// installed volume holds and no save owns, with the state of the volume
    /// that should hold each (REM-014).
    fn unavailable_images(
        &self,
        key: &ArticleKey,
        pack: Option<&str>,
        by_file: &std::collections::HashMap<String, String>,
    ) -> Result<Vec<UnavailableImage>, LibraryError> {
        let _doing = storage::operation("reading an article");
        // A saved copy can miss images too: ones that were not on the device
        // when it was saved from a pack. (An earlier version's copy not yet
        // moved in holds all of its own.)
        if pack.is_none() && self.library.saved_article(key)?.is_none() {
            return Ok(Vec::new());
        }
        let pack = pack.unwrap_or_default();
        let mut digests: Vec<String> = by_file.values().cloned().collect();
        digests.sort();
        digests.dedup();
        let missing = self.library.missing_images(pack, &digests)?;
        if missing.is_empty() {
            return Ok(Vec::new());
        }
        let installed = self.library.packs()?;
        let volumes: Vec<store::VolumeDependency> = installed
            .iter()
            .find(|candidate| candidate.digest == pack)
            .map(|pack| store::volume_dependencies(pack, &installed))
            .unwrap_or_default();
        let mut images: Vec<UnavailableImage> = missing
            .into_iter()
            .map(|image| {
                let mut files: Vec<&String> = by_file
                    .iter()
                    .filter(|(_, sha)| sha.eq_ignore_ascii_case(&image.sha256))
                    .map(|(file, _)| file)
                    .collect();
                files.sort();
                UnavailableImage {
                    file: files
                        .first()
                        .map(|file| (*file).clone())
                        .unwrap_or_default(),
                    volume: image.volume.map(|lineage| {
                        let status = volumes
                            .iter()
                            .find(|volume| volume.lineage == lineage)
                            .map_or(VolumeStatus::NotInstalled, |volume| volume.status.into());
                        VolumeDependency { lineage, status }
                    }),
                    sha256: image.sha256,
                }
            })
            .collect();
        images.sort_by(|a, b| a.file.cmp(&b.file).then(a.sha256.cmp(&b.sha256)));
        Ok(images)
    }

    /// The winning installed copy of an article, with its pack's text
    /// licence and the pack's digest.
    pub(crate) fn find_pack_article(
        &self,
        key: &ArticleKey,
    ) -> Result<Option<(Article, Option<String>, String)>, LibraryError> {
        let _doing = storage::operation("reading an article");
        Ok(self
            .library
            .article_with_source(&key.project, key.page_id)?
            .map(|found| (found.article, Some(found.text_license), found.pack)))
    }
}

/// An article, its text licence, and the digest of the pack it came from
/// (`None` for a saved copy).
type SourcedArticle = (Article, Option<String>, Option<String>);

/// The data directory's library, for tests in other modules.
#[cfg(test)]
pub(crate) fn library_dir(root: &std::path::Path) -> PathBuf {
    root.join(LIBRARY_DIR)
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
    /// Work offline is on: nothing was sent, or the request was stopped.
    WorkingOffline,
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
            E::Rejected | E::OutputLimit => Self::Rejected,
            E::Timeout | E::Cancelled => Self::Timeout,
            E::Transport => Self::Network,
            E::InvalidResponse => Self::InvalidResponse,
            E::WorkingOffline => Self::WorkingOffline,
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

/// Tell Rust the app's Work offline switch. While it is on, no connection is
/// made to an AI server (on this device, the local network or the internet)
/// or for packs, models or Wikipedia, and one in progress is stopped. The
/// on-device model is unaffected.
#[uniffi::export]
pub fn set_work_offline(work_offline: bool) {
    wiki_core::work_offline::global().set_offline(work_offline);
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
    /// The reply was cut off at the output limit, for example because the
    /// model spent it all thinking, so there is no complete answer. Not a
    /// refusal; a shorter question or a model that thinks less may work.
    OutputLimit,
    /// Work offline is on: nothing was sent to the model server or provider,
    /// or the request to it was stopped.
    WorkingOffline,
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
            E::OutputLimit => Self::OutputLimit,
            other => match HostedAiError::from(other) {
                HostedAiError::NotReady => Self::NotReady,
                HostedAiError::Rejected => Self::Rejected,
                HostedAiError::Timeout => Self::Timeout,
                HostedAiError::Network => Self::Network,
                HostedAiError::InvalidResponse => Self::InvalidResponse,
                HostedAiError::InvalidKey | HostedAiError::InvalidRequest => Self::InvalidInput,
                HostedAiError::WorkingOffline => Self::WorkingOffline,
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

/// What to ask, of which installed article, and where.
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
    /// Work offline is on: the server was not contacted.
    WorkingOffline,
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
            S::Provider(P::WorkingOffline) => Self::WorkingOffline,
            S::Provider(P::Timeout) => Self::Timeout,
            S::Provider(P::Transport) => Self::Unreachable,
            S::Provider(P::InvalidRequest | P::DestinationNotAllowed | P::Unsupported) => {
                Self::InvalidEndpoint
            }
            S::Provider(P::Rejected | P::OutputLimit | P::InvalidResponse) => Self::InvalidResponse,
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

/// What to ask a local server about an installed article.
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
    /// Test-only: the model's runtime fails as the request starts.
    #[cfg(test)]
    broken_runtime: bool,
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
            #[cfg(test)]
            broken_runtime: false,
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
        #[cfg(test)]
        if self.broken_runtime {
            // What the on-device runtime reports when llama.cpp itself fails.
            return Err(wiki_ai::ProviderError::Transport);
        }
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

    /// The `summarise_turns` exchanges the model reads to write that summary,
    /// oldest first (citation markers removed). Disclose them too.
    pub fn turns_to_summarise(&self) -> Vec<ChatTurn> {
        self.thread
            .turns
            .iter()
            .take(self.preview.summarise_turns())
            .map(|(question, answer)| ChatTurn {
                question: question.clone(),
                answer: wiki_ai::rag::strip_citation_markers(answer),
            })
            .collect()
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
        // Consent was for the history as reviewed: send none of it once it
        // was cleared, turned off, deleted or changed.
        {
            let state = history.open()?;
            // A deleted thread cannot be read; it has changed all the same.
            if state.personal_generation().map_err(store_error)? != self.generation
                || crate::article_chat::prior_turns_for_thread(&state, &self.article, thread_id)
                    .ok()
                    .as_ref()
                    != Some(&self.thread)
            {
                return Err(ChatError::PreviewChanged);
            }
        }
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
            .map_err(chat_state)?;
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
        wiki_store::user_state::UserState::open(&self.database).map_err(chat_state)
    }

    fn generation(&self) -> Result<u64, ChatError> {
        self.open()?.personal_generation().map_err(chat_state)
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
        other => chat_state(other),
    }
}

/// REM-021.6: chat errors carry no detail, so the cause is only logged.
fn chat_state(error: wiki_store::user_state::UserStateError) -> ChatError {
    storage::report(&error.cause());
    ChatError::Storage
}

fn chat_io(error: std::io::Error) -> ChatError {
    storage::report(&wiki_store::diagnosis::io_cause(&error));
    ChatError::Storage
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
        std::fs::create_dir_all(&requested).map_err(chat_io)?;
        let root = std::fs::canonicalize(&requested).map_err(chat_io)?;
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
        let (article, snapshot_id) = self
            .find_pack_article(&key)
            .map(|found| found.map(|(article, _, pack)| (article, Some(pack))))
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
        let _doing = storage::operation("preparing an article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        let (article, _, _) = self
            .find_pack_article(&key)?
            .ok_or(LibraryError::NotInstalled)?;
        self.embeddings
            .prepare(&article)
            .map_err(|_| storage::failed("article vectors"))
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
    /// Images it uses that cannot be shown, each with the volume that should
    /// hold it (REM-014); in `document` each shows a note instead.
    pub unavailable_images: Vec<UnavailableImage>,
    /// Visuals deliberately left out of the pack (REM-014.2).
    pub omitted_images: Vec<OmittedImage>,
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

fn reader_page_with(article: Article, document: String) -> ReaderPage {
    use wiki_source::reader_document::{ARTICLE_PATH, READER_ORIGIN};
    let omitted = omitted_images(&article);
    ReaderPage {
        base_url: format!(
            "{READER_ORIGIN}{ARTICLE_PATH}{}",
            encode_title_path(&article.title)
        ),
        project: article.key.project,
        page_id: article.key.page_id,
        revision_id: article.revision.revision_id,
        title: article.title,
        omitted_images: omitted,
        display_title: article.display_title,
        document,
        unavailable_images: Vec::new(),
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
    /// passage highlighted. `None` if no installed pack holds exactly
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
        let _doing = storage::operation("reading an article");
        use wiki_source::reader_document::{reader_document_with_citation, CitedPassage};
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        if block_id.is_empty() || block_id.len() > 512 {
            return Err(LibraryError::InvalidInput);
        }
        let Some((article, _, pack)) = self
            .find_pack_article(&key)?
            .filter(|(article, _, _)| article.revision.revision_id == revision_id)
        else {
            return Ok(None);
        };
        let Some((document, passage)) =
            reader_document_with_citation(&article, reader_theme(dark), &block_id)
        else {
            return Ok(None);
        };
        Ok(Some(CitedReaderPage {
            page: self.marked_reader_page(article, Some(&pack), document)?,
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
        let _doing = storage::operation("reading an article");
        let key = ArticleKey { project, page_id };
        key.validate().map_err(|_| LibraryError::InvalidInput)?;
        self.open_article_with_source(&key)?
            .map(|(article, _, pack)| {
                let document =
                    wiki_source::reader_document::reader_document(&article, reader_theme(dark));
                self.marked_reader_page(article, pack.as_deref(), document)
            })
            .transpose()
    }

    /// Resolve an article title (an in-app link, a title or installed
    /// redirect) within the installed packs, then among saved articles.
    /// `None` means neither has it.
    pub fn open_reader_title(
        &self,
        project: String,
        title: String,
        dark: bool,
    ) -> Result<Option<ReaderPage>, LibraryError> {
        let _doing = storage::operation("reading an article");
        let probe = ArticleKey {
            project: project.clone(),
            page_id: 1,
        };
        probe.validate().map_err(|_| LibraryError::InvalidInput)?;
        if !wiki_model::valid_navigation_title(&title) {
            return Err(LibraryError::InvalidInput);
        }
        if let Some(key) = self.library.lookup_title(&project, &title)? {
            if let Some((article, _, pack)) = self.find_pack_article(&key)? {
                let document =
                    wiki_source::reader_document::reader_document(&article, reader_theme(dark));
                return self
                    .marked_reader_page(article, Some(&pack), document)
                    .map(Some);
            }
        }
        // A saved article opens by its title as search finds it (found on
        // the desktop, 2026-12-23).
        let Some(key) = self.library.lookup_saved_title(&project, &title)? else {
            return Ok(None);
        };
        self.open_article_with_source(&key)?
            .map(|(article, _, pack)| {
                let document =
                    wiki_source::reader_document::reader_document(&article, reader_theme(dark));
                self.marked_reader_page(article, pack.as_deref(), document)
            })
            .transpose()
    }
}

impl OfflineLibrary {
    /// A reader page whose images no installed volume holds show a note
    /// instead (REM-014). `pack`: the article's pack; `None` for a saved
    /// copy, whose images are its own.
    fn marked_reader_page(
        &self,
        article: Article,
        pack: Option<&str>,
        document: String,
    ) -> Result<ReaderPage, LibraryError> {
        use wiki_source::reader_document::{
            mark_unavailable_images, PackImageSources, READER_IMAGE_BASE,
        };
        let sources = PackImageSources::for_article(&article, READER_IMAGE_BASE);
        let unavailable = self.unavailable_images(&article.key, pack, &sources.by_file)?;
        let notes: std::collections::HashMap<String, String> = unavailable
            .iter()
            .map(|image| {
                (
                    image.sha256.clone(),
                    unavailable_image_note(image.volume.as_ref()),
                )
            })
            .collect();
        let document = mark_unavailable_images(&document, READER_IMAGE_BASE, &notes);
        let mut page = reader_page_with(article, document);
        page.unavailable_images = unavailable;
        Ok(page)
    }
}

#[cfg(test)]
mod repair_action_tests {
    use super::*;

    fn volume(lineage: &str, status: VolumeStatus) -> VolumeDependency {
        VolumeDependency {
            lineage: lineage.into(),
            status,
        }
    }

    /// REM-014 (owner decision 5): an official pack's missing volume can be
    /// downloaded and imported from a file; a custom pack's only imported.
    /// A volume whose file went or was damaged is restored; one present is
    /// left alone; another source's volume is replaced by importing.
    #[test]
    fn repair_actions_follow_each_volumes_state_and_the_packs_authority() {
        let volumes = [
            volume("a", VolumeStatus::Present),
            volume("b", VolumeStatus::NotInstalled),
            volume("c", VolumeStatus::FileMissing),
            volume("d", VolumeStatus::Damaged),
            volume("e", VolumeStatus::OtherSource),
            volume("f", VolumeStatus::FailedVerification),
        ];
        let kinds = |official| -> Vec<(String, RepairKind)> {
            repair_actions_for(official, &volumes)
                .into_iter()
                .map(|action| (action.lineage, action.kind))
                .collect()
        };
        use RepairKind::RestoreVolumeFile as Restore;
        use RepairKind::{DownloadOfficialVolume as Download, ImportVolumeFile as Import};
        assert_eq!(
            kinds(false),
            [
                ("b", Import),
                ("c", Restore),
                ("d", Restore),
                ("e", Import),
                ("f", Import)
            ]
            .map(|(l, k)| (l.to_string(), k))
        );
        assert_eq!(
            kinds(true),
            [
                ("b", Download),
                ("b", Import),
                ("c", Download),
                ("c", Restore),
                ("d", Download),
                ("d", Restore),
                ("e", Download),
                ("e", Import),
                ("f", Download),
                ("f", Import),
            ]
            .map(|(l, k)| (l.to_string(), k))
        );
        assert_eq!(
            unavailable_image_note(Some(&volume("e", VolumeStatus::OtherSource))),
            "Image not installed: image volume e is present, but from another source, so it is not used."
        );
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
use crate::storage;
use wiki_pack_format::publisher_catalog::Catalog;

impl From<OfficialError> for LibraryError {
    fn from(error: OfficialError) -> Self {
        match error {
            OfficialError::Download(DownloadError::Cancelled) => Self::Cancelled,
            OfficialError::Download(DownloadError::Storage(cause))
            | OfficialError::Storage(cause) => storage::failed(&cause),
            OfficialError::Download(_) => Self::Network,
            OfficialError::Catalog(_) => Self::CatalogRejected,
            OfficialError::NotInCatalog => Self::InvalidInput,
            OfficialError::Mismatch => Self::VerificationFailed,
            OfficialError::Install(error) => error.into(),
        }
    }
}

/// One pack the verified official catalog offers.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OfficialPackInfo {
    pub pack_id: String,
    pub kind: PackKind,
    pub project: String,
    /// `YYYYMMDD` Wikimedia snapshot.
    pub snapshot: String,
    pub lineage: String,
    pub version: u64,
    pub title: String,
    /// Exact download size of this pack.
    pub bytes: u64,
    /// What downloading it fetches in all: this pack and the image volumes
    /// it needs that are not installed.
    pub download_bytes: u64,
    /// Already downloaded by interrupted earlier attempts.
    pub downloaded_bytes: u64,
    /// Free space needed to finish: the rest of the download (it is moved
    /// into the library, not copied).
    pub required_free_bytes: u64,
    /// This exact pack is installed.
    pub installed: bool,
    /// UPD-002: an older version of this pack is installed, which installing
    /// this one replaces.
    pub updates_version: Option<u64>,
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

/// How far the upgrade of an older library has got (REM-021.4). Called on the
/// opening thread, only when there is something to upgrade: (0, 0) until the
/// work is counted, then rows copied and rows in all. Rows take very
/// different times, and after the last one the new database is still being
/// flushed. It cannot be cancelled.
#[uniffi::export(with_foreign)]
pub trait LibraryUpgradeObserver: Send + Sync {
    fn progress(&self, done: u64, total: u64);
}

/// Progress and cancellation for catalog refreshes, pack downloads and
/// search rebuilds. Called on the working thread.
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
        let updates = official_packs::available_updates(&self.library, &catalog);
        let packs = catalog
            .packs
            .iter()
            .map(|pack| {
                let files = official_packs::plan(&self.library, &catalog, &pack.pack_id)
                    .unwrap_or_else(|_| vec![pack.clone()]);
                let download_bytes: u64 = files.iter().map(|file| file.bytes).sum();
                let downloaded: u64 = files
                    .iter()
                    .map(|file| {
                        official_packs::partial_bytes(&self.root, &file.pack_id).min(file.bytes)
                    })
                    .sum();
                OfficialPackInfo {
                    pack_id: pack.pack_id.clone(),
                    kind: pack.pack_kind().map_or(PackKind::Articles, PackKind::from),
                    project: pack.project.clone(),
                    snapshot: pack.snapshot.clone(),
                    lineage: pack.lineage.clone(),
                    version: pack.version,
                    title: pack.title.clone(),
                    bytes: pack.bytes,
                    download_bytes,
                    downloaded_bytes: downloaded,
                    required_free_bytes: download_bytes - downloaded,
                    installed: official_packs::is_installed(&self.library, pack),
                    updates_version: updates
                        .iter()
                        .find(|update| update.pack.pack_id == pack.pack_id)
                        .map(|update| update.installed.version),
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

    fn download_from(
        &self,
        source: &OfficialSource,
        pack_id: &str,
        observer: &dyn DownloadObserver,
        reviewer: &dyn InstallReviewer,
    ) -> Result<Vec<LibraryPack>, LibraryError> {
        let _doing = storage::operation("downloading a pack");
        let installed = official_packs::download_and_install(
            &self.root,
            &self.library,
            source,
            pack_id,
            &|| observer.is_cancelled(),
            &|done, total| observer.progress(done, total),
            &mut |summary| reviewer.approve(pack_review(summary)),
        )?;
        let all = self.library.packs()?;
        Ok(installed
            .into_iter()
            .map(|pack| library_pack(pack, &all))
            .collect())
    }
}

#[uniffi::export]
impl OfflineLibrary {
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
        let _doing = storage::operation("checking for official packs");
        let source = production_source()?;
        let catalog =
            official_packs::refresh_catalog(&self.root, &source, &|| observer.is_cancelled())?;
        Ok(self.catalog_info(catalog))
    }

    /// The pack ID to pass to [`Self::download_official_pack`] to download
    /// the official image volume of `lineage` on its own, as an installed
    /// article pack's `DownloadOfficialVolume` repair action needs (REM-014).
    /// Read from the last verified catalog, with no network access; `None`
    /// before the first refresh or if the catalog does not list it.
    pub fn official_volume_pack_id(&self, lineage: String) -> Option<String> {
        let keyring = production_source().ok()?.keyring;
        let catalog = official_packs::stored_catalog(&self.root, &keyring)?;
        official_packs::volume_pack_id(&catalog, &lineage).map(str::to_owned)
    }

    /// Download (resuming any earlier attempt) and install an official pack
    /// listed in the verified catalog, after the image volumes it needs
    /// that are not installed. `reviewer` sees each pack, labelled Verified
    /// publisher, once its signature verified. A newer version of an
    /// installed pack replaces it (UPD-002). Returns the packs installed.
    pub fn download_official_pack(
        &self,
        pack_id: String,
        observer: Arc<dyn DownloadObserver>,
        reviewer: Arc<dyn InstallReviewer>,
    ) -> Result<Vec<LibraryPack>, LibraryError> {
        let _doing = storage::operation("downloading a pack");
        let source = production_source()?;
        self.download_from(&source, &pack_id, observer.as_ref(), reviewer.as_ref())
    }
}

#[cfg(test)]
mod upgrade_tests {
    use super::*;
    use crate::official_packs::tests::temp;

    #[derive(Default)]
    struct Seen(std::sync::Mutex<Vec<(u64, u64)>>);
    impl LibraryUpgradeObserver for Seen {
        fn progress(&self, done: u64, total: u64) {
            self.0.lock().unwrap().push((done, total));
        }
    }

    /// The smallest version 6 library: one pack and one article, keyed by the
    /// pack's digest. The migration itself is tested in wiki-store.
    fn version_6_library(root: &std::path::Path) {
        let dir = root.join(LIBRARY_DIR);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("library.sqlite")).unwrap();
        conn.execute_batch(
            "CREATE TABLE packs (
               digest TEXT PRIMARY KEY, kind TEXT NOT NULL, pack_id TEXT NOT NULL,
               project TEXT NOT NULL, snapshot TEXT NOT NULL, lineage TEXT NOT NULL,
               version INTEGER NOT NULL, publisher TEXT, key_id TEXT,
               articles INTEGER NOT NULL, images INTEGER NOT NULL, bytes INTEGER NOT NULL,
               image_volumes TEXT NOT NULL, text_license TEXT NOT NULL, state TEXT NOT NULL,
               authority TEXT NOT NULL);
             CREATE TABLE articles (
               pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
               project TEXT NOT NULL, page_id INTEGER NOT NULL, title TEXT NOT NULL,
               revision_id INTEGER NOT NULL, wikidata_id TEXT, frame_offset INTEGER NOT NULL,
               frame_bytes INTEGER NOT NULL, frame_sha256 BLOB NOT NULL,
               fts_rowid INTEGER UNIQUE, PRIMARY KEY (project, page_id, pack));
             INSERT INTO packs VALUES ('aa', 'articles', 'old-pack', 'enwiki', '2026-01-01',
               'old-pack', 1, NULL, NULL, 1, 0, 1, '[]', 'CC-BY-SA-4.0', 'ready', 'custom');
             INSERT INTO articles VALUES ('aa', 'enwiki', 1, 'Atom', 2, NULL, 0, 1,
               zeroblob(32), NULL);
             PRAGMA user_version = 6;",
        )
        .unwrap();
    }

    #[test]
    fn opening_an_older_library_reports_its_upgrade() {
        let dir = temp("ffi-upgrade");
        let data = dir.join("data");
        version_6_library(&data);
        let seen = Arc::new(Seen::default());
        let open = || {
            OfflineLibrary::new_reporting_upgrade(data.display().to_string(), seen.clone()).unwrap()
        };
        let library = open();
        let calls = std::mem::take(&mut *seen.0.lock().unwrap());
        assert_eq!(calls.first(), Some(&(0, 0)));
        let (done, total) = *calls.last().unwrap();
        assert!(total > 0 && done == total);
        assert_eq!(library.list_packs().unwrap()[0].pack_id, "old-pack");
        drop(library);
        // Nothing to upgrade the second time.
        drop(open());
        assert!(seen.0.lock().unwrap().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn no_room_to_upgrade_says_how_much_is_needed_and_free() {
        let error = LibraryError::from(store::LibraryError::NoRoomToUpgrade {
            needed: 1_500,
            free: 20,
        });
        assert_eq!(
            error,
            LibraryError::NoRoomToUpgrade {
                needed_bytes: 1_500,
                free_bytes: 20
            }
        );
    }
}

#[cfg(test)]
mod official_pack_tests {
    use super::*;
    use crate::official_packs::tests::{keyring, serve, temp, Published};

    struct Quiet;
    impl DownloadObserver for Quiet {
        fn progress(&self, _: u64, _: u64) {}
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    struct Approve;
    impl InstallReviewer for Approve {
        fn approve(&self, review: PackReview) -> bool {
            review.trust == PackTrust::VerifiedPublisher
        }
    }

    #[test]
    fn the_catalog_lists_what_a_download_fetches_and_an_update_replaces_the_old_version() {
        let dir = temp("ffi-official");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
        let published = Arc::new(std::sync::Mutex::new(Published::science(1, 1)));
        let (source, _) = serve(published.clone());
        let catalog = official_packs::refresh_catalog(&root, &source, &|| false).unwrap();
        let info = library.catalog_info(catalog);
        let science = info
            .packs
            .iter()
            .find(|pack| pack.pack_id == "enwiki-science-01")
            .unwrap();
        let images = info
            .packs
            .iter()
            .find(|pack| pack.kind == PackKind::Images)
            .unwrap();
        assert_eq!(science.download_bytes, science.bytes + images.bytes);
        assert_eq!(science.required_free_bytes, science.download_bytes);
        assert!(!science.installed);

        let installed = library
            .download_from(&source, "enwiki-science-01", &Quiet, &Approve)
            .unwrap();
        assert_eq!(installed.len(), 2);
        assert!(installed
            .iter()
            .all(|pack| pack.trust == PackTrust::VerifiedPublisher
                && pack.missing_volumes.is_empty()));
        let hits = library.search("atoms".into(), 10).unwrap();
        assert_eq!(hits[0].title, "Atom");

        *published.lock().unwrap() = Published::science(2, 2);
        let catalog = official_packs::refresh_catalog(&root, &source, &|| false).unwrap();
        let info = library.catalog_info(catalog);
        let science = info
            .packs
            .iter()
            .find(|pack| pack.pack_id == "enwiki-science-01")
            .unwrap();
        assert_eq!(science.updates_version, Some(1));
        assert_eq!(science.download_bytes, science.bytes, "images are current");
        library
            .download_from(&source, "enwiki-science-01", &Quiet, &Approve)
            .unwrap();
        let versions: Vec<_> = library
            .list_packs()
            .unwrap()
            .into_iter()
            .filter(|pack| pack.kind == PackKind::Articles)
            .map(|pack| pack.version)
            .collect();
        assert_eq!(versions, [2]);
        std::fs::remove_dir_all(dir).ok();
    }

    /// REM-006 (F06): the apps see whether search covers the library, can
    /// check it deeply, rebuild it with progress, and stop a rebuild, which
    /// then changes nothing. A library refusing search reports
    /// `SearchNeedsRebuild` (the library's own tests lose the index).
    #[test]
    fn search_state_check_and_rebuild_through_the_exported_api() {
        let dir = temp("ffi-search-rebuild");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
        assert_eq!(library.search_state(), SearchIndexState::Ready);
        for (name, bytes) in [
            (
                "images.wpack",
                crate::official_packs::tests::science_images(),
            ),
            (
                "science.wpack",
                crate::official_packs::tests::science(1, false),
            ),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            library
                .install_pack_file(path.display().to_string(), Arc::new(Approve), 1 << 30)
                .unwrap();
        }
        assert_eq!(library.check_search(true), SearchIndexState::Ready);

        struct Watch {
            seen: std::sync::Mutex<Vec<(u64, u64)>>,
            stop: bool,
        }
        impl DownloadObserver for Watch {
            fn progress(&self, done: u64, total: u64) {
                self.seen.lock().unwrap().push((done, total));
            }
            fn is_cancelled(&self) -> bool {
                self.stop
            }
        }
        let stopped_now = || {
            Arc::new(Watch {
                seen: Default::default(),
                stop: true,
            })
        };
        assert_eq!(
            library.rebuild_search(stopped_now()),
            Err(LibraryError::Cancelled)
        );
        assert_eq!(library.search_state(), SearchIndexState::Ready);
        assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");

        let watch = Arc::new(Watch {
            seen: Default::default(),
            stop: false,
        });
        let result = library.rebuild_search(watch.clone()).unwrap();
        assert_eq!(result.articles, 1);
        assert!(result.damaged_packs.is_empty());
        assert_eq!(watch.seen.lock().unwrap().last(), Some(&(1, 1)));
        assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");
        // REM-017.3: merging the index is stoppable, settles, and changes
        // no result.
        let merged = library.merge_search_index(stopped_now()).unwrap();
        assert!(!merged.settled && merged.steps == 0);
        let merged = library.merge_search_index(watch.clone()).unwrap();
        assert!(merged.settled);
        assert!(merged.segments_after >= 1 && merged.segments_after <= merged.segments_before);
        assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");
        // REM-017.3: warming reads every length record, stops when asked
        // and changes no result.
        assert!(library.warm_search_index(stopped_now()).unwrap().stopped);
        let warmed = library.warm_search_index(watch.clone()).unwrap();
        assert!(!warmed.stopped && warmed.length_rows == 1 && warmed.index_rows > 0);
        assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");
        assert_eq!(library.check_search(true), SearchIndexState::Ready);
        assert_eq!(
            LibraryError::from(store::LibraryError::SearchNeedsRebuild(
                store::SearchProblem::Missing
            )),
            LibraryError::SearchNeedsRebuild
        );
        // UPD-004: a library a later app wrote asks for an update; it is
        // never reported as a failed verification.
        assert_eq!(
            LibraryError::from(store::LibraryError::NewerLibrary { version: 7 }),
            LibraryError::LibraryNeedsNewerApp
        );
        assert_eq!(
            SearchIndexState::from(store::SearchHealth::NeedsRebuild(
                store::SearchProblem::Corrupt
            )),
            SearchIndexState::Corrupt
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-005 (F05): an official pack whose file went missing is shown as
    /// missing and not installed in the catalog; downloading it again (or
    /// importing the same file) restores it, and the review says so.
    #[test]
    fn a_missing_official_pack_is_restored_by_downloading_or_importing_it_again() {
        let dir = temp("ffi-restore");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let published = Arc::new(std::sync::Mutex::new(Published::science(1, 1)));
        let (source, _) = serve(published);
        let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
        official_packs::refresh_catalog(&root, &source, &|| false).unwrap();
        let installed = library
            .download_from(&source, "enwiki-science-01", &Quiet, &Approve)
            .unwrap();
        let science = installed
            .iter()
            .find(|pack| pack.kind == PackKind::Articles)
            .unwrap()
            .digest
            .clone();
        drop(library);
        let pack_file = root
            .join(LIBRARY_DIR)
            .join("packs")
            .join(format!("{science}.wpack"));

        struct Restores(std::sync::Mutex<Vec<bool>>);
        impl InstallReviewer for Restores {
            fn approve(&self, review: PackReview) -> bool {
                self.0.lock().unwrap().push(review.restores);
                review.trust == PackTrust::VerifiedPublisher
            }
        }
        for import in [false, true] {
            let saved = std::fs::read(&pack_file).unwrap();
            std::fs::remove_file(&pack_file).unwrap();
            let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
            let listed = library.list_packs().unwrap();
            let pack = listed.iter().find(|pack| pack.digest == science).unwrap();
            assert_eq!(pack.condition, PackCondition::Missing);
            assert_eq!(pack.trust, PackTrust::NotYetChecked);
            assert!(library.search("atoms".into(), 10).unwrap().is_empty());
            let catalog = official_packs::stored_catalog(&root, &keyring()).unwrap();
            let offered = library
                .catalog_info(catalog)
                .packs
                .into_iter()
                .find(|pack| pack.pack_id == "enwiki-science-01")
                .unwrap();
            assert!(!offered.installed);
            let reviewer = Arc::new(Restores(Default::default()));
            if import {
                let copy = dir.join("science.wpack");
                std::fs::write(&copy, &saved).unwrap();
                library
                    .install_pack_file(copy.display().to_string(), reviewer.clone(), 1 << 30)
                    .unwrap();
            } else {
                library
                    .download_from(&source, "enwiki-science-01", &Quiet, reviewer.as_ref())
                    .unwrap();
            }
            assert_eq!(*reviewer.0.lock().unwrap(), vec![true]);
            let pack = library
                .list_packs()
                .unwrap()
                .into_iter()
                .find(|pack| pack.digest == science)
                .unwrap();
            assert_eq!(pack.condition, PackCondition::Ready);
            assert_eq!(pack.trust, PackTrust::VerifiedPublisher);
            assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");
            assert_eq!(library.list_packs().unwrap().len(), 2);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-004 (F04): a custom pack claiming the official science lineage
    /// at a newer version installs beside the official pack and removes
    /// nothing. It does not count as the official volume's user or as an
    /// installed official version, so the catalog still offers the update,
    /// and the update retires only the official version 1.
    #[test]
    fn a_custom_claim_never_replaces_or_hides_an_official_family() {
        let dir = temp("ffi-families");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
        let files = [
            (
                "images.wpack",
                crate::official_packs::tests::science_images(),
            ),
            (
                "science.wpack",
                crate::official_packs::tests::science(1, false),
            ),
            (
                "claim.wpack",
                crate::official_packs::tests::science(2, true),
            ),
        ];
        let approve_unless_failed =
            |review: PackReview| review.trust != PackTrust::VerificationFailed;
        struct Any<F>(F);
        impl<F: Fn(PackReview) -> bool + Send + Sync> InstallReviewer for Any<F> {
            fn approve(&self, review: PackReview) -> bool {
                (self.0)(review)
            }
        }
        for (name, bytes) in files {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            library
                .install_pack_file(
                    path.display().to_string(),
                    Arc::new(Any(approve_unless_failed)),
                    1 << 30,
                )
                .unwrap();
        }
        let articles = |library: &OfflineLibrary| -> Vec<(PackTrust, u64, Vec<String>)> {
            library
                .list_packs()
                .unwrap()
                .into_iter()
                .filter(|pack| pack.kind == PackKind::Articles)
                .map(|pack| (pack.trust, pack.version, pack.missing_volumes))
                .collect()
        };
        let listed = articles(&library);
        assert_eq!(listed.len(), 2, "{listed:?}");
        assert!(listed.contains(&(PackTrust::VerifiedPublisher, 1, vec![])));
        // The custom claim names the official volume's lineage, but the
        // official volume is not its volume.
        assert!(listed.contains(&(
            PackTrust::CustomIntegrityVerified,
            2,
            vec!["enwiki/images/science/01".to_string()]
        )));

        let published = Arc::new(std::sync::Mutex::new(Published::science(2, 2)));
        let (source, _) = serve(published);
        let catalog = official_packs::refresh_catalog(&root, &source, &|| false).unwrap();
        let science = library
            .catalog_info(catalog)
            .packs
            .into_iter()
            .find(|pack| pack.pack_id == "enwiki-science-01")
            .unwrap();
        assert_eq!(science.updates_version, Some(1));
        library
            .download_from(&source, "enwiki-science-01", &Quiet, &Approve)
            .unwrap();
        let listed = articles(&library);
        assert_eq!(listed.len(), 2, "{listed:?}");
        assert!(listed.contains(&(PackTrust::VerifiedPublisher, 2, vec![])));
        assert!(listed.iter().any(|(trust, version, _)| *trust
            == PackTrust::CustomIntegrityVerified
            && *version == 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// REM-003 (F03): an installed official pack's trust is decided again
    /// under the keyring the library is opened with. Revoked, unpinned,
    /// out-of-validity and other-publisher keys all make it "Verification
    /// failed" on every list; a valid key, or a valid rotation, keeps it.
    #[test]
    fn installed_trust_follows_the_current_keyring_after_reopening() {
        use wiki_pack_format::signature::TrustedKey;
        let dir = temp("ffi-trust-reopen");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root.clone(), &keyring()).unwrap();
        for (name, bytes) in [
            (
                "images.wpack",
                crate::official_packs::tests::science_images(),
            ),
            (
                "science.wpack",
                crate::official_packs::tests::science(1, false),
            ),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            library
                .install_pack_file(path.display().to_string(), Arc::new(Approve), 1 << 30)
                .unwrap();
        }
        let trusts = |library: &OfflineLibrary| -> Vec<(PackTrust, String)> {
            library
                .list_packs()
                .unwrap()
                .into_iter()
                .map(|pack| (pack.trust, pack.trust_label))
                .collect()
        };
        assert!(trusts(&library)
            .iter()
            .all(|(trust, _)| *trust == PackTrust::VerifiedPublisher));
        drop(library);

        // A newer version of the science pack is published.
        let published = Arc::new(std::sync::Mutex::new(Published::science(2, 2)));
        let (source, _) = serve(published);
        let catalog = official_packs::refresh_catalog(&root, &source, &|| false).unwrap();
        let offers = |library: &OfflineLibrary| {
            library
                .catalog_info(catalog.clone())
                .packs
                .into_iter()
                .find(|pack| pack.pack_id == "enwiki-science-01")
                .unwrap()
                .updates_version
        };
        let pinned = keyring()[0].clone();
        let failed: Vec<(&str, Vec<TrustedKey>)> = vec![
            (
                "revoked",
                vec![TrustedKey {
                    revoked: true,
                    ..pinned.clone()
                }],
            ),
            ("unpinned", vec![]),
            (
                "expired before the snapshot",
                vec![TrustedKey {
                    valid_until: Some("20261031"),
                    ..pinned.clone()
                }],
            ),
            (
                "another publisher's key",
                vec![TrustedKey {
                    publisher: "someone-else",
                    ..pinned.clone()
                }],
            ),
        ];
        for (case, keys) in &failed {
            let library = OfflineLibrary::open_with_keyring(root.clone(), keys).unwrap();
            for (trust, label) in trusts(&library) {
                assert_eq!(trust, PackTrust::VerificationFailed, "{case}");
                assert_eq!(
                    label,
                    pack_trust_label(PackTrust::VerificationFailed),
                    "{case}"
                );
            }
            // Its files and articles are kept for inspection or recovery,
            // but it is not read, searched or updated from.
            assert_eq!(library.list_packs().unwrap().len(), 2, "{case}");
            assert!(library
                .list_packs()
                .unwrap()
                .iter()
                .all(|pack| !pack.available));
            assert!(
                library.search("atoms".into(), 10).unwrap().is_empty(),
                "{case}"
            );
            assert_eq!(offers(&library), None, "{case}");
        }

        // A rotation: the old key retired after this snapshot, a new key
        // added. What the old key signed in its validity still verifies.
        let rotated = vec![
            TrustedKey {
                valid_until: Some("20261231"),
                ..pinned.clone()
            },
            TrustedKey {
                public_key: wiki_pack_format::signature::public_key(&[9; 32]),
                valid_from: "20270101",
                ..pinned.clone()
            },
        ];
        for keys in [keyring(), rotated] {
            let library = OfflineLibrary::open_with_keyring(root.clone(), &keys).unwrap();
            assert!(trusts(&library)
                .iter()
                .all(|(trust, _)| *trust == PackTrust::VerifiedPublisher));
            assert_eq!(library.search("atoms".into(), 10).unwrap()[0].title, "Atom");
            assert_eq!(offers(&library), Some(1));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// REM-015.5: a failing on-device model while a hosted provider is set up.
// A child of this module because the test must put a small model, not one of
// the pinned catalog files, behind an on-device destination.
#[cfg(test)]
mod on_device_failure_tests {
    use super::*;
    use crate::official_packs::tests::{keyring, science, temp};
    use std::time::Duration;
    use wiki_ai::hosted_http::hosted_connection_attempts;
    use wiki_local_model::catalog::PromptFormat;
    use wiki_local_model::runtime::{OnDeviceModel, RuntimeSettings};

    const QUESTION: &str = "What do atoms make up?";

    struct Approve;
    impl InstallReviewer for Approve {
        fn approve(&self, _: PackReview) -> bool {
            true
        }
    }

    /// The tiny test model (`scripts/fetch_test_chat_model.py`).
    fn model(time_limit: Duration) -> OnDeviceModel {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/test-stories260K.gguf");
        OnDeviceModel::open(
            &path,
            "stories260K",
            RuntimeSettings {
                context_tokens: 4096,
                prompt_format: PromptFormat::ChatMlNoThinking,
                threads: 2,
                time_limit,
            },
        )
        .expect("run python3 scripts/fetch_test_chat_model.py")
    }

    fn question() -> ChatQuestion {
        ChatQuestion {
            project: "enwiki".into(),
            page_id: 10,
            question: QUESTION.into(),
            thread_id: None,
            selection: None,
            compact_history: false,
        }
    }

    /// With a hosted question ready to go (a fake key, never sent), the
    /// on-device model fails: the request reports an on-device failure and
    /// nothing is retried anywhere else.
    #[test]
    fn a_failed_on_device_model_never_falls_back_to_a_hosted_provider() {
        let dir = temp("ffi-on-device-failure");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root, &keyring()).unwrap();
        let pack = dir.join("science.wpack");
        std::fs::write(&pack, science(1, true)).unwrap();
        library
            .install_pack_file(pack.display().to_string(), Arc::new(Approve), 1 << 30)
            .unwrap();
        let before = hosted_connection_attempts();
        let hosted = library
            .prepare_hosted_chat(
                HostedChatRequest {
                    project: "enwiki".into(),
                    page_id: 10,
                    question: QUESTION.into(),
                    provider: HostedAiProvider::Anthropic,
                    model: "claude-haiku-5-5".into(),
                    thread_id: None,
                    selection: None,
                    compact_history: false,
                },
                "sk-test-not-a-key".into(),
                None,
            )
            .unwrap();

        for (broken_runtime, time_limit, expected) in [
            // llama.cpp fails (no memory for the context, say): reported as
            // the on-device model's failure, never as a network one.
            (true, Duration::from_secs(60), ChatError::OnDeviceFailed),
            // The real runtime, past its time limit.
            (false, Duration::ZERO, ChatError::Timeout),
        ] {
            let mut destination = ChatDestination::new(ChatTarget::OnDevice(model(time_limit)));
            destination.broken_runtime = broken_runtime;
            let chat = library
                .prepare_chat(
                    question(),
                    destination,
                    wiki_ai::OutboundPolicy::OnDeviceOnly,
                    None,
                )
                .unwrap();
            assert_eq!(chat.locality(), ChatLocality::OnDevice);
            assert_eq!(chat.send(true, None).err(), Some(expected));
        }

        assert_eq!(
            hosted_connection_attempts(),
            before,
            "no hosted-AI connection"
        );
        // The hosted question stayed unsent throughout.
        drop(hosted);
        std::fs::remove_dir_all(dir).ok();
    }
}

#[cfg(test)]
mod title_order_tests {
    //! REM-022.2: the order both apps show, at a scale where the titles
    //! holding the query far outnumber the result limit.
    use super::*;
    use crate::official_packs::tests::{keyring, temp};
    use wiki_model::{Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION};
    use wiki_pack_builder::v2_pack::{article_pack, PackLabel};
    use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};

    struct Approve;
    impl InstallReviewer for Approve {
        fn approve(&self, _: PackReview) -> bool {
            true
        }
    }

    fn article(page_id: u64, title: &str, text: String) -> Article {
        Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id,
            },
            revision: Revision {
                revision_id: 1,
                timestamp: "2026-10-10T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: title.into(),
            display_title: title.into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph(text.clone()),
            }],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: format!("<p>{text}</p>"),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }
    }

    fn pack(articles: Vec<Article>) -> Vec<u8> {
        let label = PackLabel {
            pack_id: "enwiki-titles-01".into(),
            project: "enwiki".into(),
            snapshot: "20261101".into(),
            origin: Origin::Custom {
                definition_id: "titles".into(),
            },
            lineage: "enwiki/titles/01".into(),
            version: 1,
            source: SourceSnapshot {
                kind: SourceKind::PublicDump,
                snapshot_id: "enwiki-20261101".into(),
                manifest_sha256: "a".repeat(64),
            },
            definition_sha256: "b".repeat(64),
            text_spdx: "CC-BY-SA-4.0".into(),
        };
        article_pack(
            &label,
            articles.into_iter().map(|a| (a, vec![])).collect(),
            vec![],
        )
        .unwrap()
        .bytes(None)
        .unwrap()
    }

    #[test]
    fn both_apps_list_the_named_article_first_with_saved_titles_in_the_same_order() {
        let dir = temp("ffi-title-order");
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root, &keyring()).unwrap();
        let mut articles: Vec<Article> = (0..300)
            .map(|n| {
                article(
                    1_000 + n,
                    &format!("Water accord {n}"),
                    "water water water".into(),
                )
            })
            .collect();
        let filler = "filler ".repeat(3_000);
        articles.push(article(1, "Water", format!("{filler}water")));
        let path = dir.join("titles.wpack");
        std::fs::write(&path, pack(articles)).unwrap();
        library
            .install_pack_file(path.display().to_string(), Arc::new(Approve), 1 << 30)
            .unwrap();
        let titles = |query: &str, limit: u32| -> Vec<String> {
            library
                .search(query.into(), limit)
                .unwrap()
                .into_iter()
                .map(|hit| hit.title)
                .collect()
        };

        for query in ["Water", "water"] {
            let found = titles(query, 20);
            assert_eq!(found[0], "Water", "{found:?}");
            assert_eq!(found.len(), 20);
        }

        // A saved article no pack holds takes the same place its title
        // would take in a pack, although the pack hits fill the limit.
        let images = dir.join("no-images");
        std::fs::create_dir_all(&images).unwrap();
        for (page_id, title) in [(5_000, "Water (molecule)"), (5_001, "Accord on water use")] {
            library
                .library
                .save_article(&article(page_id, title, "Saved.".into()), &images, 1)
                .unwrap();
        }
        let found = titles("water", 20);
        assert_eq!(found[..2], ["Water", "Water (molecule)"], "{found:?}");
        assert_eq!(found.len(), 20);
        assert!(!found.contains(&"Accord on water use".to_string()));
        let exact = titles("water (molecule)", 20);
        assert_eq!(exact[0], "Water (molecule)", "{exact:?}");
        std::fs::remove_dir_all(dir).ok();
    }

    /// `count` words that do not repeat, so a record holding them is as
    /// large as one of real text.
    fn words(count: u32) -> String {
        (0..count)
            .map(|n| format!("w{:08x}", n.wrapping_mul(2_654_435_761)))
            .collect::<Vec<_>>()
            .join(" ")
            + " "
    }

    /// "Water", two long articles holding the word and `short` brief ones
    /// beginning with it, installed from a pack, and `extra` beside them.
    fn water(
        label: &str,
        short: u64,
        extra: Vec<Article>,
    ) -> (std::path::PathBuf, Arc<OfflineLibrary>) {
        let dir = temp(label);
        let root = dir.join("data");
        std::fs::create_dir_all(&root).unwrap();
        let library = OfflineLibrary::open_with_keyring(root, &keyring()).unwrap();
        let mut articles = vec![
            article(1, "Water", format!("{}water", words(3_000))),
            article(2, "Heavy water", format!("{}water", words(1_000))),
            article(3, "Water politics", format!("{}water", words(1_500))),
        ];
        articles.extend((0..short).map(|n| {
            article(
                1_000 + n,
                &format!("Water accord {n}"),
                "water water water".into(),
            )
        }));
        articles.extend(extra);
        let path = dir.join("water.wpack");
        std::fs::write(&path, pack(articles)).unwrap();
        library
            .install_pack_file(path.display().to_string(), Arc::new(Approve), 1 << 30)
            .unwrap();
        (dir, library)
    }

    fn save(dir: &std::path::Path, library: &OfflineLibrary, article: &Article) {
        let images = dir.join("no-images");
        std::fs::create_dir_all(&images).unwrap();
        library.library.save_article(article, &images, 1).unwrap();
    }

    fn listed(library: &OfflineLibrary, query: &str, limit: u32) -> Vec<String> {
        library
            .search(query.into(), limit)
            .unwrap()
            .into_iter()
            .map(|hit| hit.title)
            .collect()
    }

    fn place(titles: &[String], title: &str) -> usize {
        titles
            .iter()
            .position(|found| found == title)
            .unwrap_or_else(|| panic!("{title} not in {titles:?}"))
    }

    /// A saved article no pack holds is ranked among the pack's titles by
    /// its length, its title's form and its title's words, as they are.
    #[test]
    fn a_saved_article_no_pack_holds_is_ranked_like_the_packs_titles() {
        let (dir, library) = water("ffi-saved-weight", 30, vec![]);
        save(
            &dir,
            &library,
            &article(5_000, "Water bottle", "Brief.".into()),
        );
        save(
            &dir,
            &library,
            &article(5_001, "Water treatment", words(8_000)),
        );

        let all = listed(&library, "water", 100);
        assert_eq!(
            all[..4],
            ["Water", "Water treatment", "Water politics", "Heavy water"],
            "{all:?}"
        );
        assert!(
            place(&all, "Water bottle") > place(&all, "Water accord 29"),
            "{all:?}"
        );
        assert_eq!(listed(&library, "water", 20), all[..20]);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Saving an article a pack holds does not move it, whether or not the
    /// shorter list reached it.
    #[test]
    fn saving_an_article_of_a_pack_does_not_move_it() {
        let bottle = article(5_000, "Water bottle", "Brief.".into());
        let (dir, library) = water("ffi-saved-pack", 30, vec![bottle.clone()]);
        let before = library.search("water".into(), 100).unwrap();
        let short = library.search("water".into(), 20).unwrap();
        assert!(!short.iter().any(|hit| hit.title == "Water bottle"));

        save(&dir, &library, &bottle);
        assert_eq!(library.search("water".into(), 100).unwrap(), before);
        assert_eq!(library.search("water".into(), 20).unwrap(), short);
        let named = library.search("water bottle".into(), 20).unwrap();
        assert_eq!(named[0].title, "Water bottle");
        assert!(!named[0].pack.is_empty(), "{named:?}");
        std::fs::remove_dir_all(dir).ok();
    }

    /// Only a saved article the query names may come before the pack's own
    /// exact title, and every list is the start of the longer ones.
    #[test]
    fn a_saved_article_does_not_displace_the_named_one() {
        let (dir, library) = water("ffi-saved-exact", 30, vec![]);
        save(
            &dir,
            &library,
            &article(5_000, "Water (molecule)", words(8_000)),
        );
        save(
            &dir,
            &library,
            &article(5_001, "Accord water", words(8_000)),
        );
        for query in [
            "water",
            "water accord 7",
            "accord water",
            "water (molecule)",
        ] {
            let all = listed(&library, query, 100);
            for limit in [1, 2, 3, 5, 20] {
                let short = listed(&library, query, limit);
                assert_eq!(short, all[..short.len()], "{query} {limit}: {all:?}");
                assert_eq!(short.len(), all.len().min(limit as usize), "{query}");
            }
        }
        assert_eq!(listed(&library, "water", 3)[0], "Water");
        assert_eq!(
            listed(&library, "water (molecule)", 3)[0],
            "Water (molecule)"
        );
        let both = library.search("accord water".into(), 100).unwrap();
        assert_eq!(both[0].title, "Accord water", "{both:?}");
        assert_eq!(both[0].pack, "");
        std::fs::remove_dir_all(dir).ok();
    }

    /// What a saved title adds where the packs have no article with every
    /// word, or know the page by an earlier title.
    #[test]
    fn saved_titles_are_still_found_beside_partial_and_renamed_pack_articles() {
        let (dir, library) = water("ffi-saved-any", 3, vec![]);
        save(
            &dir,
            &library,
            &article(5_000, "Zyzzyva water", "Brief.".into()),
        );
        save(
            &dir,
            &library,
            &article(2, "Deuterium oxide", "Brief.".into()),
        );

        // No pack article holds both words: the saved one, then any word.
        let found = listed(&library, "water zyzzyva", 20);
        assert_eq!(found[0], "Zyzzyva water", "{found:?}");
        assert!(found.contains(&"Water".to_string()), "{found:?}");
        // Part of a word still finds a saved title, also of a pack's page.
        assert!(listed(&library, "zyzz", 20).contains(&"Zyzzyva water".to_string()));
        save(
            &dir,
            &library,
            &article(3, "Water politics", "Brief.".into()),
        );
        assert!(listed(&library, "polit", 20).contains(&"Water politics".to_string()));
        // The page a pack holds as "Heavy water", saved under a later title.
        let renamed = library.search("deuterium oxide".into(), 20).unwrap();
        assert_eq!(renamed.len(), 1, "{renamed:?}");
        assert_eq!(renamed[0].title, "Deuterium oxide");
        assert!(!renamed[0].pack.is_empty(), "{renamed:?}");
        std::fs::remove_dir_all(dir).ok();
    }
}
