//! Convert v1 series packs into `FWPACK02` article packs and image volumes
//! (ADR 0012), without going back to Wikimedia.
//!
//! The v1 packs already hold every article frame and image byte, each
//! checked by its SHA-256 as it is read. For each subject:
//!
//! - **Article packs.** Articles are placed by a hash of their page ID into
//!   `ceil(articles / articles_per_pack)` buckets. The bucket count is kept
//!   in the registry, so a later build puts every page back in the same
//!   pack. Frames are copied unchanged. Each pack's record table lists its
//!   articles and every title (own title, aliases, redirects) that leads to
//!   one of them; a redirect goes with its target.
//! - **Image volumes.** An image already published in a volume (by this run
//!   or an earlier one, per the registry) is not shipped again. New images
//!   go into this subject's volumes, sorted by SHA-256, at most
//!   `max_volume_bytes` each. An article pack names the volume lineages its
//!   images are in.
//!
//! Output is deterministic: the same inputs and registry give the same
//! bytes. Packs are signed as official when a key is given.
//!
//! **Versioning (REM-007).** The registry also records, per subject, the
//! manifest version its last published packs carry and a hash of the content
//! they hold. A conversion whose content matches that hash reuses the
//! version, so an unchanged retry neither consumes a version nor changes the
//! artifact digest. Changed content publishes one version above what the
//! registry last published, so the installer accepts it as an update to the
//! same family instead of stranding it at a conflicting version. Point
//! [`ConvertOptions::registry_dir`] at a directory that survives the output
//! to carry those records across generations.
//!
//! **Recoverable publication (REM-007.3).** Each pack lands through a
//! partial file and a rename, and the registry is saved as each volume
//! publishes, so an interrupted run never leaves the registry naming a
//! volume the output does not hold. Re-running the same conversion into the
//! same directory resumes it: a pack the earlier run already published is
//! verified byte-for-byte against what this run would publish and kept,
//! while any existing pack that differs is refused rather than overwritten.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use wiki_model::PageRecord;
use wiki_pack_format::container::{visit_objects, ContainerError as V1Error};
use wiki_pack_format::manifest::{License, Origin, SourceSnapshot};
use wiki_pack_format::v2::container::{write_pack, ContainerError};
use wiki_pack_format::v2::image_volume_map::{self, IMAGE_VOLUME_MAP};
use wiki_pack_format::v2::manifest::{
    Counts, Manifest, Object, PackKind, ARTICLE_SHARD, IMAGE_INDEX, IMAGE_PREFIX, RECORD_TABLE,
};
use wiki_pack_format::v2::records::{Record, RecordTable};
use wiki_pack_format::v2::signature::sign;
use wiki_store::pack_media::{
    encode_media_index, parse_media_index, PackImage, MEDIA_INDEX_OBJECT,
};
use wiki_store::record_codec::decode_record_at;

use crate::build_job::{BuildJob, ImageCleanupResult};
use crate::v2_pack::{ArticleNames, TitleTable};

pub const DEFAULT_ARTICLES_PER_PACK: usize = 5_000;
pub const REGISTRY_FILE: &str = "registry.json";
const MAX_V1_PACK_BYTES: u64 = 8 << 30;
const MAX_SHARD_BYTES: u64 = 2 << 30;
/// Room left in a volume for its image index (about 110 bytes an image).
const INDEX_BYTES_PER_IMAGE: u64 = 128;

#[derive(Debug)]
pub enum ConvertError {
    Io(io::Error),
    V1(String, V1Error),
    V2(ContainerError),
    /// The inputs disagree (project, snapshot or source) or are malformed.
    Input(String),
}

impl std::fmt::Display for ConvertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::V1(path, error) => write!(f, "{path}: {error:?}"),
            Self::V2(error) => write!(f, "{error}"),
            Self::Input(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for ConvertError {}

/// Tags an I/O error with the operation and path, so a failure on a platform
/// the author cannot reproduce (Windows sharing violations report only
/// "Access is denied") still says what was being done to what.
fn io_at<'a>(operation: &'a str, path: &'a Path) -> impl FnOnce(io::Error) -> ConvertError + 'a {
    move |error| {
        ConvertError::Io(io::Error::new(
            error.kind(),
            format!("{operation} {}: {error}", path.display()),
        ))
    }
}

/// `fs::rename` that names both ends when it fails.
fn rename_at(from: &Path, to: &Path) -> Result<(), ConvertError> {
    fs::rename(from, to).map_err(|error| {
        ConvertError::Io(io::Error::new(
            error.kind(),
            format!("renaming {} to {}: {error}", from.display(), to.display()),
        ))
    })
}

impl From<io::Error> for ConvertError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ContainerError> for ConvertError {
    fn from(error: ContainerError) -> Self {
        Self::V2(error)
    }
}

/// One subject's v1 packs, converted in the order given.
#[derive(Clone, Debug)]
pub struct SubjectInput {
    /// Lowercase name used in lineages, e.g. `biology`.
    pub subject: String,
    pub packs: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct ConvertOptions {
    pub articles_per_pack: usize,
    pub max_volume_bytes: u64,
    /// Sign as official packs of this publisher; `None` makes custom packs.
    pub signer: Option<(String, [u8; 32])>,
    /// How the packs are named. `None` names them as the official series
    /// does: `<project>-<subject>-NN` in lineage `<project>/<subject>/NN`,
    /// volumes `<project>-images-<subject>-NN` in
    /// `<project>/images/<subject>/NN`.
    pub names: Option<OutputNames>,
    /// Where the conversion registry is loaded from and saved to (REM-007).
    /// `None` keeps it in the output directory, as before. Pointing it at a
    /// directory that survives the output lets a later generation's output
    /// directory stay fresh while the registry still knows the published
    /// versions and buckets.
    pub registry_dir: Option<PathBuf>,
    /// REM-013.3: once the output is written and verified, free the image
    /// caches of the series-input jobs whose built `pack.wpack` was an input
    /// (never the pack, never the registry). See [`ConvertReport`].
    pub clean_job_images: bool,
}

/// Names for one custom build's packs (REM-002): article packs
/// `<pack_id>-NN` in lineage `<lineage>/NN`, image volumes
/// `<pack_id>-images-NN` in `<lineage>/images/NN`; the packs' origin is
/// custom with `definition_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputNames {
    pub pack_id: String,
    pub lineage: String,
    pub definition_id: String,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            articles_per_pack: DEFAULT_ARTICLES_PER_PACK,
            max_volume_bytes: wiki_pack_format::v2::manifest::MAX_VOLUME_BYTES,
            signer: None,
            names: None,
            registry_dir: None,
            clean_job_images: true,
        }
    }
}

