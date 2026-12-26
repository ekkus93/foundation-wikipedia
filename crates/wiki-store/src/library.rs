//! The on-device library (ADR 0012): installed `FWPACK02` packs kept whole,
//! indexed by one SQLite database.
//!
//! ```text
//! <root>/library.sqlite      packs, articles, titles, images, one FTS index
//! <root>/packs/<digest>.wpack    article packs, exactly as they arrived
//! <root>/images/<digest>.wpack   image volumes, exactly as they arrived
//! <root>/incoming/           partial copies of packs being installed
//! ```
//!
//! **Install is one pass.** The pack streams into `incoming/` while every
//! object is hashed against the manifest; an image volume's images are
//! checked and indexed as they pass; an article pack's frames are then read
//! once from the local copy, checked against the record table, decoded and
//! added to the search index. Only when everything matches is the file
//! synced, renamed into place and published. Rows are written in short
//! batches while the pack is *staging*, which readers never see, so the
//! library can be read throughout an install; one small final transaction
//! makes the pack *ready*. A crash at any point leaves either the old
//! library or the new one; [`Library::open`] removes leftovers.
//!
//! **What is flushed (R-021).** The database is in WAL mode, `synchronous =
//! FULL`, so a commit is on the disk when it returns, except the staging
//! commits of an install, which run at `NORMAL`: a power loss may roll back
//! the latest of them (never an earlier one alone, and never damaging the
//! database), and the pack they belong to is staging, so it is discarded on
//! open in any case. The commit that publishes the pack is `FULL`; it
//! flushes the log up to and including itself, staging rows and all. Search
//! merge steps are relaxed the same way: a lost step is merged again.
//!
//! With the index in its own file ([`Library::open_with_search_dir`]) the
//! article batches, which advance both files' generations, stay `FULL`: a
//! roll-back of the library alone would leave the two files disagreeing and
//! the whole index to be rebuilt. The attached index is always `FULL`.
//!
//! **Concurrency.** One `Library` per directory, held by one process. Every
//! method takes `&self`: installs and removals run one at a time and write
//! through one connection; reads have their own and do not wait for them,
//! seeing what was last committed (REM-022, ADR 0015,
//! `library/connections.rs`).
//!
//! **One copy of an article wins:** the highest revision, then the higher
//! pack version, then the lower digest. Only the winning copy is in the
//! search index. Every read re-checks the SHA-256 of the frame or image it
//! returns.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};

use crate::diagnosis::{step, step_batch};
use crate::fault::{self, Op};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use wiki_model::{valid_navigation_title, wikipedia_title_key, Article, ArticleKey, PageRecord};
use wiki_pack_format::manifest::Origin;
use wiki_pack_format::signature::{hex, SignatureError, TrustedKey};
use wiki_pack_format::v2::container::{read_header, read_objects, ContainerError, Header};
use wiki_pack_format::v2::image_volume_map::{self, IMAGE_VOLUME_MAP};
use wiki_pack_format::v2::manifest::{PackKind, ARTICLE_SHARD, IMAGE_INDEX, RECORD_TABLE};
use wiki_pack_format::v2::records::{RecordTable, RecordTableError};
use wiki_pack_format::v2::signature::{verify, Trust};

use crate::pack_media::{
    parse_media_index, raster_header_is, MAX_PACK_IMAGE_BYTES, PACK_IMAGE_TYPES,
};
use crate::record_codec::{decode_record_at, RecordCodecError};
use crate::saved_articles::SavedArticle;
use crate::search_index::{
    canonical_search_text, join_phrases, query_expression_matching, query_phrases, segment_text,
    SearchError, SearchHit, TermMatch,
};

const DATABASE: &str = "library.sqlite";
const PACKS_DIR: &str = "packs";
const IMAGES_DIR: &str = "images";
const INCOMING_DIR: &str = "incoming";
/// The row ids of the packs a ready one supersedes: older versions of an
/// official family, and recorded replacements.
const SUPERSEDED: &str = "SELECT old.id FROM packs old JOIN packs new
       ON new.project=old.project AND new.kind=old.kind
      AND new.authority=old.authority AND new.lineage=old.lineage
      AND new.version>old.version AND new.state='ready'
     WHERE old.authority<>'custom'
     UNION
     SELECT r.old FROM replacements r
       JOIN packs new ON new.id=r.new AND new.state='ready'";
/// Bump when what a search row holds or how it is tokenized changes: an
/// index made under another format is rebuilt (REM-006).
const SEARCH_FORMAT: i64 = 1;
/// The search table's columns and options. Created under `name`.
fn fts_definition(name: &str) -> String {
    format!(
        "CREATE VIRTUAL TABLE {name} USING fts5(
               title, body, content='', contentless_delete=1, tokenize='unicode61'
             )"
    )
}
const MAX_RECORD_TABLE_BYTES: u64 = 256 << 20;
/// [`Library::search_bounded`] drops a body search word only when it
/// matches more than this many articles…
pub const COMMON_TERM_DOCS: i64 = 2_000;
/// …and more than this many times as many as the query's rarest word.
pub const COMMON_TERM_RATIO: i64 = 10;
/// [`Library::search_bounded`] leaves out a query word found in at least
/// this share (numerator, denominator) of the articles it samples: such a
/// word neither filters nor ranks, and bm25 would read its whole index
/// entry to weigh it (REM-017.3, "speed of light" on the A54).
const UBIQUITOUS_SHARE: (i64, i64) = (4, 5);
/// The sample: this many rowid windows spread over the index…
const UBIQUITOUS_WINDOWS: i64 = 8;
/// …each this many rowids wide…
const UBIQUITOUS_WINDOW_ROWIDS: i64 = 250;
/// …holding at least this many articles in all, or nothing is left out
/// (a small library searches fast anyway).
const UBIQUITOUS_MIN_SAMPLE: i64 = 400;
const MAX_IMAGE_INDEX_BYTES: u64 = 64 << 20;
const MAX_FRAME_BYTES: u64 = 64 << 20;
const MAX_SEARCH_TEXT_BYTES: usize = 4 << 20;
/// Articles or titles written per staging transaction.
const ARTICLE_BATCH: usize = 256;
/// Images written per staging transaction.
const IMAGE_BATCH: usize = 2_000;
/// The page cache, in KiB. An install's B-tree pages are rewritten many
/// times; SQLite's 2 MB default spills them to the log again and again.
const CACHE_KIB: i64 = 32 << 10;
/// Log pages (4 KiB each) that trigger a checkpoint. A page rewritten by
/// several commits is copied into the database once per checkpoint, and each
/// checkpoint flushes twice; SQLite's default is 1,000.
const CHECKPOINT_PAGES: i64 = 8_192;
/// The log file is cut back to this after a checkpoint, so one large
/// transaction does not leave its size behind.
const LOG_LIMIT_BYTES: i64 = 64 << 20;

#[derive(Debug)]
pub enum LibraryError {
    Io(io::Error),
    Sql(rusqlite::Error),
    Container(ContainerError),
    Signature(SignatureError),
    Records(RecordTableError),
    Record(RecordCodecError),
    Search(SearchError),
    /// This exact pack (same digest) is installed.
    AlreadyInstalled,
    /// A newer version of this official pack's family is installed.
    Superseded {
        installed: u64,
    },
    /// A replacement named a pack that is not an installed custom pack of
    /// the incoming pack's family, or an official pack named any: only
    /// its own publisher's newer versions replace an official pack.
    InvalidReplacement(String),
    /// The person declined the pack after seeing its header.
    Declined,
    /// An article frame disagrees with the record table.
    ArticleMismatch(String),
    /// An image is not what the volume's index says it is.
    BadImage(String),
    /// An article is too large or too deeply nested to display safely
    /// (TRUST-003); the pack is refused.
    ArticleTooComplex(String),
    /// A stored file no longer matches what was installed.
    Corrupt(String),
    /// The library database was written by a later app version (UPD-004):
    /// it is not opened and nothing in it is changed.
    NewerLibrary {
        version: i64,
    },
    /// Migrating an older library needs more free space than its storage
    /// has. Nothing was changed; it is tried again at the next open.
    NoRoomToUpgrade {
        needed: u64,
        free: u64,
    },
    /// A volume still used by installed article packs.
    VolumeInUse(Vec<String>),
    /// The search index is missing, stale, incomplete or damaged
    /// (REM-006): searching would miss articles, so it is refused until
    /// [`Library::rebuild_search`] runs. Reading is unaffected.
    SearchNeedsRebuild(SearchProblem),
    /// Stopped by the caller; nothing was changed.
    Cancelled,
    /// The library's directory, one of its directories or its database is
    /// a symlink or not what it should be; nothing is followed or written.
    UnsafeDirectory(PathBuf),
    NotInstalled,
    /// A saved article was refused or no longer matches what was saved
    /// (REM-008).
    Saved(crate::saved_articles::SavedArticleError),
}

impl std::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "storage error: {error}"),
            Self::Sql(error) => write!(f, "library database error: {error}"),
            Self::Container(error) => write!(f, "{error}"),
            Self::Signature(error) => write!(f, "{error}"),
            Self::Records(error) => write!(f, "{error}"),
            Self::Record(error) => write!(f, "damaged article: {error:?}"),
            Self::Search(error) => write!(f, "search index error: {error:?}"),
            Self::AlreadyInstalled => f.write_str("this pack is already installed"),
            Self::Superseded { installed } => {
                write!(f, "a newer version ({installed}) of this pack is installed")
            }
            Self::Declined => f.write_str("the pack was not installed"),
            Self::InvalidReplacement(digest) => {
                write!(f, "pack {digest} cannot be replaced by this pack")
            }
            Self::ArticleMismatch(what) => write!(f, "article does not match its record: {what}"),
            Self::BadImage(sha) => write!(f, "image {sha} is not what the pack says it is"),
            Self::ArticleTooComplex(title) => {
                write!(f, "article {title} is too complex to display safely")
            }
            Self::Corrupt(what) => write!(f, "stored pack is damaged: {what}"),
            Self::NewerLibrary { version } => {
                write!(
                    f,
                    "the library was written by a newer app version (format {version})"
                )
            }
            Self::NoRoomToUpgrade { needed, free } => write!(
                f,
                "updating the library needs {} MB of free storage; {} MB are free",
                needed.div_ceil(1 << 20),
                free >> 20
            ),
            Self::VolumeInUse(packs) => {
                write!(f, "images still used by {} installed pack(s)", packs.len())
            }
            Self::NotInstalled => f.write_str("no such pack is installed"),
            Self::SearchNeedsRebuild(problem) => {
                write!(f, "the search index needs rebuilding ({problem:?})")
            }
            Self::Cancelled => f.write_str("stopped"),
            Self::Saved(error) => write!(f, "saved article: {error:?}"),
            Self::UnsafeDirectory(path) => {
                write!(
                    f,
                    "{} is a symlink or not a plain directory",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<io::Error> for LibraryError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<rusqlite::Error> for LibraryError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

impl From<ContainerError> for LibraryError {
    fn from(error: ContainerError) -> Self {
        match error {
            ContainerError::Io(error) => Self::Io(error),
            other => Self::Container(other),
        }
    }
}

impl From<RecordTableError> for LibraryError {
    fn from(error: RecordTableError) -> Self {
        Self::Records(error)
    }
}

impl From<RecordCodecError> for LibraryError {
    fn from(error: RecordCodecError) -> Self {
        Self::Record(error)
    }
}

impl From<SearchError> for LibraryError {
    fn from(error: SearchError) -> Self {
        Self::Search(error)
    }
}

/// What the person is shown before a pack is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackSummary {
    pub digest: String,
    pub pack_id: String,
    pub kind: PackKind,
    pub project: String,
    /// SPDX identifier of the article text licence.
    pub text_license: String,
    pub lineage: String,
    pub version: u64,
    pub trust: Trust,
    pub articles: u64,
    pub images: u64,
    pub bytes: u64,
    /// Installed packs (digests) this one retires once it is in place:
    /// older versions of its official family, or the custom packs the
    /// caller named for an explicit replacement. Usually empty.
    pub replaces: Vec<String>,
    /// It is installed but missing, untrusted or damaged: installing it
    /// restores that pack (REM-005).
    pub restores: bool,
    /// Article packs: the lineages of the image volumes their figures
    /// are in, as the manifest names them (REM-014). Usually empty.
    pub image_volumes: Vec<String>,
}

/// An installed pack, as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledPack {
    pub digest: String,
    pub pack_id: String,
    pub kind: PackKind,
    pub project: String,
    pub snapshot: String,
    pub lineage: String,
    pub version: u64,
    /// The publisher an official pack names; `None` for a custom pack.
    /// Whether it is still trusted is [`Self::trust`], not this.
    pub publisher: Option<String>,
    /// The key whose signature last verified it.
    pub key_id: Option<String>,
    /// Its trust under the keyring the library was opened with.
    pub trust: InstalledTrust,
    pub articles: u64,
    pub images: u64,
    pub bytes: u64,
    /// Article packs: the image volume lineages their articles use.
    pub image_volumes: Vec<String>,
    /// SPDX identifier of the article text licence.
    pub text_license: String,
    /// False when the pack's file has gone missing or it failed
    /// verification: its articles and images are not read.
    pub available: bool,
    /// Why it is or is not read.
    pub state: PackState,
}

/// An installed pack's condition (REM-005). Only a ready pack is read; the
/// others keep their rows for diagnosis and are restored by importing the
/// same pack (same digest) again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackState {
    Ready,
    /// Its file has gone (e.g. its storage was removed).
    Missing,
    /// Its header no longer verifies under the current keyring (REM-003).
    Untrusted,
    /// Its file failed full validation ([`Library::verify_files`]).
    Damaged,
}

impl InstalledPack {
    /// The authority of this pack's family (REM-004): `official:<publisher>`
    /// or `custom`.
    pub fn authority(&self) -> String {
        authority(self.publisher.as_deref())
    }

    /// Whether this article pack's articles use images from `volume`: it
    /// names the volume's lineage, and both are of the same project and
    /// authority. A pack never depends on another authority's volume.
    pub fn uses_volume(&self, volume: &InstalledPack) -> bool {
        self.kind == PackKind::Articles
            && volume.kind == PackKind::Images
            && self.project == volume.project
            && self.publisher == volume.publisher
            && self.image_volumes.contains(&volume.lineage)
    }
}

