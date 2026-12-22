//! PACK-006: durable pack builds. A build of hundreds of articles takes a
//! long time and downloads a lot; a job keeps it recoverable.
//!
//! A job is one directory:
//!
//! - `job.json`: the definition, the dump member, the state and progress,
//!   replaced atomically on every change;
//! - `log.jsonl`: one JSON line per event (diagnostics that survive the
//!   process);
//! - `images/`: the download cache. Each image a run downloaded and
//!   verified is reused by the next run if it is intact;
//! - `work/` and `pack.wpack.part` while a run writes the pack;
//! - `pack.wpack`, the built pack in the format before ADR 0012, once it
//!   was written and verified. It is never offered for install: it is the
//!   input of the conversion that follows ([`crate::build_output`]), and is
//!   removed once that succeeds;
//! - `.output.part/` while that conversion writes the current-format
//!   (`FWPACK02`) article pack(s) and the image volume(s) they need;
//! - `output/` once every one of those files was written and verified.
//!   Only then is the job succeeded, and only these files — the whole set,
//!   listed in `job.json` — are offered as its artifacts (REM-002).
//!
//! A *series input* job (created for an official series, whose many jobs
//! one `wiki-pack convert-v2` run turns into signed packs) stops at the
//! verified `pack.wpack`: it succeeds with no artifacts, and offers that
//! pack only as conversion input ([`BuildJob::series_input_pack`]).
//!
//! Once a job is done, its `images/` download cache is only dead weight:
//! the packs hold every image they need. [`BuildJob::clean_images`]
//! reclaims it (REM-013.3), only for a succeeded job whose packs verify in
//! full, never for a job marked [`BuildJob::keep_images`], and never the
//! bytes another job shares (see [`ImageCleanup`]).
//!
//! A run that stops (cancelled, failed, or the process killed) leaves the
//! job recoverable: the next run removes anything half-written, keeps the
//! downloads and starts again from the dump member; if the built pack was
//! already verified, it only converts it again.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::pack_build::{
    build_pack_with, BuildControl, BuildProgress, BuildReport, MapSources, PackDefinition,
};
use crate::public_dump_pack::DumpPackError;
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;

pub const JOB_SCHEMA: u32 = 1;
const JOB_FILE: &str = "job.json";
const LOG_FILE: &str = "log.jsonl";
const CANCEL_FILE: &str = "cancel";
const IMAGES_DIR: &str = "images";
const WORK_DIR: &str = "work";
/// The member's selection and finished articles, kept between attempts.
const RESUME_DIR: &str = "resume";
/// The image cache while a cleanup deletes it; see [`BuildJob::clean_images`].
const REMOVING_IMAGES: &str = ".images.removing";
const PARTIAL_PACK: &str = "pack.wpack.part";
const PACK: &str = "pack.wpack";
const PARTIAL_OUTPUT: &str = ".output.part";
const OUTPUT: &str = "output";
/// A running job with no progress for this long is treated as interrupted.
pub const STALE_AFTER: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Created, never run.
    Queued,
    /// A run is (or was, if its process died) in progress.
    Running,
    /// Stopped on request; can be run again.
    Cancelled,
    /// A run failed; can be run again.
    Failed,
    /// Every artifact in `output/` was written and verified.
    Succeeded,
}

pub use crate::build_output::BuildOutput as JobOutput;

/// One verified file of a succeeded job, where it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Artifact {
    pub path: PathBuf,
    #[serde(flatten)]
    pub output: JobOutput,
}

/// A succeeded job's artifacts: every file, image volumes first, so that
/// installing them in order never leaves an article pack waiting for its
/// images. All of them are needed; none is offered alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ArtifactSet {
    pub files: Vec<Artifact>,
}

impl ArtifactSet {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.output.bytes).sum()
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|file| file.path.clone()).collect()
    }
}

/// REM-013.3: the receipt of a completed job's image-cache cleanup, kept in
/// `job.json`. Measured before anything is deleted, so an interrupted
/// cleanup that is finished later still reports what it reclaimed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageCleanup {
    /// Bytes freed: files only this job's cache held.
    pub reclaimed_bytes: u64,
    /// Files whose bytes were freed.
    pub files_removed: u64,
    /// Entries that shared bytes with something outside this cache (a hard
    /// link another job or the registry still holds, or a symlink). Only
    /// this cache's name for them was removed (a symlinked cache directory
    /// is left alone); their bytes stay and are not counted as reclaimed.
    pub shared_entries_kept: u64,
    /// Seconds since 1970 when the cleanup was recorded.
    pub at: u64,
}