/// What earlier builds published: kept beside the output so later builds
/// place pages in the same packs, never ship an image twice, and version a
/// changed subject above the one already published (REM-007).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Registry {
    pub version: u32,
    /// Subject → number of article packs its pages are spread over.
    pub buckets: BTreeMap<String, u32>,
    /// Image SHA-256 → the volume lineage that ships it.
    pub images: BTreeMap<String, String>,
    /// Subject → the manifest version its last published packs carry. A
    /// changed subject is published one version above this; an unchanged
    /// retry reuses it (REM-007.2). Version-1 registries predate it.
    #[serde(default)]
    pub versions: BTreeMap<String, u64>,
    /// Subject → SHA-256 of the content its last published version holds.
    /// Comparing it against a new conversion decides whether the version
    /// increments or the retry is idempotent.
    #[serde(default)]
    pub content_hashes: BTreeMap<String, String>,
}

impl Registry {
    pub fn load(dir: &Path) -> Result<Self, ConvertError> {
        let path = dir.join(REGISTRY_FILE);
        if !path.exists() {
            return Ok(Self {
                version: 2,
                ..Self::default()
            });
        }
        let mut registry: Self =
            serde_json::from_slice(&fs::read(&path).map_err(io_at("reading", &path))?)
                .map_err(|error| ConvertError::Input(format!("{}: {error}", path.display())))?;
        // Version 1 registries predate the REM-007 version/content maps;
        // their absent fields deserialize as empty.
        if registry.version > 2 {
            return Err(ConvertError::Input("unsupported registry version".into()));
        }
        if registry.version < 2 {
            // Every subject such a registry records was published, and the
            // converter of that time stamped every pack version 1. Record
            // that, with no content hash, so the subject's next conversion
            // versions above the packs already installed (2026-12-23).
            for subject in registry.buckets.keys() {
                registry.versions.entry(subject.clone()).or_insert(1);
            }
            registry.version = 2;
        }
        Ok(registry)
    }