/// The state of one image volume an article pack depends on (REM-014). Text,
/// trust and image availability are separate facts: this says nothing about
/// whether the article pack's own text is readable or trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeStatus {
    /// A ready volume of the pack's own project and authority.
    Present,
    /// No volume of that lineage is installed.
    NotInstalled,
    /// Installed, but its file has gone (restore by importing it again).
    FileMissing,
    /// Installed, but its file failed full validation.
    Damaged,
    /// Installed, but its header no longer verifies under the current keys.
    FailedVerification,
    /// Only a volume of the same lineage from another authority (a custom
    /// or other publisher's volume) is installed; it does not stand in for
    /// this pack's own (REM-004; owner decision 6).
    OtherAuthority,
}

/// One image volume an article pack names, and its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeDependency {
    pub lineage: String,
    pub status: VolumeStatus,
}

/// Each image volume `pack` names and its state among `installed` (as
/// [`Library::packs`] lists them). Empty for an image volume.
pub fn volume_dependencies(
    pack: &InstalledPack,
    installed: &[InstalledPack],
) -> Vec<VolumeDependency> {
    if pack.kind != PackKind::Articles {
        return Vec::new();
    }
    pack.image_volumes
        .iter()
        .map(|lineage| {
            let own: Vec<&InstalledPack> = installed
                .iter()
                .filter(|volume| &volume.lineage == lineage && pack.uses_volume(volume))
                .collect();
            let has = |state: PackState| own.iter().any(|volume| volume.state == state);
            let status = if has(PackState::Ready) {
                VolumeStatus::Present
            } else if has(PackState::Missing) {
                VolumeStatus::FileMissing
            } else if has(PackState::Damaged) {
                VolumeStatus::Damaged
            } else if has(PackState::Untrusted) {
                VolumeStatus::FailedVerification
            } else if installed
                .iter()
                .any(|volume| volume.kind == PackKind::Images && &volume.lineage == lineage)
            {
                VolumeStatus::OtherAuthority
            } else {
                VolumeStatus::NotInstalled
            };
            VolumeDependency {
                lineage: lineage.clone(),
                status,
            }
        })
        .collect()
}

/// An image an article uses that cannot be shown: no ready volume holds it
/// and no save owns it (REM-014).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingImage {
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
    /// The volume that should hold it: from the pack's image-volume map, or
    /// the pack's only volume. `None` for a pack written before the map
    /// that names several volumes.
    pub volume: Option<String>,
}

/// An installed pack's trust, decided again from its header under the
/// current keyring every time the library is opened (REM-003): a stored
/// publisher name alone never makes a pack verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstalledTrust {
    /// Official, signed by a pinned key of its publisher that is not
    /// revoked and whose validity covers its snapshot.
    VerifiedPublisher,
    /// Custom: unsigned; every byte verified as it installed.
    Custom,
    /// Its header no longer verifies: its key was revoked or unpinned, the
    /// key's validity or publisher no longer covers it, or its header
    /// changed; or its file failed full validation. Kept on disk, but not
    /// read and never updated from.
    Failed,
    /// Its file is missing, so it could not be checked.
    Unchecked,
}

/// Whether search covers the library (REM-006).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchHealth {
    /// Every readable article has exactly one search entry (an empty
    /// library included).
    Ready,
    /// Search would miss articles until it is rebuilt.
    NeedsRebuild(SearchProblem),
}

/// What is wrong with the search index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchProblem {
    /// It is gone (e.g. deleted) while articles are installed.
    Missing,
    /// It is not the index this app makes (another schema or tokenizer).
    Incompatible,
    /// It was made by a version of the app that built search rows
    /// differently.
    Stale,
    /// Some articles have no entry, or entries point nowhere.
    Incomplete,
    /// SQLite reports it damaged.
    Corrupt,
}

/// What [`Library::rebuild_search`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRebuild {
    /// Articles now searchable.
    pub articles: u64,
    /// Packs whose stored articles could not be read: they are now
    /// recorded as damaged (and not read) and import again to restore.
    pub damaged_packs: Vec<String>,
}

/// One pack's result from [`Library::verify_files`]: its digest, and
/// whether its file still matches its manifest.
pub type FileCheck = (String, Result<(), LibraryError>);

/// An article as read, with where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundArticle {
    pub article: Article,
    /// Digest of the pack it was read from.
    pub pack: String,
    /// That pack's text licence (SPDX).
    pub text_license: String,
}

/// One distinct image credit of a pack's articles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaCredit {
    pub source_url: String,
    pub creator: String,
    pub license: String,
    pub derivation: Option<wiki_model::MediaDerivation>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaCredits {
    pub credits: Vec<MediaCredit>,
    /// More distinct credits existed than the limit allowed.
    pub truncated: bool,
}

const MAX_CREDIT_URL_BYTES: usize = 2048;
const MAX_CREDIT_TEXT_CHARS: usize = 300;

fn clean_credit_text(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_CREDIT_TEXT_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Credits of the same image made different ways stay distinct, in this
/// order.
fn derivation_rank(derivation: Option<wiki_model::MediaDerivation>) -> u8 {
    use wiki_model::MediaDerivation as D;
    match derivation {
        None => 0,
        Some(D::LosslessWebp) => 1,
        Some(D::FirstFrameStill) => 2,
        Some(D::SanitizedSvg) => 3,
        Some(D::RenderedMap) => 4,
        Some(D::LossyJpeg) => 5,
        Some(D::EmbeddedPng) => 6,
    }
}

pub struct Library {
    root: PathBuf,
    /// Dropped before the writer's, which so closes last and checkpoints.
    readers: Readers,
    /// The only connection that writes.
    conn: Mutex<Connection>,
    /// Held by an install or removal for its whole run.
    writer: Mutex<()>,
    keyring: Vec<TrustedKey>,
    /// Decided when the library opens and after a rebuild; search is
    /// refused unless it is ready.
    search_health: Mutex<SearchHealth>,
    /// The data directory where earlier versions kept saves (REM-008).
    old_saves: Mutex<Option<PathBuf>>,
    /// Whether the search index is in its own file (REM-021.5).
    split: bool,
    /// Dropped last: the library is another's to open once its connections
    /// are closed.
    _owner: Owner,
}

/// A lock whose holder panicked is still usable: every database change is a
/// transaction, rolled back if it did not commit.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads a pack, keeping `out` as its local copy: everything read is
/// written to `out`, unless `out` already is the pack (an adopted file).
struct Tee<'a, R> {
    input: R,
    out: &'a mut File,
    copy: bool,
}

impl<R: Read> Read for Tee<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.input.read(buffer)?;
        if self.copy {
            fault::write_all(self.out, &buffer[..count])?;
        }
        Ok(count)
    }
}

/// Whether `file` and `dir` are on the same file system, so a rename moves
/// the file without copying it.
fn same_file_system(file: &Path, dir: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(fs::metadata(file)?.dev() == fs::metadata(dir)?.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = (file, dir);
        Ok(false)
    }
}

/// The authority a pack's family belongs to (REM-004): an official pack's
/// publisher, or "custom" for every unsigned pack. Lineages, versions and
/// definition IDs are claims; only an official publisher's signature makes
/// a family whose newer versions retire older ones.
fn authority(publisher: Option<&str>) -> String {
    match publisher {
        Some(publisher) => format!("official:{publisher}"),
        None => CUSTOM.to_owned(),
    }
}

const CUSTOM: &str = "custom";

fn trust_publisher(trust: &Trust) -> Option<&'static str> {
    match trust {
        Trust::Official { publisher, .. } => Some(publisher),
        Trust::Custom => None,
    }
}

fn kind_name(kind: PackKind) -> &'static str {
    kind.name()
}

fn kind_from_name(name: &str) -> Option<PackKind> {
    match name {
        "articles" => Some(PackKind::Articles),
        "images" => Some(PackKind::Images),
        _ => None,
    }
}

fn dir_for(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Articles => PACKS_DIR,
        PackKind::Images => IMAGES_DIR,
    }
}

/// The library's file syncs, renames, removals and commits, each a point a test can
/// make fail (REM-009.2).
fn sync_file(file: &File) -> io::Result<()> {
    fault::hit(Op::Sync)?;
    file.sync_all()
}

fn remove_file(path: &Path) -> io::Result<()> {
    fault::hit(Op::Remove)?;
    fs::remove_file(path)
}

fn remove_dir_all(path: &Path) -> io::Result<()> {
    fault::hit(Op::Remove)?;
    fs::remove_dir_all(path)
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fault::hit(Op::Rename)?;
    fs::rename(from, to)
}

