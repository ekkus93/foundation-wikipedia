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
//! - `pack.wpack` only once the pack was written and verified. Nothing
//!   else is ever offered as the job's artifact.
//!
//! A run that stops (cancelled, failed, or the process killed) leaves the
//! job recoverable: the next run removes the half-written pack, keeps the
//! downloads and starts again from the dump member.

use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Write};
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
const PARTIAL_PACK: &str = "pack.wpack.part";
const PACK: &str = "pack.wpack";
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
    /// `pack.wpack` was written and verified.
    Succeeded,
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

    /// The finished pack: only after a successful run, and only if the
    /// file is still there and verifies. Never a partial pack.
    pub fn artifact(&self) -> Result<Option<PathBuf>, JobError> {
        if self.record()?.state != JobState::Succeeded {
            return Ok(None);
        }
        let path = self.dir.join(PACK);
        let Ok(bytes) = fs::read(&path) else {
            return Ok(None);
        };
        Ok(
            wiki_pack_format::container::verify_container(&mut Cursor::new(&bytes))
                .is_ok()
                .then_some(path),
        )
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
    /// reused; anything it half-wrote is removed first. On success the pack
    /// is at [`Self::artifact`]; otherwise the job records why and can be
    /// run again.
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
            JobState::Succeeded => return Err(JobError::AlreadySucceeded),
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
        self.discard_partial()?;
        record.state = JobState::Running;
        record.stage = "starting".into();
        record.attempts += 1;
        record.error = None;
        record.articles_done = 0;
        record.downloaded_bytes = 0;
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

        let images = self.dir.join(IMAGES_DIR);
        let definition = record.definition.clone();
        let member = record.member.clone();
        let cancelled = || self.cancel_requested();
        let result = build_pack_with(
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
                let _ = self.save(&record);
                progress(step);
            },
            &BuildControl {
                image_cache: Some(&images),
                resume: Some(&self.dir.join(RESUME_DIR)),
                cancelled: &cancelled,
                leave_out_unavailable: true,
            },
        );
        match result {
            Ok(report) => {
                // Publish under the final name only after verification.
                fs::rename(self.dir.join(PARTIAL_PACK), self.dir.join(PACK)).map_err(io)?;
                if let Ok(dir) = File::open(&self.dir) {
                    let _ = dir.sync_all();
                }
                let _ = fs::remove_dir_all(self.dir.join(WORK_DIR));
                // The pack is verified and published: nothing to resume.
                let _ = fs::remove_dir_all(self.dir.join(RESUME_DIR));
                record.state = JobState::Succeeded;
                record.stage = "done".into();
                record.downloaded_bytes = report.downloaded_bytes;
                record.report = Some(report.clone());
                record.updated_at = now();
                self.save(&record)?;
                self.log(
                    "succeeded",
                    &serde_json::to_value(&report).unwrap_or_default(),
                );
                Ok(report)
            }
            Err(error) => {
                let cancelled = matches!(error, DumpPackError::Cancelled);
                self.discard_partial()?;
                record.state = if cancelled {
                    JobState::Cancelled
                } else {
                    JobState::Failed
                };
                record.stage = if cancelled { "cancelled" } else { "failed" }.into();
                record.error = (!cancelled).then(|| error.to_string());
                record.updated_at = now();
                self.save(&record)?;
                self.log(
                    if cancelled { "cancelled" } else { "failed" },
                    &serde_json::json!({ "error": error.to_string() }),
                );
                Err(if cancelled {
                    JobError::Cancelled
                } else {
                    JobError::Build(error.to_string())
                })
            }
        }
    }

    /// Remove what an unfinished run wrote; keep the download cache.
    fn discard_partial(&self) -> Result<(), JobError> {
        for name in [PARTIAL_PACK, PACK] {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(e)),
                _ => {}
            }
        }
        match fs::remove_dir_all(self.dir.join(WORK_DIR)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(e)),
            _ => Ok(()),
        }
    }
}