    fn save(&self, dir: &Path) -> Result<(), ConvertError> {
        let path = dir.join(REGISTRY_FILE);
        let partial = dir.join(format!("{REGISTRY_FILE}.part"));
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| ConvertError::Input(error.to_string()))?;
        {
            let mut file = File::create(&partial).map_err(io_at("creating", &partial))?;
            file.write_all(&bytes).map_err(io_at("writing", &partial))?;
            file.sync_all().map_err(io_at("syncing", &partial))?;
            // The handle is closed here: Windows will not rename a file
            // that is still open for writing.
        }
        rename_at(&partial, &path)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputPack {
    pub path: PathBuf,
    pub pack_id: String,
    pub kind: PackKind,
    pub lineage: String,
    /// The manifest version this pack carries (REM-007): 1 for a first
    /// publication, one above the registry's last for changed content.
    pub version: u64,
    pub digest: String,
    pub bytes: u64,
    pub articles: u64,
    pub images: u64,
}

/// What happened to one consumed job's image cache (REM-013.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobImageCleanup {
    /// The job directory holding the input `pack.wpack`.
    pub job: PathBuf,
    /// The cleanup, or why this job's cache was left alone.
    pub result: Result<ImageCleanupResult, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConvertReport {
    /// Series-input jobs whose built pack was an input, after the output
    /// verified; empty when [`ConvertOptions::clean_job_images`] is off.
    pub job_image_cleanups: Vec<JobImageCleanup>,
    pub packs: Vec<OutputPack>,
    /// Pages found in more than one input pack of a subject (one kept).
    pub duplicate_pages: u64,
    /// Redirects whose target is not in the subject.
    pub redirects_dropped: u64,
    /// Titles that are not valid navigation titles, or that lead to two
    /// pages in one pack (the article's own title wins).
    pub titles_dropped: u64,
    /// Images already in an earlier volume, so not shipped again.
    pub images_reused: u64,
    /// Images an article names that no input pack holds.
    pub images_missing: u64,
}

impl ConvertReport {
    /// Bytes freed by cleaning the consumed jobs' image caches now.
    pub fn reclaimed_bytes(&self) -> u64 {
        self.job_image_cleanups
            .iter()
            .map(|entry| match &entry.result {
                Ok(ImageCleanupResult::Cleaned(done)) => done.reclaimed_bytes,
                _ => 0,
            })
            .sum()
    }
}

/// The directory of the series-input job whose built pack `input` is: named
/// `pack.wpack`, beside a readable `job.json` that says `series_input`.
fn consumed_job(input: &Path) -> Option<BuildJob> {
    if input.file_name()?.to_str()? != "pack.wpack" {
        return None;
    }
    let dir = input.parent().filter(|dir| !dir.as_os_str().is_empty());
    let job = BuildJob::open(dir.unwrap_or(Path::new("."))).ok()?;
    job.record().ok()?.series_input.then_some(job)
}

/// Re-verify every output pack in full before anything is freed.
fn output_verifies(report: &ConvertReport) -> bool {
    report.packs.iter().all(|pack| {
        File::open(&pack.path).is_ok_and(|file| {
            wiki_pack_format::v2::container::verify_pack(
                &mut BufReader::with_capacity(1 << 20, file),
                u64::MAX,
            )
            .is_ok()
        })
    })
}

fn clean_consumed_jobs(subjects: &[SubjectInput], report: &mut ConvertReport) {
    if !output_verifies(report) {
        return;
    }
    let mut seen = BTreeSet::new();
    for path in subjects.iter().flat_map(|subject| &subject.packs) {
        let Some(job) = consumed_job(path) else {
            continue;
        };
        if !seen.insert(job.dir().to_owned()) {
            continue;
        }
        report.job_image_cleanups.push(JobImageCleanup {
            job: job.dir().to_owned(),
            result: job.clean_images().map_err(|error| error.to_string()),
        });
    }
}

struct ArticleMeta {
    page_id: u64,
    title: String,
    revision_id: u64,
    wikidata_id: Option<String>,
    aliases: Vec<String>,
    images: Vec<String>,
    input: usize,
    offset: u64,
    bytes: u64,
    sha256: [u8; 32],
}

struct ImageMeta {
    input: usize,
    offset: u64,
    bytes: u64,
    mime: String,
}

/// What every input pack must agree on.
#[derive(Clone, PartialEq, Eq)]
struct Identity {
    project: String,
    snapshot: String,
    source: SourceSnapshot,
    text_spdx: String,
}

/// Convert `subjects` into `out_dir`, updating its registry.
pub fn convert(
    subjects: &[SubjectInput],
    out_dir: &Path,
    options: &ConvertOptions,
) -> Result<ConvertReport, ConvertError> {
    if options.articles_per_pack == 0 {
        return Err(ConvertError::Input(
            "articles per pack must be positive".into(),
        ));
    }
    fs::create_dir_all(out_dir).map_err(io_at("creating the folder", out_dir))?;
    let registry_dir = options.registry_dir.as_deref().unwrap_or(out_dir);
    fs::create_dir_all(registry_dir).map_err(io_at("creating the folder", registry_dir))?;
    let mut registry = Registry::load(registry_dir)?;
    let mut report = ConvertReport::default();
    let mut identity: Option<Identity> = None;
    for subject in subjects {
        if !subject
            .subject
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            || subject.subject.is_empty()
        {
            return Err(ConvertError::Input(format!(
                "subject name {:?} must be lowercase letters, digits and -",
                subject.subject
            )));
        }
        convert_subject(
            subject,
            out_dir,
            registry_dir,
            options,
            &mut registry,
            &mut identity,
            &mut report,
        )?;
        // Saved after each subject as well: the version and content hash the
        // next generation decides against are recorded from here on. Volumes
        // are already saved as they publish (REM-007.3).
        registry.save(registry_dir)?;
    }
    // Only a conversion that finished and verified frees anything.
    if options.clean_job_images {
        clean_consumed_jobs(subjects, &mut report);
    }
    Ok(report)
}

fn convert_subject(
    subject: &SubjectInput,
    out_dir: &Path,
    registry_dir: &Path,
    options: &ConvertOptions,
    registry: &mut Registry,
    identity: &mut Option<Identity>,
    report: &mut ConvertReport,
) -> Result<(), ConvertError> {
    let mut articles: BTreeMap<u64, ArticleMeta> = BTreeMap::new();
    let mut redirects: Vec<(String, u64)> = Vec::new();
    let mut images: BTreeMap<String, ImageMeta> = BTreeMap::new();
    let mut definitions = BTreeSet::new();
    for (input, path) in subject.packs.iter().enumerate() {
        read_v1_pack(
            path,
            input,
            &mut articles,
            &mut redirects,
            &mut images,
            &mut definitions,
            identity,
            report,
        )?;
    }
    let Some(identity) = identity.clone() else {
        return Err(ConvertError::Input(format!(
            "{}: no input packs",
            subject.subject
        )));
    };
    if articles.is_empty() {
        return Err(ConvertError::Input(format!(
            "{}: no articles",
            subject.subject
        )));
    }
    let definition_sha256 = {
        let mut digest = Sha256::new();
        digest.update(b"foundation-wikipedia/convert-v2/v1\0");
        digest.update(subject.subject.as_bytes());
        for definition in &definitions {
            digest.update([0]);
            digest.update(definition.as_bytes());
        }
        format!("{:x}", digest.finalize())
    };
    let buckets = *registry
        .buckets
        .entry(subject.subject.clone())
        .or_insert_with(|| articles.len().div_ceil(options.articles_per_pack).max(1) as u32);
    let origin = match &options.signer {
        Some((publisher, _)) => Origin::Official {
            publisher: publisher.clone(),
        },
        None => Origin::Custom {
            definition_id: options
                .names
                .as_ref()
                .map_or_else(|| subject.subject.clone(), |n| n.definition_id.clone()),
        },
    };
    let volume_lineage_stem = match &options.names {
        Some(names) => format!("{}/images/", names.lineage),
        None => format!("{}/images/{}/", identity.project, subject.subject),
    };
    let volume_name = |number: u32| match &options.names {
        Some(names) => (
            format!("{}-images-{number:02}", names.pack_id),
            format!("{volume_lineage_stem}{number:02}"),
        ),
        None => (
            format!(
                "{}-images-{}-{number:02}",
                identity.project, subject.subject
            ),
            format!("{volume_lineage_stem}{number:02}"),
        ),
    };
    let article_name = |number: u32| match &options.names {
        Some(names) => (
            format!("{}-{number:02}", names.pack_id),
            format!("{}/{number:02}", names.lineage),
        ),
        None => (
            format!("{}-{}-{number:02}", identity.project, subject.subject),
            format!("{}/{}/{number:02}", identity.project, subject.subject),
        ),
    };
    let mut inputs: Vec<BufReader<File>> = subject
        .packs
        .iter()
        .map(|path| {
            File::open(path)
                .map(BufReader::new)
                .map_err(io_at("opening", path))
        })
        .collect::<Result<_, _>>()?;

    // Volumes first: article packs name the volumes their images are in.
    let mut needed: BTreeSet<&str> = BTreeSet::new();
    for article in articles.values() {
        for sha in &article.images {
            if images.contains_key(sha) {
                needed.insert(sha);
            } else if !registry.images.contains_key(sha) {
                report.images_missing += 1;
            }
        }
    }
    let fresh: Vec<&str> = needed
        .iter()
        .copied()
        .filter(|sha| {
            let known = registry.images.contains_key(*sha);
            if known {
                report.images_reused += 1;
            }
            !known
        })
        .collect();
    let mut volumes: Vec<Vec<&str>> = Vec::new();
    let mut size = 0_u64;
    for sha in fresh {
        let bytes = images[sha].bytes + INDEX_BYTES_PER_IMAGE + 128;
        if volumes.is_empty() || size + bytes > options.max_volume_bytes {
            volumes.push(Vec::new());
            size = 4096;
        }
        volumes.last_mut().expect("a volume").push(sha);
        size += bytes;
    }
    let first_volume = registry
        .images
        .values()
        .filter_map(|lineage| {
            lineage
                .strip_prefix(&volume_lineage_stem)
                .and_then(|n| n.parse::<u32>().ok())
        })
        .max()
        .unwrap_or(0)
        + 1;
    // REM-007.2: the content this conversion would publish, hashed. Every
    // page's identity (page, revision, frame bytes) and every image the
    // articles actually use goes in, so a changed article, revision or
    // image changes the hash and a re-run of the same inputs does not.
    let content_hash = {
        let mut digest = Sha256::new();
        digest.update(b"foundation-wikipedia/convert-v2/content\0");
        for (page_id, article) in &articles {
            digest.update(page_id.to_be_bytes());
            digest.update(article.revision_id.to_be_bytes());
            digest.update(article.sha256);
        }
        let mut used: BTreeSet<&str> = BTreeSet::new();
        for article in articles.values() {
            for image_sha in &article.images {
                if images.contains_key(image_sha) {
                    used.insert(image_sha);
                }
            }
        }
        for image_sha in used {
            digest.update(image_sha.as_bytes());
        }
        // The image-volume map the article packs will carry: which volume
        // each image they use is in. A changed map changes the packs, so it
        // must change the version too (2026-12-23).
        let mut planned: BTreeMap<&str, String> = BTreeMap::new();
        for (index, shas) in volumes.iter().enumerate() {
            let lineage = volume_name(first_volume + index as u32).1;
            for sha in shas {
                planned.insert(sha, lineage.clone());
            }
        }
        let mut map: BTreeMap<&str, &str> = BTreeMap::new();
        for article in articles.values() {
            for sha in &article.images {
                if let Some(lineage) = registry
                    .images
                    .get(sha)
                    .or_else(|| planned.get(sha.as_str()))
                {
                    map.insert(sha, lineage);
                }
            }
        }
        digest.update(b"\0image-volumes\0");
        for (sha, lineage) in map {
            digest.update(sha.as_bytes());
            digest.update([0]);
            digest.update(lineage.as_bytes());
            digest.update([0]);
        }
        format!("{:x}", digest.finalize())
    };
    // A changed subject publishes one version above what the registry last
    // published; identical content reuses that version, so an unchanged
    // retry neither consumes a version nor changes the artifact digest.
    let version = if registry.content_hashes.get(&subject.subject) == Some(&content_hash) {
        registry
            .versions
            .get(&subject.subject)
            .copied()
            .unwrap_or(1)
    } else {
        registry
            .versions
            .get(&subject.subject)
            .copied()
            .unwrap_or(0)
            .saturating_add(1)
    };
    for (index, shas) in volumes.iter().enumerate() {
        let number = first_volume + index as u32;
        let (pack_id, lineage) = volume_name(number);
        let output = write_volume(
            out_dir,
            &pack_id,
            &lineage,
            shas,
            &images,
            &mut inputs,
            &identity,
            &origin,
            &definition_sha256,
            version,
            options,
        )?;
        for sha in shas {
            registry.images.insert((*sha).to_owned(), lineage.clone());
        }
        // Saved as each volume publishes (REM-007.3): the registry on disk
        // always names the volumes the output directory already holds, so an
        // interrupted run resumes without shipping an image twice.
        registry.save(registry_dir)?;
        report.packs.push(output);
    }

    // Article packs.
    let mut by_bucket: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
    for page in articles.keys() {
        by_bucket
            .entry(bucket_of(*page, buckets))
            .or_default()
            .push(*page);
    }
    let mut redirects_by_target: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for (title, target) in redirects {
        if articles.contains_key(&target) {
            redirects_by_target.entry(target).or_default().push(title);
        } else {
            report.redirects_dropped += 1;
        }
    }
    for (bucket, pages) in by_bucket {
        let number = bucket + 1;
        let (pack_id, lineage) = article_name(number);
        let output = write_article_pack(
            out_dir,
            &pack_id,
            &lineage,
            &pages,
            &articles,
            &redirects_by_target,
            registry,
            &mut inputs,
            &identity,
            &origin,
            &definition_sha256,
            version,
            options,
            report,
        )?;
        report.packs.push(output);
    }
    // Record what this conversion published so a later generation's
    // conversion versions above it and an unchanged retry stays idempotent.
    registry.versions.insert(subject.subject.clone(), version);
    registry
        .content_hashes
        .insert(subject.subject.clone(), content_hash);
    Ok(())
}

/// The article pack (bucket) a page belongs in: stable for a bucket count.
pub fn bucket_of(page_id: u64, buckets: u32) -> u32 {
    let digest = Sha256::digest(page_id.to_be_bytes());
    let value = u64::from_be_bytes(digest[..8].try_into().expect("eight bytes"));
    (value % u64::from(buckets.max(1))) as u32
}

#[allow(clippy::too_many_arguments)]
fn read_v1_pack(
    path: &Path,
    input: usize,
    articles: &mut BTreeMap<u64, ArticleMeta>,
    redirects: &mut Vec<(String, u64)>,
    images: &mut BTreeMap<String, ImageMeta>,
    definitions: &mut BTreeSet<String>,
    identity: &mut Option<Identity>,
    report: &mut ConvertReport,
) -> Result<(), ConvertError> {
    let name = path.display().to_string();
    let mut file =
        BufReader::with_capacity(1 << 20, File::open(path).map_err(io_at("opening", path))?);
    let mut shards: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut media: Vec<(String, u64, u64)> = Vec::new();
    let mut mimes: BTreeMap<String, String> = BTreeMap::new();
    let manifest = visit_objects(&mut file, MAX_V1_PACK_BYTES, |object, offset, reader| {
        if object.path.ends_with(".shard") {
            if object.bytes > MAX_SHARD_BYTES {
                return Err(io::Error::other("shard too large"));
            }
            let mut bytes = Vec::with_capacity(object.bytes as usize);
            reader.read_to_end(&mut bytes)?;
            shards.push((offset, bytes));
        } else if object.path == MEDIA_INDEX_OBJECT {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            let listed =
                parse_media_index(&bytes).map_err(|_| io::Error::other("bad media index"))?;
            for image in listed {
                mimes.insert(image.sha256, image.mime);
            }
        } else if let Some(sha) = object.path.strip_prefix("media/") {
            media.push((sha.to_ascii_lowercase(), offset, object.bytes));
        }
        Ok(())
    })
    .map_err(|error| ConvertError::V1(name.clone(), error))?;
    let this = Identity {
        project: manifest.project.clone(),
        snapshot: manifest.snapshot.clone(),
        source: manifest.metadata.source.clone(),
        text_spdx: manifest.metadata.license.text_spdx.clone(),
    };
    match identity {
        None => *identity = Some(this),
        Some(first) if *first != this => {
            return Err(ConvertError::Input(format!(
                "{name}: project, snapshot, source or licence differs from the first pack"
            )))
        }
        Some(_) => {}
    }
    definitions.insert(manifest.metadata.definition_sha256.clone());
    for (sha, offset, bytes) in media {
        let Some(mime) = mimes.get(&sha) else {
            return Err(ConvertError::Input(format!(
                "{name}: image {sha} not in its index"
            )));
        };
        images.entry(sha).or_insert(ImageMeta {
            input,
            offset,
            bytes,
            mime: mime.clone(),
        });
    }
    for (shard_offset, shard) in shards {
        let mut at = 0_usize;
        while at < shard.len() {
            let length = shard
                .get(at..at + 8)
                .map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")))
                .ok_or_else(|| ConvertError::Input(format!("{name}: truncated frame")))?;
            let end = at
                .checked_add(8)
                .and_then(|n| n.checked_add(length as usize))
                .filter(|end| *end <= shard.len())
                .ok_or_else(|| ConvertError::Input(format!("{name}: truncated frame")))?;
            let frame = &shard[at..end];
            let decoded = decode_record_at(frame, 0)
                .map_err(|error| ConvertError::Input(format!("{name}: {error:?}")))?;
            match decoded.record {
                PageRecord::Article(article) => {
                    let meta = ArticleMeta {
                        page_id: article.key.page_id,
                        title: article.title.clone(),
                        revision_id: article.revision.revision_id,
                        wikidata_id: article.wikidata_id.clone(),
                        aliases: article.aliases.clone(),
                        images: article
                            .media
                            .iter()
                            .filter_map(|m| m.sha256.as_ref().map(|s| s.to_ascii_lowercase()))
                            .collect(),
                        input,
                        offset: shard_offset + at as u64,
                        bytes: frame.len() as u64,
                        sha256: Sha256::digest(frame).into(),
                    };
                    match articles.get(&meta.page_id) {
                        Some(existing) => {
                            report.duplicate_pages += 1;
                            if existing.revision_id < meta.revision_id {
                                articles.insert(meta.page_id, meta);
                            }
                        }
                        None => {
                            articles.insert(meta.page_id, meta);
                        }
                    }
                }
                PageRecord::Redirect(redirect) => {
                    redirects.push((redirect.title.clone(), redirect.to.page_id));
                }
            }
            at = end;
        }
    }
    Ok(())
}

fn base_manifest(
    pack_id: &str,
    lineage: &str,
    kind: PackKind,
    identity: &Identity,
    origin: &Origin,
    definition_sha256: &str,
    version: u64,
) -> Manifest {
    Manifest {
        pack_id: pack_id.to_owned(),
        project: identity.project.clone(),
        snapshot: identity.snapshot.clone(),
        origin: origin.clone(),
        kind,
        lineage: lineage.to_owned(),
        version,
        image_volumes: Vec::new(),
        source: identity.source.clone(),
        definition_sha256: definition_sha256.to_owned(),
        license: License {
            text_spdx: identity.text_spdx.clone(),
            attribution_object: None,
        },
        counts: Counts::default(),
        objects: Vec::new(),
    }
}

fn read_at(input: &mut BufReader<File>, offset: u64, bytes: u64) -> io::Result<Vec<u8>> {
    let at = |error: io::Error| {
        io::Error::new(
            error.kind(),
            format!("reading {bytes} bytes at offset {offset} of an input pack: {error}"),
        )
    };
    input.seek(SeekFrom::Start(offset)).map_err(at)?;
    let mut buffer = vec![0; bytes as usize];
    input.read_exact(&mut buffer).map_err(at)?;
    Ok(buffer)
}

/// Whether two files hold exactly the same bytes, compared in chunks so a
/// large pack never has to be held twice in memory (REM-007.3 resume check).
fn same_file_bytes(left: &Path, right: &Path) -> io::Result<bool> {
    let mut a = File::open(left)?;
    let mut b = File::open(right)?;
    let mut ab = vec![0_u8; 1 << 16];
    let mut bb = vec![0_u8; 1 << 16];
    loop {
        let an = a.read(&mut ab)?;
        let bn = b.read(&mut bb)?;
        if an != bn {
            return Ok(false);
        }
        if an == 0 {
            return Ok(true);
        }
        if ab[..an] != bb[..bn] {
            return Ok(false);
        }
    }
}

/// Write `manifest` to `<out_dir>/<pack_id>.wpack` via a partial file.
///
/// An earlier interrupted run may have published this pack already
/// (REM-007.3): conversion is deterministic, so the existing file is kept
/// when it is exactly what this conversion would publish and the run resumes
/// past it. Anything else is refused rather than mixed with a new generation.
fn publish<F>(
    out_dir: &Path,
    manifest: &Manifest,
    options: &ConvertOptions,
    produce: F,
) -> Result<OutputPack, ConvertError>
where
    F: FnMut(&Object, &mut dyn Write) -> io::Result<()>,
{
    let path = out_dir.join(format!("{}.wpack", manifest.pack_id));
    let signatures = match &options.signer {
        Some((_, secret)) => vec![sign(manifest, secret)
            .map_err(|error| ConvertError::Input(format!("signing failed: {error}")))?],
        None => Vec::new(),
    };
    let partial = out_dir.join(format!("{}.wpack.part", manifest.pack_id));
    let mut writer = BufWriter::with_capacity(
        1 << 20,
        File::create(&partial).map_err(io_at("creating", &partial))?,
    );
    let written = write_pack(&mut writer, manifest, &signatures, produce);
    if let Err(error) = written {
        drop(writer);
        let _ = fs::remove_file(&partial);
        return Err(match error {
            ContainerError::Io(error) => io_at("writing", &partial)(error),
            other => other.into(),
        });
    }
    let file = writer
        .into_inner()
        .map_err(|error| io_at("flushing", &partial)(error.into_error()))?;
    file.sync_all().map_err(io_at("syncing", &partial))?;
    // Close the handle before the file is compared or renamed: Windows
    // refuses to rename, or replace, a file that is still open.
    drop(file);
    if path.exists() {
        let identical =
            same_file_bytes(&partial, &path).map_err(io_at("comparing against", &path))?;
        let _ = fs::remove_file(&partial);
        if !identical {
            return Err(ConvertError::Input(format!(
                "{} already exists and differs from this conversion; delete it or convert into an empty directory",
                path.display()
            )));
        }
    } else {
        rename_at(&partial, &path)?;
    }
    let transcript = manifest
        .identity_transcript()
        .map_err(|error| ConvertError::Input(format!("{error:?}")))?;
    Ok(OutputPack {
        bytes: fs::metadata(&path)
            .map_err(io_at("reading the size of", &path))?
            .len(),
        path,
        pack_id: manifest.pack_id.clone(),
        kind: manifest.kind,
        lineage: manifest.lineage.clone(),
        version: manifest.version,
        digest: format!("{:x}", Sha256::digest(transcript)),
        articles: manifest.counts.articles,
        images: manifest.counts.images,
    })
}

#[allow(clippy::too_many_arguments)]
fn write_volume(
    out_dir: &Path,
    pack_id: &str,
    lineage: &str,
    shas: &[&str],
    images: &BTreeMap<String, ImageMeta>,
    inputs: &mut [BufReader<File>],
    identity: &Identity,
    origin: &Origin,
    definition_sha256: &str,
    version: u64,
    options: &ConvertOptions,
) -> Result<OutputPack, ConvertError> {
    let listed: Vec<PackImage> = shas
        .iter()
        .map(|sha| PackImage {
            sha256: (*sha).to_owned(),
            mime: images[*sha].mime.clone(),
            bytes: images[*sha].bytes,
        })
        .collect();
    let index = encode_media_index(&listed)
        .map_err(|error| ConvertError::Input(format!("{pack_id}: {error:?}")))?;
    let mut manifest = base_manifest(
        pack_id,
        lineage,
        PackKind::Images,
        identity,
        origin,
        definition_sha256,
        version,
    );
    manifest.license.attribution_object = Some(IMAGE_INDEX.into());
    manifest.counts.images = shas.len() as u64;
    manifest.objects.push(Object {
        path: IMAGE_INDEX.into(),
        sha256: format!("{:x}", Sha256::digest(&index)),
        bytes: index.len() as u64,
    });
    for sha in shas {
        manifest.objects.push(Object {
            path: format!("{IMAGE_PREFIX}{sha}"),
            sha256: (*sha).to_owned(),
            bytes: images[*sha].bytes,
        });
    }
    publish(out_dir, &manifest, options, |object, writer| {
        if object.path == IMAGE_INDEX {
            return writer.write_all(&index);
        }
        let sha = &object.path[IMAGE_PREFIX.len()..];
        let image = &images[sha];
        // Hashed again by write_pack against the manifest.
        let bytes = read_at(&mut inputs[image.input], image.offset, image.bytes)?;
        writer.write_all(&bytes)
    })
}

#[allow(clippy::too_many_arguments)]
fn write_article_pack(
    out_dir: &Path,
    pack_id: &str,
    lineage: &str,
    pages: &[u64],
    articles: &BTreeMap<u64, ArticleMeta>,
    redirects: &BTreeMap<u64, Vec<String>>,
    registry: &Registry,
    inputs: &mut [BufReader<File>],
    identity: &Identity,
    origin: &Origin,
    definition_sha256: &str,
    version: u64,
    options: &ConvertOptions,
    report: &mut ConvertReport,
) -> Result<OutputPack, ConvertError> {
    let mut shard = Vec::new();
    let mut table = RecordTable::default();
    let mut titles = TitleTable::default();
    let mut volumes: BTreeSet<String> = BTreeSet::new();
    // Which volume holds each image the pack's articles use (REM-014).
    let mut image_volume: BTreeMap<[u8; 32], &str> = BTreeMap::new();
    for page in pages {
        let article = &articles[page];
        let frame = read_at(&mut inputs[article.input], article.offset, article.bytes)?;
        if <[u8; 32]>::from(Sha256::digest(&frame)) != article.sha256 {
            return Err(ConvertError::Input(format!(
                "page {page} changed on disk while converting"
            )));
        }
        table.records.push(Record {
            page_id: *page,
            title: article.title.clone(),
            revision_id: Some(article.revision_id),
            wikidata_id: article.wikidata_id.clone(),
            frame_offset: shard.len() as u64,
            frame_bytes: frame.len() as u64,
            frame_sha256: article.sha256,
        });
        shard.extend_from_slice(&frame);
        titles.add(ArticleNames {
            page_id: *page,
            title: &article.title,
            aliases: &article.aliases,
            redirects: redirects.get(page).map_or(&[][..], Vec::as_slice),
        });
        for sha in &article.images {
            if let Some(volume) = registry.images.get(sha) {
                volumes.insert(volume.clone());
                let digest = sha_bytes(sha).ok_or_else(|| {
                    ConvertError::Input(format!("{pack_id}: image digest {sha:?} is not SHA-256"))
                })?;
                image_volume.insert(digest, volume);
            }
        }
    }
    report.titles_dropped += titles.dropped;
    table.titles = titles.finish();
    let records = table
        .encode(shard.len() as u64)
        .map_err(|error| ConvertError::Input(format!("{pack_id}: {error}")))?;
    let mut manifest = base_manifest(
        pack_id,
        lineage,
        PackKind::Articles,
        identity,
        origin,
        definition_sha256,
        version,
    );
    manifest.counts = Counts {
        articles: table.records.len() as u64,
        titles: table.titles.len() as u64,
        images: 0,
    };
    manifest.image_volumes = volumes.into_iter().collect();
    let map = if image_volume.is_empty() {
        Vec::new()
    } else {
        let index: BTreeMap<&str, u16> = manifest
            .image_volumes
            .iter()
            .enumerate()
            .map(|(n, lineage)| (lineage.as_str(), n as u16))
            .collect();
        let mut entries: Vec<([u8; 32], u16)> = image_volume
            .iter()
            .map(|(sha, lineage)| (*sha, index[lineage]))
            .collect();
        image_volume_map::encode(&mut entries, manifest.image_volumes.len())
            .map_err(|error| ConvertError::Input(format!("{pack_id}: {error:?}")))?
    };
    for (path, bytes) in [
        (ARTICLE_SHARD, &shard),
        (RECORD_TABLE, &records),
        (IMAGE_VOLUME_MAP, &map),
    ] {
        if bytes.is_empty() {
            continue;
        }
        manifest.objects.push(Object {
            path: path.into(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
            bytes: bytes.len() as u64,
        });
    }
    publish(out_dir, &manifest, options, |object, writer| {
        writer.write_all(match object.path.as_str() {
            ARTICLE_SHARD => &shard,
            IMAGE_VOLUME_MAP => &map,
            _ => &records,
        })
    })
}

/// What [`add_image_volume_map`] published.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddMapReport {
    pub packs: Vec<OutputPack>,
    /// Images the articles use whose volume the registry names.
    pub images_mapped: u64,
    /// Images the articles name that no published volume holds.
    pub images_unknown: u64,
}

/// One input article pack, read and checked, with the map it will carry.
struct MapInput {
    path: PathBuf,
    subject: String,
    lineage: String,
    version: u64,
    digest: String,
    map: Vec<u8>,
}

/// Add the image-volume map (REM-014) to official article packs published
/// before article packs carried it (2026-12-23). Each pack's article shard
/// and record table are copied unchanged; the map comes from the images its
/// own article records list and the volume the registry says ships each
/// one. The result is the subject's next version, signed again, so it
/// installs as an update; the registry records it.
///
/// Every input must be a signed official article pack of `signer`'s
/// publisher with no map, and a subject's packs must all be given together.
/// A retry with the same inputs reproduces the same packs at the same
/// version.
pub fn add_image_volume_map(
    packs: &[PathBuf],
    out_dir: &Path,
    registry_dir: &Path,
    signer: &(String, [u8; 32]),
    keyring: &[wiki_pack_format::signature::TrustedKey],
) -> Result<AddMapReport, ConvertError> {
    use wiki_pack_format::v2::container::{read_header, read_objects};
    use wiki_pack_format::v2::signature::{verify, Trust};

    let mut registry = Registry::load(registry_dir)?;
    let mut report = AddMapReport::default();
    let mut inputs: Vec<MapInput> = Vec::new();
    for path in packs {
        let bad = |why: &str| ConvertError::Input(format!("{}: {why}", path.display()));
        let mut input = BufReader::new(File::open(path).map_err(io_at("opening", path))?);
        let header = read_header(&mut input, MAX_V1_PACK_BYTES)?;
        match verify(&header, keyring) {
            Ok(Trust::Official { publisher, .. }) if publisher == signer.0 => {}
            _ => return Err(bad("not an official pack of this publisher")),
        }
        let manifest = &header.manifest;
        if manifest.kind != PackKind::Articles {
            return Err(bad("not an article pack"));
        }
        if manifest
            .objects
            .iter()
            .any(|object| object.path == IMAGE_VOLUME_MAP)
        {
            return Err(bad("already has an image-volume map"));
        }
        let subject = manifest
            .lineage
            .split('/')
            .nth(1)
            .filter(|_| manifest.lineage.split('/').count() == 3)
            .ok_or_else(|| bad("not a series lineage"))?
            .to_owned();
        let volume_index: BTreeMap<&str, u16> = manifest
            .image_volumes
            .iter()
            .enumerate()
            .map(|(n, lineage)| (lineage.as_str(), n as u16))
            .collect();
        let mut shard = Vec::new();
        read_objects(&mut input, &header, |object, _, reader| {
            if object.path == ARTICLE_SHARD {
                reader.read_to_end(&mut shard)?;
            }
            Ok(())
        })?;
        let mut used: BTreeMap<[u8; 32], u16> = BTreeMap::new();
        let mut at = 0_usize;
        while at < shard.len() {
            let length = shard
                .get(at..at + 8)
                .map(|b| u64::from_le_bytes(b.try_into().expect("eight bytes")))
                .ok_or_else(|| bad("truncated frame"))?;
            let end = at
                .checked_add(8)
                .and_then(|n| n.checked_add(length as usize))
                .filter(|end| *end <= shard.len())
                .ok_or_else(|| bad("truncated frame"))?;
            let decoded =
                decode_record_at(&shard[at..end], 0).map_err(|error| bad(&format!("{error:?}")))?;
            if let PageRecord::Article(article) = decoded.record {
                for sha in article.media.iter().filter_map(|m| m.sha256.as_ref()) {
                    let sha = sha.to_ascii_lowercase();
                    let Some(volume) = registry.images.get(&sha) else {
                        report.images_unknown += 1;
                        continue;
                    };
                    let index = volume_index.get(volume.as_str()).ok_or_else(|| {
                        bad(&format!("uses {volume}, which the pack does not list"))
                    })?;
                    let digest =
                        sha_bytes(&sha).ok_or_else(|| bad("image digest is not SHA-256"))?;
                    if used.insert(digest, *index).is_none() {
                        report.images_mapped += 1;
                    }
                }
            }
            at = end;
        }
        let mut entries: Vec<([u8; 32], u16)> = used.into_iter().collect();
        let map = if entries.is_empty() {
            Vec::new()
        } else {
            image_volume_map::encode(&mut entries, manifest.image_volumes.len())
                .map_err(|error| bad(&format!("{error:?}")))?
        };
        inputs.push(MapInput {
            path: path.clone(),
            subject,
            lineage: manifest.lineage.clone(),
            version: manifest.version,
            digest: header.digest_hex(),
            map,
        });
    }

    // One version per subject, decided over all of its packs.
    let mut subjects: BTreeMap<&str, Vec<&MapInput>> = BTreeMap::new();
    for input in &inputs {
        subjects.entry(&input.subject).or_default().push(input);
    }
    let mut decided: BTreeMap<String, (u64, String)> = BTreeMap::new();
    for (subject, group) in &mut subjects {
        group.sort_by(|a, b| a.lineage.cmp(&b.lineage));
        let lineages: BTreeSet<&str> = group.iter().map(|i| i.lineage.as_str()).collect();
        let published = registry.buckets.get(*subject).copied().unwrap_or(0) as usize;
        if lineages.len() != group.len() || group.len() != published {
            return Err(ConvertError::Input(format!(
                "{subject}: give all {published} of its article packs, once each"
            )));
        }
        let mut digest = Sha256::new();
        digest.update(b"foundation-wikipedia/add-image-volume-map\0");
        for input in group.iter() {
            for part in [
                input.lineage.as_bytes(),
                input.digest.as_bytes(),
                &input.map,
            ] {
                digest.update((part.len() as u64).to_le_bytes());
                digest.update(part);
            }
        }
        let hash = format!("{:x}", digest.finalize());
        let stored = registry.versions.get(*subject).copied().unwrap_or(0);
        let version = if registry.content_hashes.get(*subject) == Some(&hash) {
            stored
        } else {
            if group.iter().any(|input| input.version != stored) {
                return Err(ConvertError::Input(format!(
                    "{subject}: the packs are not the published version {stored}"
                )));
            }
            stored + 1
        };
        decided.insert((*subject).to_owned(), (version, hash));
    }

    let options = ConvertOptions {
        signer: Some(signer.clone()),
        ..ConvertOptions::default()
    };
    for input in &inputs {
        let mut file =
            BufReader::new(File::open(&input.path).map_err(io_at("opening", &input.path))?);
        let header = read_header(&mut file, MAX_V1_PACK_BYTES)?;
        if header.digest_hex() != input.digest {
            return Err(ConvertError::Input(format!(
                "{}: changed on disk while adding the map",
                input.path.display()
            )));
        }
        let mut objects: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        read_objects(&mut file, &header, |object, _, reader| {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            objects.insert(object.path.clone(), bytes);
            Ok(())
        })?;
        let mut manifest = header.manifest.clone();
        manifest.version = decided[&input.subject].0;
        if !input.map.is_empty() {
            manifest.objects.push(Object {
                path: IMAGE_VOLUME_MAP.into(),
                sha256: format!("{:x}", Sha256::digest(&input.map)),
                bytes: input.map.len() as u64,
            });
            objects.insert(IMAGE_VOLUME_MAP.into(), input.map.clone());
        }
        report
            .packs
            .push(publish(out_dir, &manifest, &options, |object, writer| {
                writer.write_all(&objects[&object.path])
            })?);
    }
    for (subject, (version, hash)) in decided {
        registry.versions.insert(subject.clone(), version);
        registry.content_hashes.insert(subject, hash);
    }
    registry.save(registry_dir)?;
    Ok(report)
}

mod redirect_titles;
pub use redirect_titles::{add_redirect_titles, AddRedirectsReport, RedirectPackCount};

/// A lowercase or uppercase hex SHA-256 as bytes.
fn sha_bytes(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut out = [0_u8; 32];
    for (byte, pair) in out.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests;