/// What [`BuildJob::clean_images`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageCleanupResult {
    /// The cache was removed now.
    Cleaned(ImageCleanup),
    /// An earlier cleanup already did it (any interrupted removal is now
    /// finished); its receipt.
    AlreadyClean(ImageCleanup),
    /// The job is marked to keep its images; nothing was touched.
    Kept,
}

/// What `job.json` holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRecord {
    pub schema: u32,
    pub job_id: String,
    pub definition: PackDefinition,
    /// The imported dump member the job reads.
    pub member: PathBuf,
    pub state: JobState,
    /// The current or last stage, in words.
    pub stage: String,
    pub articles_done: usize,
    pub articles_total: usize,
    /// Bytes the current or last run downloaded so far (PUI-004).
    #[serde(default)]
    pub downloaded_bytes: u64,
    /// Runs started so far.
    pub attempts: u32,
    pub created_at: u64,
    /// Last change, seconds since 1970; also the running job's heartbeat.
    pub updated_at: u64,
    /// Why the last run failed.
    pub error: Option<String>,
    /// The report of the successful run.
    pub report: Option<BuildReport>,
    /// The artifact set, once the job succeeded (REM-002). Empty for a job
    /// that succeeded before artifacts were converted; running it again
    /// converts its built pack.
    #[serde(default)]
    pub outputs: Vec<JobOutput>,
    /// The report of a build whose `pack.wpack` was verified but not yet
    /// converted: a run that stopped during conversion only converts again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built: Option<BuildReport>,
    /// Built as input for an official series conversion: the job stops at
    /// the verified `pack.wpack` and offers nothing to install.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub series_input: bool,
    /// The owner expects to rebuild from this job: its image cache is never
    /// cleaned automatically, and [`BuildJob::clean_images`] refuses.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keep_images: bool,
    /// The receipt of the image-cache cleanup, once done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_cleanup: Option<ImageCleanup>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum JobError {
    InvalidRequest(String),
    Io(String),
    /// Another run seems to be in progress (progress within
    /// [`STALE_AFTER`]); pass a takeover to run anyway.
    Busy {
        seconds_since_progress: u64,
    },
    /// The job already produced its pack.
    AlreadySucceeded,
    /// The run stopped; the job records why and can be run again.
    Build(String),
    Cancelled,
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRequest(why) => write!(f, "{why}"),
            Self::Io(why) => write!(f, "job files: {why}"),
            Self::Busy {
                seconds_since_progress,
            } => write!(
                f,
                "the job is running (last progress {seconds_since_progress} s ago); \
                 use --takeover if its process is gone"
            ),
            Self::AlreadySucceeded => write!(f, "the job already built its pack"),
            Self::Build(why) => write!(f, "the build stopped: {why}"),
            Self::Cancelled => write!(f, "the build was cancelled"),
        }
    }
}