// The `synchronous` level of every commit made on this thread, for the
// tests of which commits are flushed (R-021).
#[cfg(test)]
thread_local! {
    static COMMIT_LEVELS: std::cell::RefCell<Vec<i64>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

// For the kill sweep's power-loss states (REM-009.5): the length of each log
// after the latest flushed commit, written to a file the parent reads.
#[cfg(test)]
thread_local! {
    static FLUSH_LOG: std::cell::RefCell<Option<(Vec<PathBuf>, PathBuf)>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
const FULL_LEVEL: i64 = 2;

#[cfg(test)]
fn note_flushed() {
    FLUSH_LOG.with(|log| {
        if let Some((logs, out)) = log.borrow().as_ref() {
            let lengths: Vec<String> = logs
                .iter()
                .map(|path| fs::metadata(path).map_or(0, |meta| meta.len()).to_string())
                .collect();
            let _ = fs::write(out, lengths.join(" "));
        }
    });
}

fn commit(tx: rusqlite::Transaction<'_>) -> Result<(), LibraryError> {
    fault::hit(Op::Commit)?;
    #[cfg(test)]
    let level: i64 = tx.query_row("PRAGMA synchronous", [], |row| row.get(0))?;
    tx.commit()?;
    #[cfg(test)]
    {
        COMMIT_LEVELS.with(|levels| levels.borrow_mut().push(level));
        if level == FULL_LEVEL {
            note_flushed();
        }
    }
    Ok(())
}

/// A connection whose commits are not flushed one by one (`synchronous =
/// NORMAL`), back to `FULL` when dropped. Only for work that is redone or
/// discarded if a power loss rolls it back (module docs).
struct Unflushed<'a>(&'a mut Connection);

impl<'a> Unflushed<'a> {
    fn new(conn: &'a mut Connection) -> Result<Self, LibraryError> {
        Self::when(conn, true)
    }

    /// Unflushed only if `relax`; otherwise commits stay `FULL`.
    fn when(conn: &'a mut Connection, relax: bool) -> Result<Self, LibraryError> {
        if relax {
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
        Ok(Self(conn))
    }
}

impl Drop for Unflushed<'_> {
    fn drop(&mut self) {
        // It cannot fail outside a transaction; publishing sets it again.
        let _ = self.0.pragma_update(None, "synchronous", "FULL");
    }
}

fn as_i64(value: u64) -> Result<i64, LibraryError> {
    i64::try_from(value).map_err(|_| LibraryError::Corrupt("value out of range".into()))
}

fn sync_dir(path: &Path) -> io::Result<()> {
    fault::hit(Op::DirSync)?;
    #[cfg(unix)]
    {
        File::open(path)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Whether `bytes` really are an image of the declared type.
fn image_bytes_are(mime: &str, bytes: &[u8]) -> bool {
    if mime == "image/svg+xml" {
        bytes.len() <= crate::pack_svg::MAX_PACK_SVG_BYTES && crate::pack_svg::is_clean_svg(bytes)
    } else {
        raster_header_is(mime, bytes)
    }
}

/// The ranking statement behind [`Library::search`] and
/// [`Library::search_bounded`]. Parameters: the match expression, the limit
/// (at least 1).
///
/// REM-017.3: matches are ranked in the full-text index alone. `articles`
/// and `packs` are then looked up only for the matches that rank no worse
/// than the `limit`-th (so ties at the cut are all kept and the final order,
/// by rank then project and page, is exactly the joined statement's). A
/// lookup per match was a random read per match on a cold page cache, and
/// the first search after a launch is always cold. Every search entry
/// belongs to a ready pack (the open-time check rebuilds the index
/// otherwise), so the `ready` test only guards the returned rows.
const RANKED_SQL: &str = "WITH ranked AS MATERIALIZED (
               SELECT rowid AS entry, bm25(article_fts, 8.0, 1.0) AS rank
               FROM article_fts WHERE article_fts MATCH ?1 ORDER BY rank)
             SELECT a.project, a.page_id, a.revision_id, a.title, ranked.rank
             FROM ranked JOIN articles a ON a.fts_rowid = ranked.entry
             JOIN packs p ON p.id = a.pack
             WHERE p.state = 'ready'
               AND ranked.rank <= COALESCE(
                   (SELECT rank FROM ranked ORDER BY rank LIMIT 1 OFFSET ?2 - 1),
                   ranked.rank)
             ORDER BY ranked.rank, a.project, a.page_id LIMIT ?2";

impl Library {
    /// Open (creating if needed) the library at `root`, trusting `keyring`
    /// for official packs, and clear anything an interrupted install or
    /// removal left behind.
    ///
    /// A library of an earlier schema is migrated first, which takes time
    /// ([`Library::open_with_progress`] reports it).
    pub fn open(root: &Path, keyring: &[TrustedKey]) -> Result<Self, LibraryError> {
        Self::open_at(root, keyring, None, &|_, _| {})
    }

    /// [`Library::open`], reporting the migration of an older library as
    /// (work done, work in all), in rows copied: (0, 0) first, while they are
    /// being counted. Not called when there is nothing to migrate.
    pub fn open_with_progress(
        root: &Path,
        keyring: &[TrustedKey],
        progress: &dyn Fn(u64, u64),
    ) -> Result<Self, LibraryError> {
        Self::open_at(root, keyring, None, progress)
    }

    /// [`Library::open`], with the directory holding the search index if it
    /// is not in the library database ([`Library::open_with_search_dir`]).
    fn open_at(
        root: &Path,
        keyring: &[TrustedKey],
        search_dir: Option<&Path>,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Self, LibraryError> {
        step("checking the library's folders");
        fs::create_dir_all(root)?;
        let plain_dir = |path: &Path| {
            fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.is_symlink())
        };
        if !plain_dir(root) {
            return Err(LibraryError::UnsafeDirectory(root.to_path_buf()));
        }
        for dir in [
            PACKS_DIR,
            IMAGES_DIR,
            INCOMING_DIR,
            saved::SAVED_OBJECTS_DIR,
        ] {
            let path = root.join(dir);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
            if !plain_dir(&path) {
                return Err(LibraryError::UnsafeDirectory(path));
            }
        }
        step("opening the database");
        let owner = Owner::claim(root)?;
        schema::recover_upgrade(root)?;
        let database = root.join(DATABASE);
        if fs::symlink_metadata(&database).is_ok_and(|meta| !meta.is_file()) {
            return Err(LibraryError::UnsafeDirectory(database));
        }
        // A split index is committed apart from the library, so a reader
        // could see the two disagree: it keeps the one connection.
        let connect = || -> Result<(Connection, i64, bool), LibraryError> {
            if search_dir.is_none() {
                match connections::open_writer(&database, true) {
                    Ok((conn, version)) => return Ok((conn, version, true)),
                    // No shared index of the log here (module docs of
                    // `connections`): one connection needs none.
                    Err(LibraryError::Sql(_)) => {}
                    Err(error) => return Err(error),
                }
            }
            connections::open_writer(&database, false).map(|(conn, v)| (conn, v, false))
        };
        let (mut conn, version, mut shared) = connect()?;
        // Nothing of a library a later version wrote is changed (UPD-004).
        if version > SCHEMA_VERSION {
            return Err(LibraryError::NewerLibrary { version });
        }
        if schema::is_old(&conn)? {
            step("migrating the library");
            schema::upgrade(conn, root, progress)?;
            (conn, _, shared) = connect()?;
        }
        step("setting up the database");
        connections::set_durability(&conn)?;
        // R-021: statement journals otherwise spill to a temporary file, a
        // third of what an install wrote (Android's build already keeps
        // them in memory).
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "cache_size", -CACHE_KIB)?;
        conn.pragma_update(None, "wal_autocheckpoint", CHECKPOINT_PAGES)?;
        conn.pragma_update(None, "journal_size_limit", LOG_LIMIT_BYTES)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::create_schema(&conn, search_dir.is_some())?;
        if let Some(dir) = search_dir {
            search_split::attach(&conn, dir)?;
            // These two are per database file; the ones above set only the
            // library's.
            let index = Some(rusqlite::DatabaseName::Attached("idx"));
            conn.pragma_update(index, "cache_size", -CACHE_KIB)?;
            conn.pragma_update(index, "journal_size_limit", LOG_LIMIT_BYTES)?;
        }
        let mut library = Self {
            root: root.to_path_buf(),
            readers: Readers::default(),
            conn: Mutex::new(conn),
            writer: Mutex::new(()),
            keyring: keyring.to_vec(),
            search_health: Mutex::new(SearchHealth::Ready),
            old_saves: Mutex::new(None),
            split: search_dir.is_some(),
            _owner: owner,
        };
        step("recovering after an interruption");
        library.recover()?;
        let health = library.check_search_unlocked(false);
        *lock(&library.search_health) = health;
        // Last: nothing reads through them before the library is whole.
        if shared {
            library.readers = Readers::open(&database)?;
        }
        Ok(library)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The tables of the library database; its own search index too, unless
    /// the index is `split` into another file, attached afterwards.
    fn create_schema(conn: &Connection, split: bool) -> Result<(), LibraryError> {
        conn.execute_batch(schema::TABLES_SQL)?;
        conn.execute_batch(saved::SAVED_SCHEMA_SQL)?;
        conn.execute_batch(schema::INDEXES_SQL)?;
        // What a rebuild a crash interrupted left; the published index is
        // untouched. REM-017: coverage is counted once after a change.
        conn.execute_batch(
            "DROP TABLE IF EXISTS article_fts_rebuild;
             DROP TABLE IF EXISTS search_rebuild;
             INSERT OR IGNORE INTO search_meta (key, value) VALUES ('verified', 0);",
        )?;
        let has_fts: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='article_fts')",
            [],
            |row| row.get(0),
        )?;
        if !has_fts && !split {
            search_split::forget(conn)?;
            let fresh: bool =
                conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM articles)", [], |row| {
                    row.get(0)
                })?;
            conn.execute_batch(&fts_definition("article_fts"))?;
            if fresh {
                // A new (or empty) library: its index is current.
                conn.execute(
                    "INSERT OR REPLACE INTO search_meta (key, value) VALUES ('format', ?1)",
                    params![SEARCH_FORMAT],
                )?;
            }
        }
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(())
    }

    /// Decide again whether an installed pack's file is still the pack it
    /// recorded and is trusted under the current keyring (REM-003). Only the
    /// header is read. `Ok(Some(key_id))` for a verified official pack,
    /// `Ok(None)` for a custom one, `Err` when it fails.
    fn reverify(
        &self,
        path: &Path,
        digest: &str,
        publisher: Option<&str>,
    ) -> Result<Option<String>, LibraryError> {
        let mut file = io::BufReader::new(File::open(path)?);
        let header = read_header(&mut file, fs::metadata(path)?.len())?;
        if header.digest_hex() != digest {
            return Err(LibraryError::Corrupt(format!("{digest} changed")));
        }
        match verify(&header, &self.keyring).map_err(LibraryError::Signature)? {
            Trust::Official {
                publisher: signed,
                key_id,
            } if publisher == Some(signed) => Ok(Some(hex(&key_id))),
            Trust::Custom if publisher.is_none() => Ok(None),
            _ => Err(LibraryError::Signature(SignatureError::PublisherMismatch)),
        }
    }

    /// Discard installs a crash interrupted, remove partial copies and
    /// files no row refers to, and mark packs whose file is missing (never
    /// silently forgotten). Search follows: a missing pack's articles are
    /// found through another copy, if any.
    fn recover(&self) -> Result<(), LibraryError> {
        self.discard_interrupted()?;
        // Nothing refers to what is removed here, so a removal that fails
        // (another program holds the file, a device error) waits for a later
        // open rather than keeping the library shut (REM-009.5).
        for entry in fs::read_dir(self.root.join(INCOMING_DIR))? {
            let path = entry?.path();
            if path.is_file() {
                let _ = remove_file(&path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(saved::SAVE_STAGING_PREFIX))
                && fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_dir())
            {
                // A save a crash interrupted (REM-008).
                let _ = remove_dir_all(&path);
            }
        }
        self.settle_saved_files()?;
        type Known = (String, String, Option<String>, Option<String>);
        let known: BTreeMap<String, Known> = {
            let conn = lock(&self.conn);
            let mut stmt =
                conn.prepare("SELECT digest, kind, state, publisher, key_id FROM packs")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get(0)?,
                    (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
                ))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        for kind in [PackKind::Articles, PackKind::Images] {
            let dir = self.root.join(dir_for(kind));
            for entry in fs::read_dir(&dir)? {
                let path = entry?.path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let digest = name.strip_suffix(".wpack");
                let ours = digest
                    .and_then(|digest| known.get(digest))
                    .is_some_and(|(k, ..)| kind_from_name(k) == Some(kind));
                if !ours && path.is_file() {
                    // Renamed into place but never published, or removed
                    // from the database but not yet deleted.
                    let _ = remove_file(&path);
                }
            }
        }
        for (digest, (kind, state, publisher, key_id)) in &known {
            let kind = kind_from_name(kind).ok_or_else(|| LibraryError::Corrupt(digest.clone()))?;
            let path = self.pack_path(kind, digest);
            let (now, verified_key) = if !path.is_file() {
                ("missing", key_id.clone())
            } else {
                match self.reverify(&path, digest, publisher.as_deref()) {
                    // A damaged pack stays damaged until it is restored or
                    // validates again: its header alone says nothing of its
                    // contents.
                    Ok(key) if state == "damaged" => ("damaged", key),
                    Ok(key) => ("ready", key),
                    // A file that cannot be read is not trusted either.
                    Err(_) => ("untrusted", key_id.clone()),
                }
            };
            if now == state && verified_key == *key_id {
                continue;
            }
            self.set_state(digest, now, verified_key.as_deref(), &[])?;
        }
        // An install that published but stopped before removing what it
        // replaces: older versions of an official family once a newer one of
        // the same family is ready, and recorded replacements.
        let superseded: Vec<String> = {
            let conn = lock(&self.conn);
            let mut stmt = conn.prepare(&format!(
                "SELECT digest FROM packs WHERE id IN ({SUPERSEDED})"
            ))?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for digest in superseded {
            self.remove_unchecked(&digest)?;
        }
        Ok(())
    }

    /// Record a pack's state (and the key that verified it) and, in the same
    /// transaction, record what it replaces and let each of its articles'
    /// copies settle which one is read and searched.
    fn set_state(
        &self,
        digest: &str,
        state: &str,
        key_id: Option<&str>,
        replaces: &[String],
    ) -> Result<(), LibraryError> {
        let mut conn = lock(&self.conn);
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE packs SET state=?1, key_id=?2 WHERE digest=?3",
            params![state, key_id, digest],
        )?;
        for old in replaces {
            tx.execute(
                "INSERT OR IGNORE INTO replacements (new, old)
                 SELECT n.id, o.id FROM packs n, packs o WHERE n.digest=?1 AND o.digest=?2",
                params![digest, old],
            )?;
        }
        let pages: Vec<(String, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT project, page_id FROM articles
                 WHERE pack=(SELECT id FROM packs WHERE digest=?1)",
            )?;
            let rows = stmt.query_map(params![digest], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        settle_winners(&tx, &self.root, &pages)?;
        commit(tx)?;
        Ok(())
    }

    /// The recorded state of the pack with this digest, if any.
    fn state_of(&self, digest: &str) -> Result<Option<String>, LibraryError> {
        Ok(self
            .reader()?
            .query_row(
                "SELECT state FROM packs WHERE digest=?1",
                params![digest],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Discard every staging pack. Call it only when no install is running:
    /// on open, or holding the writer lock.
    fn discard_interrupted(&self) -> Result<(), LibraryError> {
        let staged: Vec<String> = {
            let conn = lock(&self.conn);
            let mut stmt = conn.prepare("SELECT digest FROM packs WHERE state='staging'")?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for digest in &staged {
            self.discard_staged(digest)?;
        }
        Ok(())
    }

    /// Remove a staging pack's rows and search entries (its file, if it was
    /// renamed into place, is the caller's).
    fn discard_staged(&self, digest: &str) -> Result<(), LibraryError> {
        let mut conn = lock(&self.conn);
        let tx = conn.transaction()?;
        let entries = entry_rowids(
            &tx,
            "SELECT fts_rowid FROM articles
             WHERE pack=(SELECT id FROM packs WHERE digest=?1) AND fts_rowid IS NOT NULL",
            digest,
        )?;
        ranking_totals::delete_entries(&tx, &entries)?;
        tx.execute(
            "DELETE FROM packs WHERE digest=?1 AND state='staging'",
            params![digest],
        )?;
        commit(tx)?;
        Ok(())
    }

    fn pack_path(&self, kind: PackKind, digest: &str) -> PathBuf {
        self.root
            .join(dir_for(kind))
            .join(format!("{digest}.wpack"))
    }

    /// Whether installing the pack whose header starts `input` would change
    /// nothing: the same digest is installed and ready, or (for an official
    /// pack that verifies) a newer usable version of its family is. A pack
    /// recorded but missing, untrusted or damaged is not: importing it
    /// restores it (REM-005). Reads only the header. A
    /// pack whose header does not verify is not reported installed, so its
    /// install reports why.
    pub fn is_installed<R: Read>(
        &self,
        mut input: R,
        max_bytes: u64,
    ) -> Result<bool, LibraryError> {
        let header = read_header(&mut input, max_bytes)?;
        match self.state_of(&header.digest_hex())?.as_deref() {
            Some("ready") => return Ok(true),
            // Missing, untrusted or damaged: importing it restores it. A
            // staging row is not an installed pack (see install_blocker).
            Some(_) => return Ok(false),
            None => {}
        }
        let Ok(trust) = verify(&header, &self.keyring) else {
            return Ok(false);
        };
        let authority = authority(trust_publisher(&trust));
        Ok(Self::install_blocker(&*self.reader()?, &header, &authority)?.is_some())
    }

    /// What installing this pack retires (REM-004): for an official pack,
    /// the older versions of its family; for a custom pack, exactly the
    /// packs the caller named, each checked to be a custom pack of the same
    /// family.
    fn replaced_by(
        &self,
        header: &Header,
        authority: &str,
        replacing: &[String],
    ) -> Result<Vec<String>, LibraryError> {
        let manifest = &header.manifest;
        let conn = lock(&self.conn);
        if authority != CUSTOM {
            if let Some(named) = replacing.first() {
                return Err(LibraryError::InvalidReplacement(named.clone()));
            }
            let mut stmt = conn.prepare(
                "SELECT digest FROM packs
                 WHERE project=?1 AND kind=?2 AND authority=?3 AND lineage=?4 AND version<?5
                   AND digest<>?6
                 ORDER BY digest",
            )?;
            let rows = stmt.query_map(
                params![
                    manifest.project,
                    kind_name(manifest.kind),
                    authority,
                    manifest.lineage,
                    as_i64(manifest.version)?,
                    header.digest_hex()
                ],
                |row| row.get(0),
            )?;
            return Ok(rows.collect::<Result<_, _>>()?);
        }
        let mut named: Vec<String> = replacing.to_vec();
        named.sort();
        named.dedup();
        for digest in &named {
            let same_family: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM packs
                 WHERE digest=?1 AND state<>'staging' AND authority='custom'
                   AND project=?2 AND kind=?3 AND lineage=?4)",
                params![
                    digest,
                    manifest.project,
                    kind_name(manifest.kind),
                    manifest.lineage
                ],
                |row| row.get(0),
            )?;
            if !same_family {
                return Err(LibraryError::InvalidReplacement(digest.clone()));
            }
        }
        Ok(named)
    }

    fn install_blocker(
        conn: &Connection,
        header: &Header,
        authority: &str,
    ) -> Result<Option<LibraryError>, LibraryError> {
        let digest = header.digest_hex();
        // A staging row is not an installed pack: it is an install still
        // running, or one that failed and could not clean up.
        let usable: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM packs WHERE digest=?1 AND state='ready')",
            params![digest],
            |row| row.get(0),
        )?;
        if usable {
            return Ok(Some(LibraryError::AlreadyInstalled));
        }
        if authority == CUSTOM {
            // Custom versions are claims: they block nothing.
            return Ok(None);
        }
        let manifest = &header.manifest;
        // Only a usable newer version blocks: a missing or failed one must
        // not stand in the way of restoring or installing a good copy.
        let newest: Option<i64> = conn.query_row(
            "SELECT MAX(version) FROM packs
             WHERE project=?1 AND kind=?2 AND authority=?3 AND lineage=?4
               AND state='ready' AND digest<>?5",
            params![
                manifest.project,
                kind_name(manifest.kind),
                authority,
                manifest.lineage,
                digest
            ],
            |row| row.get(0),
        )?;
        let version = as_i64(header.manifest.version)?;
        match newest {
            Some(installed) if installed >= version => Ok(Some(LibraryError::Superseded {
                installed: installed as u64,
            })),
            _ => Ok(None),
        }
    }

    /// Install one pack from `input` in a single pass. `approve` sees the
    /// checked header (trust decided) before any payload is read; returning
    /// false installs nothing. An official pack retires older versions of
    /// its family (same project, kind, publisher and lineage) once it is in
    /// place; a custom pack replaces nothing and installs beside any other.
    pub fn install<R: Read>(
        &self,
        input: R,
        max_bytes: u64,
        approve: impl FnOnce(&PackSummary) -> bool,
    ) -> Result<InstalledPack, LibraryError> {
        self.install_replacing(input, max_bytes, &[], approve)
    }

    /// Install a custom pack that replaces exactly the installed custom
    /// packs `replacing` names (REM-004): each must be a custom pack of the
    /// incoming pack's family (project, kind, lineage), or nothing is
    /// installed. They are removed once the new pack is in place; the
    /// summary `approve` sees lists them. Use only for a replacement the
    /// person confirmed for those exact packs; an official pack takes
    /// none (its publisher's family replaces itself).
    pub fn install_replacing<R: Read>(
        &self,
        mut input: R,
        max_bytes: u64,
        replacing: &[String],
        approve: impl FnOnce(&PackSummary) -> bool,
    ) -> Result<InstalledPack, LibraryError> {
        step("creating the pack's copy");
        let incoming = self.root.join(INCOMING_DIR);
        let part_path = incoming.join(format!(
            "{}-{}.part",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let mut part = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&part_path)?;
        let _writer = lock(&self.writer);
        let mut tee = Tee {
            input: &mut input,
            out: &mut part,
            copy: true,
        };
        let result = self.install_into(&mut tee, &part_path, max_bytes, replacing, approve);
        if result.is_err() {
            drop(part);
            let _ = fs::remove_file(&part_path);
        }
        result
    }

    /// Install a pack already in a file (a download, or a copy a folder
    /// import made). The file is checked where it is and, if it is on the
    /// library's file system, moved into the library rather than copied, so
    /// it never needs twice its size. On failure the file is left where it
    /// was.
    pub fn install_file(
        &self,
        path: &Path,
        max_bytes: u64,
        approve: impl FnOnce(&PackSummary) -> bool,
    ) -> Result<InstalledPack, LibraryError> {
        step("opening the pack file");
        if !same_file_system(path, &self.root.join(PACKS_DIR))? {
            return self.install(
                io::BufReader::with_capacity(1 << 20, File::open(path)?),
                max_bytes,
                approve,
            );
        }
        let mut local = File::open(path)?;
        let input = io::BufReader::with_capacity(1 << 20, local.try_clone()?);
        let _writer = lock(&self.writer);
        let mut tee = Tee {
            input,
            out: &mut local,
            copy: false,
        };
        self.install_into(&mut tee, path, max_bytes, &[], approve)
    }

    /// Install the pack `tee` reads; `part_path` is its local copy, moved
    /// into the library once everything checks out.
    fn install_into<R: Read>(
        &self,
        tee: &mut Tee<'_, R>,
        part_path: &Path,
        max_bytes: u64,
        replacing: &[String],
        approve: impl FnOnce(&PackSummary) -> bool,
    ) -> Result<InstalledPack, LibraryError> {
        // Installs run one at a time, so any staging rows are what a failed
        // install could not clean up (REM-021.6).
        step("preparing the install");
        self.discard_interrupted()?;
        step("checking the pack");
        let header = read_header(tee, max_bytes)?;
        let trust = verify(&header, &self.keyring).map_err(LibraryError::Signature)?;
        let authority = authority(trust_publisher(&trust));
        let blocker = Self::install_blocker(&lock(&self.conn), &header, &authority)?;
        if let Some(blocker) = blocker {
            return Err(blocker);
        }
        let manifest = &header.manifest;
        let digest = header.digest_hex();
        let replaces = self.replaced_by(&header, &authority, replacing)?;
        // A pack recorded but not usable is restored from these bytes.
        let restoring = self
            .pack(&digest)?
            .filter(|installed| installed.state != PackState::Ready);
        let summary = PackSummary {
            digest: digest.clone(),
            pack_id: manifest.pack_id.clone(),
            kind: manifest.kind,
            project: manifest.project.clone(),
            text_license: manifest.license.text_spdx.clone(),
            lineage: manifest.lineage.clone(),
            version: manifest.version,
            trust: trust.clone(),
            articles: manifest.counts.articles,
            images: manifest.counts.images,
            bytes: header.file_bytes(),
            replaces: replaces.clone(),
            restores: restoring.is_some(),
            image_volumes: manifest.image_volumes.clone(),
        };
        if !approve(&summary) {
            return Err(LibraryError::Declined);
        }
        if let Some(installed) = restoring {
            return self.restore(&header, &trust, installed, tee, part_path, &replaces);
        }
        let (publisher, key_id) = match &trust {
            Trust::Official { publisher, key_id } => {
                (Some(publisher.to_string()), Some(hex(key_id)))
            }
            Trust::Custom => (None, None),
        };
        if publisher.is_none() && matches!(manifest.origin, Origin::Official { .. }) {
            return Err(LibraryError::Signature(SignatureError::Unsigned));
        }
        step("recording the pack");
        let mut conn = lock(&self.conn);
        let staging = Unflushed::new(&mut conn)?;
        let tx = staging.0.transaction()?;
        tx.execute(
            "INSERT INTO packs (digest,kind,pack_id,project,snapshot,lineage,version,publisher,
                                key_id,articles,images,bytes,image_volumes,text_license,state,
                                authority)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,'staging',?15)",
            params![
                digest,
                kind_name(manifest.kind),
                manifest.pack_id,
                manifest.project,
                manifest.snapshot,
                manifest.lineage,
                as_i64(manifest.version)?,
                publisher,
                key_id,
                as_i64(manifest.counts.articles)?,
                as_i64(manifest.counts.images)?,
                as_i64(header.file_bytes())?,
                manifest.image_volumes.join("\n"),
                manifest.license.text_spdx,
                authority,
            ],
        )?;
        for old in &replaces {
            tx.execute(
                "INSERT INTO replacements (new, old)
                 SELECT n.id, o.id FROM packs n, packs o WHERE n.digest=?1 AND o.digest=?2",
                params![digest, old],
            )?;
        }
        commit(tx)?;
        drop(staging);
        drop(conn);
        let final_path = self
            .root
            .join(dir_for(manifest.kind))
            .join(format!("{digest}.wpack"));
        let staged = self.stage(&header, tee, part_path, &final_path, &digest);
        if let Err(error) = staged {
            let _ = self.discard_staged(&digest);
            if !part_path.exists() {
                // Moved into place, then publishing failed: put it back.
                let _ = fs::rename(&final_path, part_path);
            }
            return Err(error);
        }
        // What it replaces goes once it is ready (recovery finishes this
        // after a crash: the replacements are recorded).
        step("removing the replaced version");
        for old in replaces {
            self.remove_unchecked(&old)?;
        }
        self.bound_log();
        self.pack(&digest)?.ok_or(LibraryError::NotInstalled)
    }

    /// Restore an installed pack that is missing, untrusted or damaged from
    /// a copy with the same digest (REM-005). Same digest means the same
    /// manifest, so the same objects: its recorded index is kept. Every
    /// object is verified as it is copied; only then is the file renamed into
    /// place and the pack made ready, retiring what an official pack's newer
    /// version replaces. On any failure the recorded pack is untouched.
    fn restore<R: Read>(
        &self,
        header: &Header,
        trust: &Trust,
        installed: InstalledPack,
        tee: &mut Tee<'_, R>,
        part_path: &Path,
        replaces: &[String],
    ) -> Result<InstalledPack, LibraryError> {
        let digest = header.digest_hex();
        if trust_publisher(trust) != installed.publisher.as_deref()
            || installed.kind != header.manifest.kind
        {
            return Err(LibraryError::Corrupt(format!(
                "{digest} is not the recorded pack"
            )));
        }
        step("restoring the pack");
        read_objects(tee, header, |_, _, _| Ok(()))?;
        sync_file(tee.out)?;
        let final_path = self.pack_path(installed.kind, &digest);
        rename(part_path, &final_path)?;
        sync_dir(final_path.parent().expect("pack directory"))?;
        let key_id = match trust {
            Trust::Official { key_id, .. } => Some(hex(key_id)),
            Trust::Custom => None,
        };
        self.set_state(&digest, "ready", key_id.as_deref(), replaces)?;
        for old in replaces {
            self.remove_unchecked(old)?;
        }
        self.pack(&digest)?.ok_or(LibraryError::NotInstalled)
    }

    /// Copy, check and index a staging pack, put its file in place and
    /// publish it.
    fn stage<R: Read>(
        &self,
        header: &Header,
        tee: &mut Tee<'_, R>,
        part_path: &Path,
        final_path: &Path,
        digest: &str,
    ) -> Result<(), LibraryError> {
        let manifest = &header.manifest;
        let mut record_table = Vec::new();
        let mut volume_map = Vec::new();
        step("copying the pack");
        match manifest.kind {
            PackKind::Images => self.stream_volume(header, tee, digest)?,
            PackKind::Articles => {
                read_objects(tee, header, |object, _, reader| {
                    if object.path == RECORD_TABLE {
                        if object.bytes > MAX_RECORD_TABLE_BYTES {
                            return Err(ContainerError::ResourceBudget);
                        }
                        reader.read_to_end(&mut record_table)?;
                    }
                    if object.path == IMAGE_VOLUME_MAP {
                        if object.bytes > image_volume_map::MAX_MAP_BYTES {
                            return Err(ContainerError::ResourceBudget);
                        }
                        reader.read_to_end(&mut volume_map)?;
                    }
                    // The shard is copied and hashed as it streams past;
                    // its frames are read back from the local copy below.
                    Ok(())
                })?;
            }
        }
        step("flushing the pack to disk");
        sync_file(tee.out)?;
        let mut unchanged = Vec::new();
        if manifest.kind == PackKind::Articles {
            unchanged = self.index_articles(header, tee.out, &record_table, digest)?;
            if !volume_map.is_empty() {
                self.index_image_volumes(header, &volume_map, digest)?;
            }
        }
        step("moving the pack into place");
        rename(part_path, final_path)?;
        sync_dir(final_path.parent().expect("pack directory"))?;
        step("publishing");
        self.publish(digest, &manifest.project, &unchanged)
    }

    /// Record a staging article pack's image-volume map (REM-014). The map
    /// was checked against the pack's digest as it streamed; here its
    /// entries are checked against the pack's own volumes.
    fn index_image_volumes(
        &self,
        header: &Header,
        map: &[u8],
        digest: &str,
    ) -> Result<(), LibraryError> {
        step("staging the image map");
        let entries = image_volume_map::decode(map, header.manifest.image_volumes.len())
            .map_err(|error| LibraryError::Corrupt(format!("image-volume map: {error:?}")))?;
        let mut conn = lock(&self.conn);
        let staging = Unflushed::new(&mut conn)?;
        let tx = staging.0.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO image_volume_of (pack, sha256, volume)
                 VALUES ((SELECT id FROM packs WHERE digest=?1), ?2, ?3)",
            )?;
            for (sha, volume) in &entries {
                insert.execute(params![digest, &sha[..], volume])?;
            }
        }
        commit(tx)?;
        Ok(())
    }

    /// Make a staging pack ready: its copies that won take over the search
    /// entries of the copies they beat.
    /// Make the staged pack `digest` ready. In the same transaction each of
    /// its `unchanged` articles takes over the search entry of the copy it
    /// beats, and the other beaten copies' entries are deleted.
    fn publish(
        &self,
        digest: &str,
        project: &str,
        unchanged: &[Unchanged],
    ) -> Result<(), LibraryError> {
        let mut conn = lock(&self.conn);
        // This commit makes the pack readable, so it must be on the disk
        // with everything staged before it.
        conn.pragma_update(None, "synchronous", "FULL")?;
        let tx = conn.transaction()?;
        take_over_entries(&tx, digest, project, unchanged)?;
        let beaten = entry_rowids(
            &tx,
            "SELECT o.fts_rowid FROM articles n JOIN articles o
               ON o.project=n.project AND o.page_id=n.page_id AND o.pack<>n.pack
             WHERE n.pack=(SELECT id FROM packs WHERE digest=?1) AND n.fts_rowid IS NOT NULL AND o.fts_rowid IS NOT NULL",
            digest,
        )?;
        ranking_totals::delete_entries(&tx, &beaten)?;
        // Driven by the new pack's articles, so its cost does not grow with
        // the library (ARCH-001 scale test).
        tx.execute(
            "UPDATE articles SET fts_rowid=NULL WHERE rowid IN
               (SELECT o.rowid FROM articles n JOIN articles o
                  ON o.project=n.project AND o.page_id=n.page_id AND o.pack<>n.pack
                WHERE n.pack=(SELECT id FROM packs WHERE digest=?1) AND n.fts_rowid IS NOT NULL AND o.fts_rowid IS NOT NULL)",
            params![digest],
        )?;
        tx.execute(
            "UPDATE packs SET state='ready' WHERE digest=?1 AND state='staging'",
            params![digest],
        )?;
        commit(tx)?;
        Ok(())
    }

    fn stream_volume<R: Read>(
        &self,
        header: &Header,
        input: &mut R,
        digest: &str,
    ) -> Result<(), LibraryError> {
        type Pending = Vec<([u8; 32], String, u64, u64)>;
        let mut types: BTreeMap<String, (String, u64)> = BTreeMap::new();
        let mut bad_image: Option<LibraryError> = None;
        let mut pending: Pending = Vec::new();
        let mut write_error: Option<LibraryError> = None;
        let flush = |pending: &mut Pending| -> Result<(), LibraryError> {
            if pending.is_empty() {
                return Ok(());
            }
            step("staging images");
            let mut conn = lock(&self.conn);
            let staging = Unflushed::new(&mut conn)?;
            let tx = staging.0.transaction()?;
            {
                let mut insert = tx.prepare(
                    "INSERT INTO images (sha256,pack,mime,offset,bytes)
                     VALUES (?1, (SELECT id FROM packs WHERE digest=?2), ?3, ?4, ?5)",
                )?;
                for (raw, mime, offset, bytes) in pending.drain(..) {
                    insert.execute(params![
                        raw.to_vec(),
                        digest,
                        mime,
                        as_i64(offset)?,
                        as_i64(bytes)?
                    ])?;
                }
            }
            commit(tx)?;
            Ok(())
        };
        read_objects(input, header, |object, offset, reader| {
            if bad_image.is_some() || write_error.is_some() {
                return Ok(());
            }
            if object.path == IMAGE_INDEX {
                if object.bytes > MAX_IMAGE_INDEX_BYTES {
                    return Err(ContainerError::ResourceBudget);
                }
                let mut bytes = Vec::new();
                reader.read_to_end(&mut bytes)?;
                match parse_media_index(&bytes) {
                    Ok(images) => {
                        for image in images {
                            types.insert(image.sha256, (image.mime, image.bytes));
                        }
                    }
                    Err(_) => bad_image = Some(LibraryError::BadImage("image index".into())),
                }
                // Every image the manifest lists must be in the index.
                if types.len() as u64 != header.manifest.counts.images {
                    bad_image = Some(LibraryError::BadImage("image index".into()));
                }
                return Ok(());
            }
            let sha = object.sha256.clone();
            let Some((mime, bytes)) = types.get(&sha).cloned() else {
                bad_image = Some(LibraryError::BadImage(sha));
                return Ok(());
            };
            if bytes != object.bytes
                || object.bytes > MAX_PACK_IMAGE_BYTES
                || !PACK_IMAGE_TYPES.contains(&mime.as_str())
            {
                bad_image = Some(LibraryError::BadImage(sha));
                return Ok(());
            }
            let mut buffer = Vec::with_capacity(object.bytes as usize);
            reader.read_to_end(&mut buffer)?;
            if !image_bytes_are(&mime, &buffer) {
                bad_image = Some(LibraryError::BadImage(sha));
                return Ok(());
            }
            let Some(raw) = decode_sha(&sha) else {
                bad_image = Some(LibraryError::BadImage(sha));
                return Ok(());
            };
            pending.push((raw, mime, offset, object.bytes));
            if pending.len() >= IMAGE_BATCH {
                if let Err(error) = flush(&mut pending) {
                    write_error = Some(error);
                }
            }
            Ok(())
        })?;
        if let Some(error) = bad_image.or(write_error) {
            return Err(error);
        }
        flush(&mut pending)
    }

    /// Stage an article pack's rows and search entries. Returns the articles
    /// that need no entry written: the copy now searched has the same one,
    /// which [`Self::publish`] hands over (REM-021.6).
    fn index_articles(
        &self,
        header: &Header,
        part: &mut File,
        record_table: &[u8],
        digest: &str,
    ) -> Result<Vec<Unchanged>, LibraryError> {
        step("reading the article index");
        let manifest = &header.manifest;
        let version = as_i64(manifest.version)?;
        let (shard, shard_offset) = header
            .object_offsets()
            .into_iter()
            .find(|(object, _)| object.path == ARTICLE_SHARD)
            .map(|(object, offset)| (object.bytes, offset))
            .ok_or_else(|| LibraryError::Corrupt("no article shard".into()))?;
        let table = RecordTable::decode(record_table, shard)?;
        if table.records.len() as u64 != manifest.counts.articles
            || table.titles.len() as u64 != manifest.counts.titles
        {
            return Err(LibraryError::Records(RecordTableError::Malformed));
        }
        let mut titles_by_page: BTreeMap<u64, Vec<&str>> = BTreeMap::new();
        for title in &table.titles {
            if !valid_navigation_title(&title.normalized)
                || wikipedia_title_key(&title.normalized) != title.normalized
            {
                return Err(LibraryError::Records(RecordTableError::Title));
            }
            titles_by_page
                .entry(title.page_id)
                .or_default()
                .push(&title.normalized);
        }
        step("staging title rows");
        for batch in table.titles.chunks(ARTICLE_BATCH) {
            let mut conn = lock(&self.conn);
            let staging = Unflushed::new(&mut conn)?;
            let tx = staging.0.transaction()?;
            {
                let mut insert = tx.prepare(
                    "INSERT INTO titles (pack,project,normalized,page_id)
                     VALUES ((SELECT id FROM packs WHERE digest=?1), ?2, ?3, ?4)",
                )?;
                for title in batch {
                    insert.execute(params![
                        digest,
                        manifest.project,
                        title.normalized,
                        as_i64(title.page_id)?
                    ])?;
                }
            }
            commit(tx)?;
        }
        search_merge::configure(&lock(&self.conn))?;
        // An index due for a rebuild may hold rows written another way.
        let reuse = !matches!(*lock(&self.search_health), SearchHealth::NeedsRebuild(_));
        let mut unchanged = Vec::new();
        // What an earlier batch, or one a crash ended, left to merge.
        self.merge_during_install()?;
        part.seek(SeekFrom::Start(shard_offset))?;
        let mut frame = Vec::new();
        for (number, batch) in table.records.chunks(ARTICLE_BATCH).enumerate() {
            step_batch("staging article batch", number + 1);
            // Read, check and prepare the batch without holding the
            // database, then write it in one short transaction.
            let mut prepared = Vec::with_capacity(batch.len());
            for record in batch {
                frame.resize(record.frame_bytes as usize, 0);
                part.read_exact(&mut frame)?;
                let actual: [u8; 32] = Sha256::digest(&frame).into();
                if actual != record.frame_sha256 {
                    return Err(LibraryError::ArticleMismatch(format!(
                        "page {} frame digest",
                        record.page_id
                    )));
                }
                let PageRecord::Article(article) = decode_record_at(&frame, 0)?.record else {
                    return Err(LibraryError::ArticleMismatch(format!(
                        "page {} is not an article",
                        record.page_id
                    )));
                };
                let mismatch = |what: &str| {
                    LibraryError::ArticleMismatch(format!("page {}: {what}", record.page_id))
                };
                if article.key.project != manifest.project || article.key.page_id != record.page_id
                {
                    return Err(mismatch("identity"));
                }
                if article.title != record.title {
                    return Err(mismatch("title"));
                }
                if record.revision_id != Some(article.revision.revision_id) {
                    return Err(mismatch("revision"));
                }
                if article.wikidata_id != record.wikidata_id {
                    return Err(mismatch("Wikidata item"));
                }
                if !wiki_model::html_within_display_limits(&article.rendered_html) {
                    return Err(LibraryError::ArticleTooComplex(article.title.clone()));
                }
                let own = wikipedia_title_key(&article.title);
                let names = titles_by_page
                    .get(&record.page_id)
                    .map_or(&[][..], Vec::as_slice);
                if !names.contains(&own.as_str()) {
                    return Err(mismatch("title missing from the title index"));
                }
                let mut known: BTreeSet<String> = BTreeSet::new();
                known.insert(own);
                for alias in &article.aliases {
                    known.insert(wikipedia_title_key(alias));
                }
                let redirects: Vec<&str> = names
                    .iter()
                    .copied()
                    .filter(|name| !known.contains(*name))
                    .collect();
                let row = search_row(&article, &redirects)?;
                prepared.push((record, article.revision.revision_id, names, row));
            }
            let mut conn = lock(&self.conn);
            // Split: these rows advance the index's generation too.
            let staging = Unflushed::when(&mut conn, !self.split)?;
            let tx = staging.0.transaction()?;
            let mut winners = Vec::with_capacity(prepared.len());
            for (record, revision, names, (title, body)) in prepared {
                let page = as_i64(record.page_id)?;
                let revision = as_i64(revision)?;
                tx.execute(
                    "INSERT INTO articles (pack,project,page_id,title,revision_id,wikidata_id,
                                           frame_offset,frame_bytes,frame_sha256)
                     VALUES ((SELECT id FROM packs WHERE digest=?1),?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![
                        digest,
                        manifest.project,
                        page,
                        record.title,
                        revision,
                        record.wikidata_id,
                        as_i64(shard_offset + record.frame_offset)?,
                        as_i64(record.frame_bytes)?,
                        record.frame_sha256.to_vec(),
                    ],
                )?;
                // The copy that wins now, among ready packs. If this one
                // beats it, it gets a search entry, unseen until publish.
                let current: Option<Current> = tx
                    .query_row(
                        "SELECT a.revision_id, p.version, p.digest, a.frame_sha256,
                                a.fts_rowid IS NOT NULL
                         FROM articles a
                         JOIN packs p ON p.id=a.pack
                         WHERE a.project=?1 AND a.page_id=?2 AND p.state='ready'
                         ORDER BY a.revision_id DESC, p.version DESC, p.digest ASC LIMIT 1",
                        params![manifest.project, page],
                        |row| {
                            Ok(Current {
                                revision: row.get(0)?,
                                version: row.get(1)?,
                                pack: row.get(2)?,
                                frame_sha256: row.get(3)?,
                                searched: row.get(4)?,
                            })
                        },
                    )
                    .optional()?;
                let wins = current.as_ref().is_none_or(|held| {
                    (Reverse(revision), Reverse(version), digest)
                        < (
                            Reverse(held.revision),
                            Reverse(held.version),
                            held.pack.as_str(),
                        )
                });
                if !wins {
                    continue;
                }
                // A search row is made of the article in its frame and the
                // pack's titles for its page: with both the same, so is it.
                let same = match &current {
                    Some(held)
                        if reuse
                            && held.searched
                            && held.frame_sha256 == record.frame_sha256
                            && same_titles(&tx, &manifest.project, page, &held.pack, names)? =>
                    {
                        Some(held.pack.clone())
                    }
                    _ => None,
                };
                if let Some(holder) = same {
                    unchanged.push(Unchanged { page, holder });
                } else {
                    winners.push(Entry {
                        project: manifest.project.clone(),
                        page,
                        pack: digest.to_owned(),
                        title,
                        body,
                    });
                }
            }
            add_entries(&tx, winners)?;
            commit(tx)?;
            drop(staging);
            drop(conn);
            self.merge_during_install()?;
        }
        Ok(unchanged)
    }

    /// Remove an installed pack. An image volume still named by an installed
    /// article pack is kept unless a newer version of it is installed.
    pub fn remove(&self, digest: &str) -> Result<(), LibraryError> {
        let _writer = lock(&self.writer);
        let Some(pack) = self.pack(digest)? else {
            return Err(LibraryError::NotInstalled);
        };
        if pack.kind == PackKind::Images {
            // Only article packs of the volume's own project and authority
            // depend on it, and only a newer volume of its family stands in.
            let family = authority(pack.publisher.as_deref());
            let replaced: bool = lock(&self.conn).query_row(
                "SELECT EXISTS(SELECT 1 FROM packs
                 WHERE project=?1 AND kind='images' AND authority=?2 AND lineage=?3
                   AND version>?4)",
                params![pack.project, family, pack.lineage, as_i64(pack.version)?],
                |row| row.get(0),
            )?;
            if !replaced {
                let users: Vec<String> = self
                    .packs()?
                    .into_iter()
                    .filter(|p| p.uses_volume(&pack))
                    .map(|p| p.pack_id)
                    .collect();
                if !users.is_empty() {
                    return Err(LibraryError::VolumeInUse(users));
                }
            }
        }
        self.remove_unchecked(digest)
    }

    /// Remove a pack; the caller holds the writer lock (or is opening).
    fn remove_unchecked(&self, digest: &str) -> Result<(), LibraryError> {
        let Some(pack) = self.pack(digest)? else {
            return Err(LibraryError::NotInstalled);
        };
        let mut conn = lock(&self.conn);
        let tx = conn.transaction()?;
        let pages: Vec<(String, i64, Option<i64>)> = {
            let mut stmt = tx.prepare(
                "SELECT project, page_id, fts_rowid FROM articles
                     WHERE pack=(SELECT id FROM packs WHERE digest=?1)",
            )?;
            let rows = stmt.query_map(params![digest], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let entries: Vec<i64> = pages.iter().filter_map(|(_, _, row)| *row).collect();
        ranking_totals::delete_entries(&tx, &entries)?;
        tx.execute("DELETE FROM packs WHERE digest=?1", params![digest])?;
        // A page another pack also holds is searchable again through it.
        let searched: Vec<(String, i64)> = pages
            .into_iter()
            .filter(|(_, _, row)| row.is_some())
            .map(|(project, page, _)| (project, page))
            .collect();
        settle_winners(&tx, &self.root, &searched)?;
        commit(tx)?;
        drop(conn);
        // A read begun before the commit may still open the file.
        self.readers.wait();
        match remove_file(&self.pack_path(pack.kind, digest)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // Left for the next open to remove: no row refers to it now.
            Err(_) => {}
        }
        self.bound_log();
        Ok(())
    }

    /// One installed pack.
    pub fn pack(&self, digest: &str) -> Result<Option<InstalledPack>, LibraryError> {
        Ok(self
            .packs_where("AND digest=?1", params![digest])?
            .into_iter()
            .next())
    }

    /// Every installed pack, by lineage then version.
    ///
    /// A replacement is published before what it replaces is removed, so
    /// for that moment both are recorded: only the replacement is listed.
    pub fn packs(&self) -> Result<Vec<InstalledPack>, LibraryError> {
        self.packs_where(&format!("AND id NOT IN ({SUPERSEDED})"), [])
    }

    fn packs_where<P: rusqlite::Params>(
        &self,
        filter: &str,
        args: P,
    ) -> Result<Vec<InstalledPack>, LibraryError> {
        let conn = self.reader()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT digest,kind,pack_id,project,snapshot,lineage,version,publisher,key_id,
                    articles,images,bytes,image_volumes,state,text_license
             FROM packs WHERE state<>'staging' {filter} ORDER BY lineage, version"
        ))?;
        let rows = stmt.query_map(args, |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, i64>(9)?,
                row.get::<_, i64>(10)?,
                row.get::<_, i64>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, String>(14)?,
            ))
        })?;
        let mut packs = Vec::new();
        for row in rows {
            let row = row?;
            packs.push(InstalledPack {
                kind: kind_from_name(&row.1).ok_or_else(|| LibraryError::Corrupt(row.0.clone()))?,
                digest: row.0,
                pack_id: row.2,
                project: row.3,
                snapshot: row.4,
                lineage: row.5,
                version: row.6 as u64,
                trust: match (row.13.as_str(), &row.7) {
                    ("ready", Some(_)) => InstalledTrust::VerifiedPublisher,
                    ("ready", None) => InstalledTrust::Custom,
                    ("untrusted" | "damaged", _) => InstalledTrust::Failed,
                    _ => InstalledTrust::Unchecked,
                },
                state: match row.13.as_str() {
                    "ready" => PackState::Ready,
                    "untrusted" => PackState::Untrusted,
                    "damaged" => PackState::Damaged,
                    _ => PackState::Missing,
                },
                publisher: row.7,
                key_id: row.8,
                articles: row.9 as u64,
                images: row.10 as u64,
                bytes: row.11 as u64,
                image_volumes: row
                    .12
                    .split('\n')
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .collect(),
                available: row.13 == "ready",
                text_license: row.14,
            });
        }
        Ok(packs)
    }

    /// The winning copy of an article, its bytes re-checked.
    pub fn article(&self, project: &str, page_id: u64) -> Result<Option<Article>, LibraryError> {
        Ok(self
            .article_with_source(project, page_id)?
            .map(|found| found.article))
    }

    /// [`Self::article`] with the pack it comes from and that pack's text
    /// licence.
    pub fn article_with_source(
        &self,
        project: &str,
        page_id: u64,
    ) -> Result<Option<FoundArticle>, LibraryError> {
        let page = as_i64(page_id)?;
        let conn = self.reader()?;
        let winner: Option<(String, String)> = conn
            .query_row(
                "SELECT p.digest, p.text_license FROM articles a JOIN packs p ON p.id=a.pack
                 WHERE a.project=?1 AND a.page_id=?2 AND p.state='ready'
                 ORDER BY a.revision_id DESC, p.version DESC, p.digest ASC LIMIT 1",
                params![project, page],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((pack, text_license)) = winner else {
            return Ok(None);
        };
        let article = read_article_copy(&conn, &self.root, project, page, &pack)?;
        Ok(Some(FoundArticle {
            article,
            pack,
            text_license,
        }))
    }

    /// The digest of the pack the winning copy of an article is read from.
    pub fn article_pack(
        &self,
        project: &str,
        page_id: u64,
    ) -> Result<Option<String>, LibraryError> {
        Ok(self
            .reader()?
            .query_row(
                "SELECT p.digest FROM articles a JOIN packs p ON p.id=a.pack
                 WHERE a.project=?1 AND a.page_id=?2 AND p.state='ready'
                 ORDER BY a.revision_id DESC, p.version DESC, p.digest ASC LIMIT 1",
                params![project, as_i64(page_id)?],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Every article of one installed article pack, in page order, each
    /// re-checked. Stops at the first error `visit` returns.
    pub fn visit_articles<E: From<LibraryError>>(
        &self,
        digest: &str,
        mut visit: impl FnMut(Article) -> Result<(), E>,
    ) -> Result<(), E> {
        let pages: Vec<(String, i64)> = {
            let conn = self.reader()?;
            let mut stmt = conn
                .prepare(
                    "SELECT project, page_id FROM articles
                     WHERE pack=(SELECT id FROM packs WHERE digest=?1) ORDER BY page_id",
                )
                .map_err(LibraryError::from)?;
            let rows = stmt
                .query_map(params![digest], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(LibraryError::from)?;
            rows.collect::<Result<_, _>>().map_err(LibraryError::from)?
        };
        for (project, page) in pages {
            let article = read_article_copy(&*self.reader()?, &self.root, &project, page, digest)?;
            visit(article)?;
        }
        Ok(())
    }

    /// The distinct image credits (source, creator, licence) of one article
    /// pack's articles, at most `max`, in a fixed order (SEC-002).
    pub fn media_credits(&self, digest: &str, max: usize) -> Result<MediaCredits, LibraryError> {
        type Key = (String, String, String, u8);
        let mut found: BTreeMap<Key, Option<wiki_model::MediaDerivation>> = BTreeMap::new();
        let mut truncated = false;
        self.visit_articles(digest, |article| {
            for asset in &article.media {
                let url = asset.source_url.trim();
                let key = (
                    if url.len() <= MAX_CREDIT_URL_BYTES && !url.chars().any(char::is_control) {
                        url.to_owned()
                    } else {
                        String::new()
                    },
                    clean_credit_text(&asset.creator),
                    clean_credit_text(&asset.license),
                    derivation_rank(asset.derivation),
                );
                if found.len() >= max && !found.contains_key(&key) {
                    truncated = true;
                } else {
                    found.insert(key, asset.derivation);
                }
            }
            Ok::<(), LibraryError>(())
        })?;
        Ok(MediaCredits {
            credits: found
                .into_iter()
                .map(
                    |((source_url, creator, license, _), derivation)| MediaCredit {
                        source_url,
                        creator,
                        license,
                        derivation,
                    },
                )
                .collect(),
            truncated,
        })
    }

    /// The page a title (or redirect) leads to.
    pub fn lookup_title(
        &self,
        project: &str,
        title: &str,
    ) -> Result<Option<ArticleKey>, LibraryError> {
        if !valid_navigation_title(title) {
            return Ok(None);
        }
        let key = wikipedia_title_key(title);
        let page: Option<i64> = self
            .reader()?
            .query_row(
                "SELECT t.page_id FROM titles t JOIN packs p ON p.id=t.pack
                 WHERE t.project=?1 AND t.normalized=?2 AND p.state='ready'
                 ORDER BY p.version DESC, p.digest ASC LIMIT 1",
                params![project, key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(page.map(|page| ArticleKey {
            project: project.to_owned(),
            page_id: page as u64,
        }))
    }

    /// An image by SHA-256: its media type and bytes, re-hashed.
    /// Of `images` (lowercase hex SHA-256s an article of article pack
    /// `pack` uses), those that cannot be shown, each with the volume that
    /// should hold it. Reads only the index, never image bytes. A digest
    /// that is not SHA-256 is skipped: it never named a pack image.
    pub fn missing_images(
        &self,
        pack: &str,
        images: &[String],
    ) -> Result<Vec<MissingImage>, LibraryError> {
        let conn = self.reader()?;
        let volumes: Vec<String> = conn
            .query_row(
                "SELECT image_volumes FROM packs WHERE digest=?1",
                params![pack],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|joined| {
                joined
                    .split('\n')
                    .filter(|lineage| !lineage.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let mut shown = conn.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM images i JOIN packs p ON p.id=i.pack
                            WHERE i.sha256=?1 AND p.state='ready')
                 OR EXISTS(SELECT 1 FROM saved_objects
                            WHERE sha256=?1 AND mime IS NOT NULL)",
        )?;
        let mut mapped = conn.prepare_cached(
            "SELECT volume FROM image_volume_of
             WHERE pack=(SELECT id FROM packs WHERE digest=?1) AND sha256=?2",
        )?;
        let mut missing = Vec::new();
        let mut seen = BTreeSet::new();
        for sha in images {
            let Some(raw) = decode_sha(sha) else {
                continue;
            };
            if !seen.insert(raw) || shown.query_row(params![raw.to_vec()], |row| row.get(0))? {
                continue;
            }
            let index: Option<i64> = mapped
                .query_row(params![pack, raw.to_vec()], |row| row.get(0))
                .optional()?;
            let volume = match (index, volumes.as_slice()) {
                (Some(index), _) => usize::try_from(index)
                    .ok()
                    .and_then(|index| volumes.get(index))
                    .cloned(),
                (None, [only]) => Some(only.clone()),
                (None, _) => None,
            };
            missing.push(MissingImage {
                sha256: sha.to_ascii_lowercase(),
                volume,
            });
        }
        Ok(missing)
    }

    pub fn image(&self, sha256: &str) -> Result<Option<(String, Vec<u8>)>, LibraryError> {
        let Some(raw) = decode_sha(sha256) else {
            return Ok(None);
        };
        // Held until the volume has been read, so it is not deleted between.
        let conn = self.reader()?;
        let found: Option<(String, String, i64, i64)> = conn
            .query_row(
                "SELECT p.digest, i.mime, i.offset, i.bytes FROM images i
                 CROSS JOIN packs p ON p.id=i.pack
                 WHERE i.sha256=?1 AND p.state='ready' ORDER BY p.digest LIMIT 1",
                params![raw.to_vec()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;
        let Some((pack, mime, offset, bytes)) = found else {
            // Not in a volume: an image a save owns (REM-008).
            drop(conn);
            return self.saved_image(&raw);
        };
        let held = read_range(
            &self.pack_path(PackKind::Images, &pack),
            offset as u64,
            bytes as u64,
        )
        .and_then(|bytes| {
            if Sha256::digest(&bytes).as_slice() == raw {
                Ok(bytes)
            } else {
                Err(LibraryError::Corrupt(format!("image {sha256}")))
            }
        });
        drop(conn);
        match held {
            Ok(bytes) => Ok(Some((mime, bytes))),
            // The volume's file was lost or damaged; a save may own a copy.
            Err(error) => match self.saved_image(&raw)? {
                Some(found) => Ok(Some(found)),
                None => Err(error),
            },
        }
    }

    /// Search the whole library: one index, one set of word statistics.
    /// Hits are the winning copies, best first.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
        terms: TermMatch,
    ) -> Result<Vec<(SearchHit, f64)>, LibraryError> {
        if let SearchHealth::NeedsRebuild(problem) = *lock(&self.search_health) {
            return Err(LibraryError::SearchNeedsRebuild(problem));
        }
        if limit == 0 {
            return Ok(Vec::new());
        }
        let Some(expression) = query_expression_matching(query, terms) else {
            return Ok(Vec::new());
        };
        self.ranked(&expression, limit)
    }

    /// The search both apps run (REM-017.3; owner decision 1 of
    /// 2026-12-18). Ranking every match is linear in how many articles
    /// match, so a common word over a large library is slow. This bounds it:
    ///
    /// 1. With [`TermMatch::All`], titles first: the article the query
    ///    names ([`TitleMatch`]), then the other titles holding every word,
    ///    ordered by the article's length and redirect names, what its title
    ///    is to the query and how many words it has (REM-022.2; see
    ///    `library/title_search.rs`). When they fill `limit`, the body is
    ///    not searched. Otherwise the body search follows: requiring every
    ///    word already limits it to the articles holding the rarest. A
    ///    shorter result is the start of a longer one.
    /// 2. With [`TermMatch::Any`], words far more common than the query's
    ///    rarest matching word ([`COMMON_TERM_DOCS`], [`COMMON_TERM_RATIO`])
    ///    are left out: one such word would widen the search to most of the
    ///    library. Counting stops early, so it costs far less than ranking.
    ///    A word is left out only when its count proves it common, so at
    ///    worst this is [`Self::search`].
    ///
    /// Body hits already found by title are not repeated. The order of the
    /// hits is the result; the number with each is bm25's for a body hit and
    /// its place in the list for a title hit, and the two do not compare.
    pub fn search_bounded(
        &self,
        query: &str,
        limit: usize,
        terms: TermMatch,
    ) -> Result<Vec<(SearchHit, f64)>, LibraryError> {
        Ok(self.bounded(query, limit, terms, &[])?.0)
    }

    /// [`Self::search_bounded`] with `saved` articles ranked among the title
    /// matches, and whether the packs matched anything.
    fn bounded(
        &self,
        query: &str,
        limit: usize,
        terms: TermMatch,
        saved: &[&SavedArticle],
    ) -> Result<(Vec<(SearchHit, f64)>, bool), LibraryError> {
        if let SearchHealth::NeedsRebuild(problem) = *lock(&self.search_health) {
            return Err(LibraryError::SearchNeedsRebuild(problem));
        }
        if limit == 0 {
            return Ok((Vec::new(), false));
        }
        let Some(phrases) = query_phrases(query) else {
            return Ok((Vec::new(), false));
        };
        let query_words = phrases.iter().map(Vec::len).sum();
        let phrases = self.without_ubiquitous_terms(phrases, terms)?;
        let mut hits = Vec::new();
        let mut from_packs = false;
        let body = match terms {
            TermMatch::All => {
                let (titles, matched) =
                    self.title_hits(query, query_words, &phrases, limit.min(100), saved)?;
                from_packs = matched;
                hits = titles
                    .into_iter()
                    .zip(0u32..)
                    .map(|(hit, place)| (hit, f64::from(place)))
                    .collect();
                if hits.len() >= limit {
                    return Ok((hits, from_packs));
                }
                phrases
            }
            TermMatch::Any => self.without_common_terms(phrases)?,
        };
        for hit in self.ranked(&join_phrases(&body, terms), limit)? {
            from_packs = true;
            if hits.len() >= limit {
                break;
            }
            if !hits.iter().any(|(found, _)| found.key == hit.0.key) {
                hits.push(hit);
            }
        }
        Ok((hits, from_packs))
    }

    /// `phrases` without those found in nearly every article
    /// ([`UBIQUITOUS_SHARE`]), judged from a sample of rowid windows so a
    /// word's whole index entry is never read. Every phrase is kept when all
    /// are that common, when the sample is too small, and, for
    /// [`TermMatch::Any`], when the rest match nothing.
    fn without_ubiquitous_terms(
        &self,
        phrases: Vec<Vec<String>>,
        terms: TermMatch,
    ) -> Result<Vec<Vec<String>>, LibraryError> {
        if phrases.len() < 2 {
            return Ok(phrases);
        }
        let conn = self.reader()?;
        let (low, high): (Option<i64>, Option<i64>) = conn.query_row(
            "SELECT min(id), max(id) FROM article_fts_docsize",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let (Some(low), Some(high)) = (low, high) else {
            return Ok(phrases);
        };
        let width = UBIQUITOUS_WINDOW_ROWIDS.min(high - low + 1);
        let windows: Vec<(i64, i64)> = (0..UBIQUITOUS_WINDOWS)
            .map(|i| {
                let start = low + (high - low + 1 - width) * i / (UBIQUITOUS_WINDOWS - 1);
                (start, start + width - 1)
            })
            .collect();
        let mut rows_in =
            conn.prepare("SELECT count(*) FROM article_fts_docsize WHERE id BETWEEN ?1 AND ?2")?;
        let mut sampled = 0i64;
        for &(start, end) in &windows {
            sampled += rows_in.query_row(params![start, end], |row| row.get::<_, i64>(0))?;
        }
        if sampled < UBIQUITOUS_MIN_SAMPLE {
            return Ok(phrases);
        }
        let mut matches_in = conn.prepare(
            "SELECT count(*) FROM article_fts
             WHERE article_fts MATCH ?1 AND rowid BETWEEN ?2 AND ?3",
        )?;
        let (share, of) = UBIQUITOUS_SHARE;
        let mut kept = Vec::with_capacity(phrases.len());
        let mut left_out = Vec::new();
        for words in phrases {
            let expression = join_phrases(&[words.clone()], TermMatch::All);
            let mut found = 0i64;
            for &(start, end) in &windows {
                found += matches_in
                    .query_row(params![expression, start, end], |row| row.get::<_, i64>(0))?;
            }
            if found * of >= sampled * share {
                left_out.push(words);
            } else {
                kept.push(words);
            }
        }
        if kept.is_empty() || left_out.is_empty() {
            kept.extend(left_out);
            return Ok(kept);
        }
        if terms == TermMatch::Any {
            let rest = join_phrases(&kept, TermMatch::Any);
            let any: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM article_fts WHERE article_fts MATCH ?1)",
                params![rest],
                |row| row.get(0),
            )?;
            if !any {
                kept.extend(left_out);
            }
        }
        Ok(kept)
    }

    /// `phrases` without those matching more than [`COMMON_TERM_DOCS`]
    /// articles and more than [`COMMON_TERM_RATIO`] times as many as the
    /// rarest phrase that matches any. Counts stop at the threshold, so a
    /// common word is never counted in full.
    fn without_common_terms(
        &self,
        phrases: Vec<Vec<String>>,
    ) -> Result<Vec<Vec<String>>, LibraryError> {
        if phrases.len() < 2 {
            return Ok(phrases);
        }
        let conn = self.reader()?;
        let mut stmt = conn.prepare(
            "SELECT count(*) FROM
               (SELECT 1 FROM article_fts WHERE article_fts MATCH ?1 LIMIT ?2)",
        )?;
        let mut count = |words: &[String], cap: i64| -> Result<i64, LibraryError> {
            let expression = join_phrases(&[words.to_vec()], TermMatch::All);
            Ok(stmt.query_row(params![expression, cap], |row| row.get(0))?)
        };
        let first_cap = COMMON_TERM_DOCS + 1;
        let mut counts = Vec::with_capacity(phrases.len());
        for words in &phrases {
            counts.push(count(words, first_cap)?);
        }
        // The rarest phrase that matches anything, if any count is exact.
        let Some(rarest) = counts
            .iter()
            .copied()
            .filter(|&docs| docs > 0 && docs < first_cap)
            .min()
        else {
            return Ok(phrases);
        };
        let threshold = COMMON_TERM_DOCS.max(rarest.saturating_mul(COMMON_TERM_RATIO));
        let mut kept = Vec::with_capacity(phrases.len());
        for (words, docs) in phrases.into_iter().zip(counts) {
            let common = docs >= first_cap && count(&words, threshold + 1)? > threshold;
            if !common {
                kept.push(words);
            }
        }
        Ok(kept)
    }

    /// Ranked matches of an FTS5 `expression` among ready packs.
    fn ranked(
        &self,
        expression: &str,
        limit: usize,
    ) -> Result<Vec<(SearchHit, f64)>, LibraryError> {
        let conn = self.reader()?;
        let mut stmt = conn.prepare(RANKED_SQL)?;
        let rows = stmt.query_map(params![expression, limit.min(100) as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
            ))
        })?;
        let mut hits = Vec::new();
        for row in rows {
            let (project, page, revision, title, rank) = row?;
            hits.push((
                SearchHit {
                    key: ArticleKey {
                        project,
                        page_id: page as u64,
                    },
                    revision_id: revision as u64,
                    title,
                },
                rank,
            ));
        }
        Ok(hits)
    }

    /// Whether search covers the library, as decided when it opened or was
    /// last checked or rebuilt.
    pub fn search_health(&self) -> SearchHealth {
        *lock(&self.search_health)
    }

    /// Check the search index again: its table and format, and that every
    /// readable article has exactly one entry. `deep` also runs SQLite's
    /// integrity check of the index and checks every entry exists, reading
    /// the whole index. The result is what [`Self::search_health`] reports.
    pub fn check_search(&self, deep: bool) -> SearchHealth {
        let _writer = lock(&self.writer);
        let health = self.check_search_unlocked(deep);
        *lock(&self.search_health) = health;
        health
    }

    fn check_search_unlocked(&self, deep: bool) -> SearchHealth {
        let conn = lock(&self.conn);
        match search_health_of(&conn, deep, self.split) {
            Ok(health) => health,
            Err(_) => SearchHealth::NeedsRebuild(SearchProblem::Corrupt),
        }
    }

    /// Rebuild the search index from the installed packs, with no network
    /// (REM-006). Each article's winning readable copy (ready packs only, by
    /// revision, then version) is read back from its pack, its frame checked
    /// against its recorded digest, and indexed with its title and redirects
    /// exactly as an install indexes it. The new index is built beside the
    /// old one and replaces it in one transaction: stopped (`cancelled`), a
    /// crash or a failure leaves the old one as it was. A pack whose stored
    /// article cannot be read is recorded as damaged (and reported); the
    /// next copy of its articles is indexed instead. `progress` gets
    /// (articles done, articles in all).
    pub fn rebuild_search(
        &self,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<SearchRebuild, LibraryError> {
        let _writer = lock(&self.writer);
        let mut damaged_packs = Vec::new();
        let articles = loop {
            match self.build_search_once(cancelled, progress) {
                Ok(Ok(articles)) => break articles,
                Ok(Err(damaged)) => {
                    // Record them and start again: their other articles
                    // must not stay indexed from a pack that is not read.
                    let mut conn = lock(&self.conn);
                    let tx = conn.transaction()?;
                    for digest in &damaged {
                        tx.execute(
                            "UPDATE packs SET state='damaged' WHERE digest=?1 AND state='ready'",
                            params![digest],
                        )?;
                    }
                    commit(tx)?;
                    damaged_packs.extend(damaged);
                }
                Err(error) => {
                    let _ = lock(&self.conn).execute_batch(
                        "DROP TABLE IF EXISTS article_fts_rebuild;
                         DROP TABLE IF EXISTS search_rebuild;",
                    );
                    return Err(error);
                }
            }
        };
        let health = self.check_search_unlocked(false);
        *lock(&self.search_health) = health;
        if let SearchHealth::NeedsRebuild(problem) = health {
            return Err(LibraryError::SearchNeedsRebuild(problem));
        }
        Ok(SearchRebuild {
            articles,
            damaged_packs,
        })
    }

    /// One pass of [`Self::rebuild_search`]: the index published, or the
    /// packs found damaged (nothing published).
    fn build_search_once(
        &self,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(u64, u64),
    ) -> Result<Result<u64, Vec<String>>, LibraryError> {
        let total: i64 = {
            let conn = lock(&self.conn);
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS article_fts_rebuild;
                 DROP TABLE IF EXISTS search_rebuild;
                 {};
                 CREATE TABLE search_rebuild (
                   project TEXT NOT NULL,
                   page_id INTEGER NOT NULL,
                   pack INTEGER NOT NULL,
                   fts_rowid INTEGER NOT NULL,
                   PRIMARY KEY (project, page_id)
                 );",
                fts_definition(if self.split {
                    "idx.article_fts_rebuild"
                } else {
                    "article_fts_rebuild"
                })
            ))?;
            conn.query_row(READABLE_PAGES_COUNT, [], |row| row.get(0))?
        };
        let total = total as u64;
        let mut done = 0u64;
        let mut damaged: Vec<String> = Vec::new();
        let mut after = (String::new(), i64::MIN);
        progress(0, total);
        loop {
            if cancelled() {
                return Err(LibraryError::Cancelled);
            }
            let mut conn = lock(&self.conn);
            let tx = conn.transaction()?;
            let pages: Vec<(String, i64)> = {
                let mut stmt = tx.prepare(
                    "SELECT DISTINCT a.project, a.page_id FROM articles a
                     JOIN packs p ON p.id=a.pack
                     WHERE p.state='ready' AND (a.project, a.page_id) > (?1, ?2)
                     ORDER BY a.project, a.page_id LIMIT ?3",
                )?;
                let rows = stmt
                    .query_map(params![after.0, after.1, ARTICLE_BATCH as i64], |row| {
                        Ok((row.get(0)?, row.get(1)?))
                    })?;
                rows.collect::<Result<_, _>>()?
            };
            let Some(last) = pages.last().cloned() else {
                break;
            };
            for (project, page) in &pages {
                let copies: Vec<String> = {
                    let mut stmt = tx.prepare(
                        "SELECT p.digest FROM articles a JOIN packs p ON p.id=a.pack
                         WHERE a.project=?1 AND a.page_id=?2 AND p.state='ready'
                         ORDER BY a.revision_id DESC, p.version DESC, p.digest ASC",
                    )?;
                    let rows = stmt.query_map(params![project, page], |row| row.get(0))?;
                    rows.collect::<Result<_, _>>()?
                };
                for pack in copies {
                    let row = read_article_copy(&tx, &self.root, project, *page, &pack).and_then(
                        |article| {
                            let redirects = redirect_titles(&tx, project, *page, &pack, &article)?;
                            let refs: Vec<&str> = redirects.iter().map(String::as_str).collect();
                            search_row(&article, &refs)
                        },
                    );
                    match row {
                        Ok((title, body)) => {
                            tx.execute(
                                "INSERT INTO article_fts_rebuild (title, body) VALUES (?1, ?2)",
                                params![title, body],
                            )?;
                            let rowid = tx.last_insert_rowid();
                            tx.execute(
                                "INSERT INTO search_rebuild (project, page_id, pack, fts_rowid)
                                 VALUES (?1, ?2, (SELECT id FROM packs WHERE digest=?3), ?4)",
                                params![project, page, pack, rowid],
                            )?;
                            break;
                        }
                        Err(LibraryError::Sql(error)) => return Err(LibraryError::Sql(error)),
                        // The stored copy cannot be read: its pack is
                        // damaged. Try the next copy.
                        Err(_) => {
                            if !damaged.contains(&pack) {
                                damaged.push(pack);
                            }
                        }
                    }
                }
            }
            commit(tx)?;
            drop(conn);
            self.bound_log();
            done += pages.len() as u64;
            progress(done.min(total), total);
            after = last;
        }
        if !damaged.is_empty() {
            return Ok(Err(damaged));
        }
        if cancelled() {
            return Err(LibraryError::Cancelled);
        }
        let mut conn = lock(&self.conn);
        let tx = conn.transaction()?;
        tx.execute_batch(
            "UPDATE articles SET fts_rowid=NULL WHERE fts_rowid IS NOT NULL;
             UPDATE articles SET fts_rowid=(
                 SELECT r.fts_rowid FROM search_rebuild r
                 WHERE r.project=articles.project AND r.page_id=articles.page_id
                   AND r.pack=articles.pack)
               WHERE EXISTS (
                 SELECT 1 FROM search_rebuild r
                 WHERE r.project=articles.project AND r.page_id=articles.page_id
                   AND r.pack=articles.pack);
             DROP TABLE IF EXISTS article_fts;
             ALTER TABLE article_fts_rebuild RENAME TO article_fts;
             DROP TABLE search_rebuild;",
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO search_meta (key, value) VALUES ('format', ?1)",
            params![SEARCH_FORMAT],
        )?;
        commit(tx)?;
        Ok(Ok(done))
    }

    /// Check every installed pack's file again (a full read): its header
    /// is still the pack recorded and verifies under the current keyring
    /// (an official pack's signature, a custom pack's absence of one), and
    /// every object matches its manifest. For a library that may have been
    /// damaged or whose keys changed. A pack that fails is recorded as
    /// damaged (or untrusted, or missing) and no longer read; one that
    /// passes is ready again.
    pub fn verify_files(&self) -> Result<Vec<FileCheck>, LibraryError> {
        // It records what it finds, so no install or removal runs meanwhile.
        let _writer = lock(&self.writer);
        let mut results = Vec::new();
        for pack in self.packs()? {
            let path = self.pack_path(pack.kind, &pack.digest);
            let outcome = (|| {
                let mut file = io::BufReader::new(File::open(&path)?);
                let header = read_header(&mut file, u64::MAX)?;
                if header.digest_hex() != pack.digest {
                    return Err(LibraryError::Corrupt(pack.pack_id.clone()));
                }
                match verify(&header, &self.keyring).map_err(LibraryError::Signature)? {
                    Trust::Official { publisher, .. }
                        if pack.publisher.as_deref() == Some(publisher) => {}
                    Trust::Custom if pack.publisher.is_none() => {}
                    _ => return Err(LibraryError::Signature(SignatureError::PublisherMismatch)),
                }
                read_objects(&mut file, &header, |_, _, _| Ok(()))?;
                Ok(())
            })();
            // Record what the check found (REM-005): a pack that failed is
            // not read until it is restored; one that passes again is.
            let now = match &outcome {
                Ok(()) => "ready",
                Err(LibraryError::Signature(_)) => "untrusted",
                Err(LibraryError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                    "missing"
                }
                Err(_) => "damaged",
            };
            let was = match pack.state {
                PackState::Ready => "ready",
                PackState::Missing => "missing",
                PackState::Untrusted => "untrusted",
                PackState::Damaged => "damaged",
            };
            if now != was {
                self.set_state(&pack.digest, now, pack.key_id.as_deref(), &[])?;
            }
            results.push((pack.digest, outcome));
        }
        Ok(results)
    }
}

fn decode_sha(sha256: &str) -> Option<[u8; 32]> {
    let lowercase_hex = sha256.len() == 64
        && sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !lowercase_hex {
        return None;
    }
    let mut raw = [0u8; 32];
    for (i, byte) in raw.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&sha256[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(raw)
}

fn read_range(path: &Path, offset: u64, bytes: u64) -> Result<Vec<u8>, LibraryError> {
    if bytes > MAX_FRAME_BYTES.max(MAX_PACK_IMAGE_BYTES) {
        return Err(LibraryError::Corrupt("oversized object".into()));
    }
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    if offset.checked_add(bytes).is_none_or(|end| end > length) {
        return Err(LibraryError::Corrupt(format!(
            "{} is truncated",
            path.display()
        )));
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0; bytes as usize];
    file.read_exact(&mut buffer)?;
    Ok(buffer)
}

/// Read and check one stored copy of an article.
fn read_article_copy(
    conn: &Connection,
    root: &Path,
    project: &str,
    page: i64,
    pack: &str,
) -> Result<Article, LibraryError> {
    let (offset, bytes, sha): (i64, i64, Vec<u8>) = conn.query_row(
        "SELECT frame_offset, frame_bytes, frame_sha256 FROM articles
         WHERE project=?1 AND page_id=?2 AND pack=(SELECT id FROM packs WHERE digest=?3)",
        params![project, page, pack],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let path = root.join(PACKS_DIR).join(format!("{pack}.wpack"));
    let frame = read_range(&path, offset as u64, bytes as u64)?;
    if Sha256::digest(&frame).as_slice() != sha.as_slice() {
        return Err(LibraryError::Corrupt(format!("article {page}")));
    }
    match decode_record_at(&frame, 0)?.record {
        PageRecord::Article(article) if article.key.page_id == page as u64 => Ok(*article),
        _ => Err(LibraryError::Corrupt(format!("article {page}"))),
    }
}

/// How many distinct articles ready packs hold: each needs one search entry.
const READABLE_PAGES_COUNT: &str = "SELECT count(*) FROM (
       SELECT DISTINCT a.project, a.page_id FROM articles a
       JOIN packs p ON p.id=a.pack WHERE p.state='ready')";

/// [`Library::check_search`] on an open connection; an SQLite error is
/// the caller's to treat as a damaged index.
///
/// A `split` index (REM-021.5) has its own flag for a counted-complete
/// index and leaves the ordinary one clear, so an open without the split
/// counts again.
fn search_health_of(
    conn: &Connection,
    deep: bool,
    split: bool,
) -> Result<SearchHealth, LibraryError> {
    let health = counted_search_health(conn, deep, split)?;
    // REM-017: the flag says what the last check found; a deep check that
    // finds damage the counts missed clears it.
    conn.execute(
        "INSERT OR REPLACE INTO search_meta (key, value) VALUES (?1, ?2)",
        params![
            verified_key(split),
            i64::from(health == SearchHealth::Ready)
        ],
    )?;
    if split {
        conn.execute(
            "UPDATE search_meta SET value=0 WHERE key='verified' AND value<>0",
            [],
        )?;
    }
    Ok(health)
}

/// Where `search_meta` records that coverage was counted and found complete.
fn verified_key(split: bool) -> &'static str {
    if split {
        "split_verified"
    } else {
        "verified"
    }
}

fn counted_search_health(
    conn: &Connection,
    deep: bool,
    split: bool,
) -> Result<SearchHealth, LibraryError> {
    use SearchProblem as P;
    let squash = |sql: &str| -> String {
        sql.split_whitespace()
            .collect::<String>()
            .replace("IFNOTEXISTS", "")
            .replace('"', "")
    };
    let sql: Option<String> = conn
        .query_row(
            if split {
                "SELECT sql FROM idx.sqlite_master WHERE name='article_fts'"
            } else {
                "SELECT sql FROM sqlite_master WHERE name='article_fts'"
            },
            [],
            |row| row.get(0),
        )
        .optional()?;
    let Some(sql) = sql else {
        return Ok(SearchHealth::NeedsRebuild(P::Missing));
    };
    if squash(&sql) != squash(&fts_definition("article_fts")) {
        return Ok(SearchHealth::NeedsRebuild(P::Incompatible));
    }
    let meta = |key: &str| -> Result<Option<i64>, LibraryError> {
        Ok(conn
            .query_row(
                "SELECT value FROM search_meta WHERE key=?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    };
    // REM-017: counted complete, and nothing changed since.
    if !deep && meta(verified_key(split))? == Some(1) && meta("format")? == Some(SEARCH_FORMAT) {
        return Ok(SearchHealth::Ready);
    }
    let expected: i64 = conn.query_row(READABLE_PAGES_COUNT, [], |row| row.get(0))?;
    let indexed_ready: i64 = conn.query_row(
        "SELECT count(*) FROM articles a JOIN packs p ON p.id=a.pack
         WHERE p.state='ready' AND a.fts_rowid IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    let indexed: i64 = conn.query_row(
        "SELECT count(*) FROM articles WHERE fts_rowid IS NOT NULL",
        [],
        |row| row.get(0),
    )?;
    let entries: i64 = conn.query_row("SELECT count(*) FROM article_fts", [], |row| row.get(0))?;
    let format: Option<i64> = conn
        .query_row(
            "SELECT value FROM search_meta WHERE key='format'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if expected > 0 && entries == 0 {
        return Ok(SearchHealth::NeedsRebuild(P::Missing));
    }
    if indexed_ready != expected || indexed != indexed_ready || entries != indexed {
        return Ok(SearchHealth::NeedsRebuild(P::Incomplete));
    }
    match format {
        Some(SEARCH_FORMAT) => {}
        Some(_) => return Ok(SearchHealth::NeedsRebuild(P::Stale)),
        // A library made before the format was recorded, complete under
        // this format's search rows (they have not changed since): adopt it.
        None => {
            conn.execute(
                "INSERT OR REPLACE INTO search_meta (key, value) VALUES ('format', ?1)",
                params![SEARCH_FORMAT],
            )?;
        }
    }
    if deep {
        if conn
            .execute(
                "INSERT INTO article_fts(article_fts) VALUES('integrity-check')",
                [],
            )
            .is_err()
        {
            return Ok(SearchHealth::NeedsRebuild(P::Corrupt));
        }
        let present: i64 = conn.query_row(
            "SELECT count(*) FROM articles a JOIN article_fts f ON f.rowid=a.fts_rowid",
            [],
            |row| row.get(0),
        )?;
        if present != indexed {
            return Ok(SearchHealth::NeedsRebuild(P::Incomplete));
        }
    }
    Ok(SearchHealth::Ready)
}

/// The search entries `sql` names, for the pack with `digest`.
fn entry_rowids(conn: &Connection, sql: &str, digest: &str) -> Result<Vec<i64>, LibraryError> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![digest], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A search entry to be written, for one pack's copy of a page.
struct Entry {
    project: String,
    page: i64,
    pack: String,
    title: String,
    body: String,
}

/// Write `entries` to the search index and record each one's row on its
/// article.
///
/// Every index insert comes before any other statement: SQLite opens a
/// savepoint for a statement that could fail part way, FTS5 writes its
/// pending terms out as a segment at each savepoint, and so a statement
/// between two inserts made a segment of every article (R-021).
fn add_entries(conn: &Connection, entries: Vec<Entry>) -> Result<(), LibraryError> {
    let mut rows = Vec::with_capacity(entries.len());
    let mut insert = conn.prepare("INSERT INTO article_fts (title, body) VALUES (?1, ?2)")?;
    for entry in entries {
        insert.execute(params![entry.title, entry.body])?;
        rows.push((
            conn.last_insert_rowid(),
            entry.project,
            entry.page,
            entry.pack,
        ));
    }
    let mut record = conn.prepare(
        "UPDATE articles SET fts_rowid=?1
             WHERE project=?2 AND page_id=?3 AND pack=(SELECT id FROM packs WHERE digest=?4)",
    )?;
    for (row, project, page, pack) in rows {
        record.execute(params![row, project, page, pack])?;
    }
    Ok(())
}

/// The copy of a page searched before the one being staged.
struct Current {
    revision: i64,
    version: i64,
    pack: String,
    frame_sha256: Vec<u8>,
    searched: bool,
}

/// A staged article whose search entry is the one `holder`'s copy has.
struct Unchanged {
    page: i64,
    holder: String,
}

/// Whether `pack` records exactly `names` (in order, as a record table holds
/// them) as the titles of a page.
fn same_titles(
    conn: &Connection,
    project: &str,
    page: i64,
    pack: &str,
    names: &[&str],
) -> Result<bool, LibraryError> {
    let mut stmt = conn.prepare_cached(REDIRECT_TITLES_SQL)?;
    let held = stmt
        .query_map(params![project, page, pack], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(held.iter().map(String::as_str).eq(names.iter().copied()))
}

/// Move each unchanged article's search entry from the copy that held it to
/// the copy of `digest`. The entry, and so what bm25 ranks with, is untouched.
/// The writer lock, held since the articles were compared, keeps the holder's
/// entry where it was.
fn take_over_entries(
    conn: &Connection,
    digest: &str,
    project: &str,
    unchanged: &[Unchanged],
) -> Result<(), LibraryError> {
    let mut held = conn.prepare(
        "SELECT fts_rowid FROM articles
         WHERE project=?1 AND page_id=?2 AND pack=(SELECT id FROM packs WHERE digest=?3)",
    )?;
    // `fts_rowid` is unique: the holder lets go first.
    let mut set = conn.prepare(
        "UPDATE articles SET fts_rowid=?1
         WHERE project=?2 AND page_id=?3 AND pack=(SELECT id FROM packs WHERE digest=?4)",
    )?;
    for Unchanged { page, holder } in unchanged {
        let entry: i64 = held.query_row(params![project, page, holder], |row| row.get(0))?;
        set.execute(params![None::<i64>, project, page, holder])?;
        set.execute(params![entry, project, page, digest])?;
    }
    Ok(())
}

/// Settle which copy of each page is searched ([`settle_winner`]).
fn settle_winners(
    conn: &Connection,
    root: &Path,
    pages: &[(String, i64)],
) -> Result<(), LibraryError> {
    for batch in pages.chunks(ARTICLE_BATCH) {
        let mut entries = Vec::new();
        let mut beaten = Vec::new();
        for (project, page) in batch {
            entries.extend(settle_winner(conn, root, project, *page, &mut beaten)?);
        }
        // Before the inserts, which may take a deleted entry's rowid.
        ranking_totals::delete_entries(conn, &beaten)?;
        add_entries(conn, entries)?;
    }
    Ok(())
}

/// Make the search index hold exactly the winning copy of a page among
/// ready and missing packs: the winner, if its pack is ready, has the only
/// search entry. Staging copies are left alone. Other copies' entries are
/// added to `beaten`, to be deleted; the winner's, if it has none, is
/// returned for [`add_entries`].
fn settle_winner(
    conn: &Connection,
    root: &Path,
    project: &str,
    page: i64,
    beaten: &mut Vec<i64>,
) -> Result<Option<Entry>, LibraryError> {
    let copies: Vec<(String, Option<i64>, bool)> = {
        let mut stmt = conn.prepare(
            "SELECT p.digest, a.fts_rowid, p.state='ready' FROM articles a
             JOIN packs p ON p.id=a.pack
             WHERE a.project=?1 AND a.page_id=?2 AND p.state<>'staging'
             ORDER BY p.state='ready' DESC, a.revision_id DESC, p.version DESC, p.digest ASC",
        )?;
        let rows = stmt.query_map(params![project, page], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let winner = copies.first().filter(|(_, _, ready)| *ready).cloned();
    for (pack, row, _) in copies.iter().skip(usize::from(winner.is_some())) {
        if let Some(row) = row {
            beaten.push(*row);
            conn.execute(
                "UPDATE articles SET fts_rowid=NULL
                 WHERE project=?1 AND page_id=?2 AND pack=(SELECT id FROM packs WHERE digest=?3)",
                params![project, page, pack],
            )?;
        }
    }
    let Some((winner, None, _)) = winner else {
        return Ok(None);
    };
    let article = read_article_copy(conn, root, project, page, &winner)?;
    let redirects = redirect_titles(conn, project, page, &winner, &article)?;
    let refs: Vec<&str> = redirects.iter().map(String::as_str).collect();
    let (title, body) = search_row(&article, &refs)?;
    Ok(Some(Entry {
        project: project.to_owned(),
        page,
        pack: winner,
        title,
        body,
    }))
}

/// One pack's titles of one page. `+project` keeps SQLite on the pack's
/// index: the table's own order begins with the project and would be walked
/// whole.
const REDIRECT_TITLES_SQL: &str = "SELECT normalized FROM titles
     WHERE +project=?1 AND page_id=?2 AND pack=(SELECT id FROM packs WHERE digest=?3)
     ORDER BY normalized";

/// The redirect titles a pack records for a page: its titles other than the
/// article's own title and aliases.
fn redirect_titles(
    conn: &Connection,
    project: &str,
    page: i64,
    pack: &str,
    article: &Article,
) -> Result<Vec<String>, LibraryError> {
    let mut known: BTreeSet<String> = BTreeSet::new();
    known.insert(wikipedia_title_key(&article.title));
    for alias in &article.aliases {
        known.insert(wikipedia_title_key(alias));
    }
    let mut stmt = conn.prepare(REDIRECT_TITLES_SQL)?;
    let rows = stmt.query_map(params![project, page, pack], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for row in rows {
        let name = row?;
        if !known.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

/// The FTS row of an article: its title, and its text followed by the
/// redirect titles that lead to it.
fn search_row(article: &Article, redirects: &[&str]) -> Result<(String, String), LibraryError> {
    let mut body = canonical_search_text(article)?;
    for name in redirects {
        body.push(' ');
        body.push_str(&segment_text(name));
    }
    if body.len() > MAX_SEARCH_TEXT_BYTES {
        return Err(LibraryError::Search(SearchError::TooMuchText(
            article.key.clone(),
        )));
    }
    Ok((segment_text(&article.title).into_owned(), body))
}

#[cfg(test)]
mod tests;

mod ranking_totals;
mod saved_search;
mod title_search;
pub use title_search::{title_match, TitleMatch};
mod saved;
pub use saved::{SavedMigration, SAVED_OBJECTS_DIR};
mod schema;
use schema::SCHEMA_VERSION;
mod search_merge;

mod connections;
use connections::{Owner, Readers};
mod search_split;
pub use search_merge::{SearchMerge, MERGE_STEP_PAGES};
mod search_warm;
pub use search_warm::SearchWarm;