fn io(error: impl std::fmt::Display) -> JobError {
    JobError::Io(error.to_string())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether a run may start on a job that says it is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takeover {
    /// Only if it made no progress for [`STALE_AFTER`].
    IfStale,
    /// Always: the caller knows the other process is gone.
    Force,
}

/// Add up what removing the cache at `dir` frees: regular files nobody else
/// links to. Hard-linked files and symlinks share bytes with something
/// outside the cache and free nothing.
fn measure_cache(dir: &Path, cleanup: &mut ImageCleanup) -> std::io::Result<()> {
    let entries = match fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        other => other?,
    };
    for entry in entries {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.is_dir() {
            measure_cache(&entry.path(), cleanup)?;
        } else if meta.is_file() && link_count(&meta) <= 1 {
            cleanup.reclaimed_bytes += meta.len();
            cleanup.files_removed += 1;
        } else {
            cleanup.shared_entries_kept += 1;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn link_count(meta: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

#[cfg(not(unix))]
fn link_count(_: &fs::Metadata) -> u64 {
    1
}

/// One durable build job.
pub struct BuildJob {
    dir: PathBuf,
}

impl BuildJob {
    /// Create job `job_id` under `jobs_root` for `definition`, reading the
    /// imported member at `member`. The job directory must not exist.
    pub fn create(
        jobs_root: &Path,
        job_id: &str,
        definition: &PackDefinition,
        member: &Path,
    ) -> Result<Self, JobError> {
        Self::create_with(jobs_root, job_id, definition, member, false)
    }

    /// Like [`Self::create`], for a series-input job: it stops at the
    /// verified built pack, the input of an official series conversion,
    /// and offers nothing to install.
    pub fn create_series_input(
        jobs_root: &Path,
        job_id: &str,
        definition: &PackDefinition,
        member: &Path,
    ) -> Result<Self, JobError> {
        Self::create_with(jobs_root, job_id, definition, member, true)
    }

    fn create_with(
        jobs_root: &Path,
        job_id: &str,
        definition: &PackDefinition,
        member: &Path,
        series_input: bool,
    ) -> Result<Self, JobError> {
        definition
            .validate()
            .map_err(|e| JobError::InvalidRequest(e.to_string()))?;
        let valid_id = !job_id.is_empty()
            && job_id.len() <= 64
            && job_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            && job_id.as_bytes()[0].is_ascii_alphanumeric();
        if !valid_id {
            return Err(JobError::InvalidRequest(
                "job id must be 1-64 lowercase letters, digits, - or _".into(),
            ));
        }
        if member.file_name().and_then(|n| n.to_str()) != Some(definition.source.member.as_str())
            || !member.is_file()
        {
            return Err(JobError::InvalidRequest(format!(
                "{} is not the imported member {}",
                member.display(),
                definition.source.member
            )));
        }
        let member = member.canonicalize().map_err(io)?;
        fs::create_dir_all(jobs_root).map_err(io)?;
        let dir = jobs_root.join(job_id);
        fs::create_dir(&dir)
            .map_err(|e| JobError::InvalidRequest(format!("{}: {e}", dir.display())))?;
        let time = now();
        let job = Self { dir };
        job.save(&JobRecord {
            schema: JOB_SCHEMA,
            job_id: job_id.to_owned(),
            definition: definition.clone(),
            member,
            state: JobState::Queued,
            stage: "queued".into(),
            articles_done: 0,
            articles_total: definition.titles().len(),
            downloaded_bytes: 0,
            attempts: 0,
            created_at: time,
            updated_at: time,
            error: None,
            report: None,
            outputs: Vec::new(),
            built: None,
            series_input,
            keep_images: false,
            image_cleanup: None,
        })?;
        job.log(
            "created",
            &serde_json::json!({ "definition_sha256": definition.sha256() }),
        );
        Ok(job)
    }

    /// Open an existing job directory.
    pub fn open(dir: &Path) -> Result<Self, JobError> {
        let job = Self {
            dir: dir.to_owned(),
        };
        job.record()?;
        Ok(job)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The job as last saved.
    pub fn record(&self) -> Result<JobRecord, JobError> {
        let bytes = fs::read(self.dir.join(JOB_FILE)).map_err(io)?;
        let record: JobRecord = serde_json::from_slice(&bytes)
            .map_err(|e| JobError::Io(format!("{JOB_FILE} is damaged: {e}")))?;
        if record.schema != JOB_SCHEMA {
            return Err(JobError::InvalidRequest(format!(
                "job schema {} is not supported",
                record.schema
            )));
        }
        Ok(record)
    }

    /// Whether the job says it is running but made no progress for
    /// [`STALE_AFTER`]: its process was most likely killed.
    pub fn interrupted(record: &JobRecord) -> bool {
        record.state == JobState::Running
            && now().saturating_sub(record.updated_at) >= STALE_AFTER.as_secs()
    }

    /// The finished artifact set: only after a successful run, and only
    /// if every file is still there, has its recorded size and digest, and
    /// verifies in full. Never a partial or legacy-format pack.
    pub fn artifacts(&self) -> Result<Option<ArtifactSet>, JobError> {
        let record = self.record()?;
        if record.state != JobState::Succeeded || record.outputs.is_empty() {
            return Ok(None);
        }
        let mut files = Vec::new();
        for output in &record.outputs {
            let path = self.dir.join(OUTPUT).join(&output.file);
            if !Self::output_intact(&path, output) {
                return Ok(None);
            }
            files.push(Artifact {
                path,
                output: output.clone(),
            });
        }
        Ok(Some(ArtifactSet { files }))
    }

    fn output_intact(path: &Path, output: &JobOutput) -> bool {
        crate::build_output::intact(path, output)
    }

    /// Convert the verified built pack into `output/` (through
    /// `.output.part/`, every file verified first).
    fn convert_built(&self, definition: &PackDefinition) -> Result<Vec<JobOutput>, JobError> {
        let output = self.dir.join(OUTPUT);
        match fs::remove_dir_all(&output) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
            _ => {}
        }
        crate::build_output::complete(definition, &self.dir.join(PACK), &output)
            .map_err(JobError::Build)
    }

    /// Mark (or unmark) the job as one whose images are kept: no automatic
    /// or explicit cleanup removes its download cache while marked.
    pub fn keep_images(&self, keep: bool) -> Result<(), JobError> {
        let mut record = self.record()?;
        if record.keep_images != keep {
            record.keep_images = keep;
            record.updated_at = now();
            self.save(&record)?;
            self.log("keep images", &serde_json::json!({ "keep": keep }));
        }
        Ok(())
    }

    /// REM-013.3: reclaim the image download cache of a finished job.
    ///
    /// "Installed and verified" is what the builder can itself check: the
    /// job succeeded and its packs verify in full (the artifact set, or a
    /// series-input job's built pack), and the operator asked for it
    /// (`job clean`) or the set was exported and re-verified. A job that is
    /// not complete keeps its cache: retry and resume need it. A job marked
    /// [`Self::keep_images`] keeps it too. Bytes shared with anything
    /// outside this cache are never freed ([`ImageCleanup`]).
    ///
    /// Crash-safe: the measurement is saved, the cache is renamed away in
    /// one step, then deleted. The job stays valid throughout (its packs do
    /// not depend on the cache); calling this again finishes a removal that
    /// was interrupted.
    pub fn clean_images(&self) -> Result<ImageCleanupResult, JobError> {
        let mut record = self.record()?;
        if record.keep_images {
            return Ok(ImageCleanupResult::Kept);
        }
        if record.state != JobState::Succeeded {
            return Err(JobError::InvalidRequest(format!(
                "the job is not finished ({:?}); its image cache is what a retry or resume reuses",
                record.state
            )));
        }
        let verified = if record.series_input {
            self.series_input_pack()?.is_some()
        } else {
            self.artifacts()?.is_some()
        };
        if !verified {
            return Err(JobError::InvalidRequest(
                "the job's packs do not verify; its image cache is kept for a rebuild".into(),
            ));
        }
        let images = self.dir.join(IMAGES_DIR);
        let removing = self.dir.join(REMOVING_IMAGES);
        // Finish a removal an earlier call left half done.
        let leftover = fs::symlink_metadata(&removing).is_ok();
        if leftover {
            fs::remove_dir_all(&removing).map_err(io)?;
        }
        if let Some(done) = record.image_cleanup {
            if leftover || fs::symlink_metadata(&images).is_err() {
                return Ok(ImageCleanupResult::AlreadyClean(done));
            }
        }
        let mut cleanup = ImageCleanup {
            at: now(),
            ..ImageCleanup::default()
        };
        let linked = fs::symlink_metadata(&images)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false);
        if linked {
            // The cache is another place's directory: leave it alone.
            cleanup.shared_entries_kept = 1;
        } else {
            measure_cache(&images, &mut cleanup).map_err(io)?;
        }
        record.image_cleanup = Some(cleanup);
        record.updated_at = now();
        self.save(&record)?;
        if !linked && fs::symlink_metadata(&images).is_ok() {
            fs::rename(&images, &removing).map_err(io)?;
            fs::remove_dir_all(&removing).map_err(io)?;
        }
        if let Ok(dir) = File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        self.log("images cleaned", &serde_json::json!({ "cleanup": cleanup }));
        Ok(ImageCleanupResult::Cleaned(cleanup))
    }

    /// A succeeded job's packs verified and exported: clean its images
    /// unless it is marked to keep them. A failure only keeps the cache.
    pub fn clean_images_after_export(&self) -> Option<ImageCleanup> {
        match self.clean_images() {
            Ok(ImageCleanupResult::Cleaned(done) | ImageCleanupResult::AlreadyClean(done)) => {
                Some(done)
            }
            Ok(ImageCleanupResult::Kept) => None,
            Err(error) => {
                self.log(
                    "image cleanup skipped",
                    &serde_json::json!({ "why": error.to_string() }),
                );
                None
            }
        }
    }

    /// A succeeded series-input job's verified built pack, the input of the
    /// series conversion. `None` for any other job: it is never installed.
    pub fn series_input_pack(&self) -> Result<Option<PathBuf>, JobError> {
        let record = self.record()?;
        Ok(
            (record.series_input
                && record.state == JobState::Succeeded
                && self.built_pack_intact())
            .then(|| self.dir.join(PACK)),
        )
    }

    /// Whether `pack.wpack` is there and verifies: a built pack waiting to
    /// be converted.
    fn built_pack_intact(&self) -> bool {
        let Ok(file) = File::open(self.dir.join(PACK)) else {
            return false;
        };
        wiki_pack_format::container::verify_container(&mut std::io::BufReader::new(file)).is_ok()
    }

    /// Decode the dump member that `jobs` share once, and keep each job's
    /// selection for its first run (PACK-005): a series has several packs
    /// per member, and each build would otherwise decode it again. Jobs
    /// that already succeeded are skipped; a running job is refused.
    /// Returns how many jobs were prepared.
    pub fn prepare(
        jobs: &[BuildJob],
        progress: &mut dyn FnMut(BuildProgress),
    ) -> Result<usize, JobError> {
        let mut records = Vec::new();
        for job in jobs {
            let record = job.record()?;
            match record.state {
                JobState::Succeeded => continue,
                JobState::Running => {
                    return Err(JobError::InvalidRequest(format!(
                        "{} is running",
                        record.job_id
                    )))
                }
                _ => records.push((job, record)),
            }
        }
        let Some((_, first)) = records.first() else {
            return Ok(0);
        };
        let member = first.member.clone();
        if let Some((_, other)) = records.iter().find(|(_, r)| r.member != member) {
            return Err(JobError::InvalidRequest(format!(
                "{} reads {}, not {}",
                other.job_id,
                other.member.display(),
                member.display()
            )));
        }
        let dirs: Vec<PathBuf> = records
            .iter()
            .map(|(job, _)| job.dir.join(RESUME_DIR))
            .collect();
        let pairs: Vec<(&PackDefinition, &Path)> = records
            .iter()
            .zip(&dirs)
            .map(|((_, record), dir)| (&record.definition, dir.as_path()))
            .collect();
        crate::pack_build::preselect_member(&pairs, &member, true, progress)
            .map_err(|e| JobError::Build(e.to_string()))?;
        for (job, _) in &records {
            job.log("prepared", &serde_json::json!({ "member": member }));
        }
        Ok(records.len())
    }

    /// Ask a running build to stop at its next step (another process may
    /// be running it). A job that is not running is marked cancelled.
    pub fn cancel(&self) -> Result<(), JobError> {
        File::create(self.dir.join(CANCEL_FILE)).map_err(io)?;
        let mut record = self.record()?;
        if matches!(record.state, JobState::Queued | JobState::Failed) {
            record.state = JobState::Cancelled;
            record.stage = "cancelled".into();
            record.updated_at = now();
            self.save(&record)?;
        }
        self.log("cancel requested", &serde_json::json!({}));
        Ok(())
    }

    fn cancel_requested(&self) -> bool {
        self.dir.join(CANCEL_FILE).exists()
    }

    /// Replace `job.json` atomically: a crash leaves the old or new record.
    fn save(&self, record: &JobRecord) -> Result<(), JobError> {
        let bytes = serde_json::to_vec_pretty(record).map_err(io)?;
        let partial = self.dir.join(format!("{JOB_FILE}.part"));
        let mut file = File::create(&partial).map_err(io)?;
        file.write_all(&bytes).map_err(io)?;
        file.sync_all().map_err(io)?;
        fs::rename(&partial, self.dir.join(JOB_FILE)).map_err(io)
    }

    /// Append one diagnostic line. Logging never stops a build.
    fn log(&self, event: &str, detail: &serde_json::Value) {
        let line = serde_json::json!({ "time": now(), "event": event, "detail": detail });
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(LOG_FILE))
        {
            let _ = writeln!(file, "{line}");
        }
    }

    /// The diagnostic log, one JSON value per line.
    pub fn log_lines(&self) -> Vec<serde_json::Value> {
        fs::read_to_string(self.dir.join(LOG_FILE))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Run (or resume) the build. Downloads a previous run verified are
    /// reused; anything it half-wrote is removed first; a built pack that
    /// was verified is only converted again. On success the artifact set is
    /// at [`Self::artifacts`]; otherwise the job records why and can be run
    /// again.
    pub fn run<T>(
        &self,
        transport: &mut T,
        maps: &MapSources<'_>,
        takeover: Takeover,
        progress: &mut dyn FnMut(BuildProgress),
    ) -> Result<BuildReport, JobError>
    where
        T: MediaWikiTransport + MediaFileTransport,
        <T as MediaWikiTransport>::Error: std::fmt::Debug,
        <T as MediaFileTransport>::Error: std::fmt::Debug,
    {
        let mut record = self.record()?;
        match record.state {
            // A job that succeeded before artifacts were converted (no
            // outputs) runs again to convert or rebuild.
            JobState::Succeeded if record.series_input || !record.outputs.is_empty() => {
                return Err(JobError::AlreadySucceeded)
            }
            JobState::Running if takeover == Takeover::IfStale && !Self::interrupted(&record) => {
                return Err(JobError::Busy {
                    seconds_since_progress: now().saturating_sub(record.updated_at),
                })
            }
            JobState::Running => self.log("resuming an interrupted run", &serde_json::json!({})),
            _ => {}
        }
        // A cancel request belongs to the run it stopped.
        let _ = fs::remove_file(self.dir.join(CANCEL_FILE));
        // A legacy succeeded job's report stands for its built pack.
        let earlier = record.built.take().or_else(|| {
            (record.state == JobState::Succeeded)
                .then(|| record.report.take())
                .flatten()
        });
        let built = earlier.filter(|_| self.built_pack_intact());
        self.discard_partial(built.is_none())?;
        record.state = JobState::Running;
        record.stage = "starting".into();
        record.attempts += 1;
        record.error = None;
        record.report = None;
        record.outputs = Vec::new();
        record.built = built.clone();
        if built.is_none() {
            record.articles_done = 0;
            record.downloaded_bytes = 0;
        }
        record.updated_at = now();
        self.save(&record)?;
        let cached =
            crate::public_dump_pack::DumpMediaStore::open_cache(&self.dir.join(IMAGES_DIR))
                .map(|store| store.cached_downloads())
                .unwrap_or(0);
        self.log(
            "run started",
            &serde_json::json!({ "attempt": record.attempts, "cached_downloads": cached }),
        );
        let definition = record.definition.clone();
        let report = match built {
            Some(report) => {
                self.log("converting the pack built earlier", &serde_json::json!({}));
                report
            }
            None => match self.build(&mut record, transport, maps, progress) {
                Ok(report) => report,
                Err(error) => return Err(self.stopped(&mut record, error)),
            },
        };
        if record.series_input {
            record.state = JobState::Succeeded;
            record.stage = "done".into();
            record.report = record.built.take();
            record.updated_at = now();
            self.save(&record)?;
            self.log(
                "succeeded",
                &serde_json::json!({ "report": report, "series_input": true }),
            );
            return Ok(report);
        }
        record.stage = "converting to the current pack format".into();
        record.updated_at = now();
        self.save(&record)?;
        let outputs = match self.convert_built(&definition) {
            Ok(outputs) => outputs,
            Err(error) => {
                let _ = fs::remove_dir_all(self.dir.join(PARTIAL_OUTPUT));
                return Err(self.stopped(&mut record, error));
            }
        };
        let installed = match crate::build_output::installed_bytes(&self.dir.join(OUTPUT), &outputs)
        {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = fs::remove_dir_all(self.dir.join(OUTPUT));
                return Err(self.stopped(&mut record, JobError::Build(error)));
            }
        };
        // The set is verified and published: the built pack was its input.
        fs::remove_file(self.dir.join(PACK)).map_err(io)?;
        let mut report = report;
        report.pack_bytes = outputs.iter().map(|output| output.bytes).sum();
        report.installed_bytes = installed;
        record.state = JobState::Succeeded;
        record.stage = "done".into();
        record.downloaded_bytes = report.downloaded_bytes;
        record.report = Some(report.clone());
        record.built = None;
        record.outputs = outputs;
        record.updated_at = now();
        self.save(&record)?;
        self.log(
            "succeeded",
            &serde_json::json!({ "report": report, "outputs": record.outputs }),
        );
        Ok(report)
    }

    /// Build and verify `pack.wpack` from the dump member, recording its
    /// report in `record.built`.
    fn build<T>(
        &self,
        record: &mut JobRecord,
        transport: &mut T,
        maps: &MapSources<'_>,
        progress: &mut dyn FnMut(BuildProgress),
    ) -> Result<BuildReport, JobError>
    where
        T: MediaWikiTransport + MediaFileTransport,
        <T as MediaWikiTransport>::Error: std::fmt::Debug,
        <T as MediaFileTransport>::Error: std::fmt::Debug,
    {
        let images = self.dir.join(IMAGES_DIR);
        let definition = record.definition.clone();
        let member = record.member.clone();
        let cancelled = || self.cancel_requested();
        let report = build_pack_with(
            &definition,
            &member,
            &self.dir.join(WORK_DIR),
            &self.dir.join(PARTIAL_PACK),
            transport,
            maps,
            &mut |step| {
                match &step {
                    BuildProgress::ResolvingTopic { table, pass } => {
                        record.stage = format!("choosing articles: reading {table} (pass {pass})");
                    }
                    BuildProgress::ReadingSource {
                        compressed_bytes,
                        read_bytes,
                    } => {
                        record.stage = format!(
                            "reading the dump: {} of {} MB",
                            read_bytes / 1_000_000,
                            compressed_bytes / 1_000_000
                        );
                    }
                    BuildProgress::Article {
                        done,
                        total,
                        title,
                        downloaded_bytes,
                    } => {
                        record.stage = format!("article {done} of {total}: {title}");
                        record.articles_done = done.saturating_sub(1);
                        record.articles_total = *total;
                        record.downloaded_bytes = *downloaded_bytes;
                    }
                    BuildProgress::Maps => record.stage = "drawing maps".into(),
                    BuildProgress::Writing => {
                        record.articles_done = record.articles_total;
                        record.stage = "writing and verifying the pack".into();
                    }
                }
                record.updated_at = now();
                // The heartbeat; a failed save only loses progress display.
                let _ = self.save(record);
                progress(step);
            },
            &BuildControl {
                image_cache: Some(&images),
                resume: Some(&self.dir.join(RESUME_DIR)),
                cancelled: &cancelled,
                leave_out_unavailable: true,
            },
        )
        .map_err(|error| match error {
            DumpPackError::Cancelled => JobError::Cancelled,
            other => JobError::Build(other.to_string()),
        })?;
        // Kept under its final name only after verification.
        fs::rename(self.dir.join(PARTIAL_PACK), self.dir.join(PACK)).map_err(io)?;
        if let Ok(dir) = File::open(&self.dir) {
            let _ = dir.sync_all();
        }
        let _ = fs::remove_dir_all(self.dir.join(WORK_DIR));
        // The built pack is verified: nothing is left to resume.
        let _ = fs::remove_dir_all(self.dir.join(RESUME_DIR));
        record.built = Some(report.clone());
        record.downloaded_bytes = report.downloaded_bytes;
        record.updated_at = now();
        self.save(record)?;
        self.log("built", &serde_json::json!({ "articles": report.articles }));
        Ok(report)
    }

    /// Record why a run stopped and remove what it half-wrote.
    fn stopped(&self, record: &mut JobRecord, error: JobError) -> JobError {
        let cancelled = error == JobError::Cancelled;
        if let Err(cleanup) = self.discard_partial(false) {
            return cleanup;
        }
        record.state = if cancelled {
            JobState::Cancelled
        } else {
            JobState::Failed
        };
        record.stage = if cancelled { "cancelled" } else { "failed" }.into();
        // The build's own words, as the CLI's direct build reports them.
        let why = match &error {
            JobError::Build(why) => why.clone(),
            other => other.to_string(),
        };
        record.error = (!cancelled).then(|| why.clone());
        record.updated_at = now();
        if let Err(save) = self.save(record) {
            return save;
        }
        self.log(
            if cancelled { "cancelled" } else { "failed" },
            &serde_json::json!({ "error": why }),
        );
        error
    }

    /// Remove what an unfinished run wrote; keep the download cache and,
    /// unless `built_too`, a verified built pack.
    fn discard_partial(&self, built_too: bool) -> Result<(), JobError> {
        let mut files = vec![PARTIAL_PACK];
        if built_too {
            files.push(PACK);
        }
        for name in files {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
                _ => {}
            }
        }
        for name in [WORK_DIR, PARTIAL_OUTPUT, OUTPUT] {
            match fs::remove_dir_all(self.dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
                _ => {}
            }
        }
        Ok(())
    }
}
