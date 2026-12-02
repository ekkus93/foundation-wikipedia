//! PUI-001: the Pack Builder's workspace, shared by the desktop app and the
//! `wiki-pack` CLI, so both see the same imported sources, saved
//! definitions and build jobs.
//!
//! ```text
//! <root>/sources/<project>-<generation>/<member>.xml.bz2
//! <root>/sources/<project>-<generation>/source.json
//! <root>/definitions/<definition-id>.json
//! <root>/jobs/<job-id>/            (PACK-006 build jobs)
//! ```
//!
//! An imported dump member is copied and hashed in one pass and published
//! only if it matches the SHA-256 a definition pins; `source.json` records
//! what was checked and when. Nothing here downloads anything.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build_job::{BuildJob, JobRecord, JobState};
use crate::pack_build::{BuildReport, PackDefinition};

const SOURCES: &str = "sources";
const DEFINITIONS: &str = "definitions";
const JOBS: &str = "jobs";
const SOURCE_FILE: &str = "source.json";
const SOURCE_SCHEMA: u32 = 1;
/// Most entries listed in each part of the workspace.
pub const MAX_LISTED: usize = 1000;
/// Largest definition file read.
const MAX_DEFINITION_BYTES: u64 = 4 * 1024 * 1024;

/// One imported dump member, as `source.json` records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRecord {
    pub schema: u32,
    pub project: String,
    /// Dump generation date, `YYYY-MM-DD`.
    pub generation: String,
    pub inventory_sha256: String,
    pub member: String,
    pub member_sha256: String,
    pub bytes: u64,
    /// Seconds since the Unix epoch.
    pub imported_at: u64,
    /// When the bytes were last re-hashed and matched.
    pub verified_at: u64,
}

/// An imported source and whether its file is still there at its size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceInfo {
    /// `<project>-<generation>`.
    pub id: String,
    pub record: SourceRecord,
    /// The member file exists with the recorded size (not re-hashed).
    pub present: bool,
}

/// A saved definition, or why a file in `definitions/` is not one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DefinitionInfo {
    pub file: String,
    pub definition: Option<PackDefinition>,
    pub sha256: Option<String>,
    pub titles: usize,
    /// The source it pins is imported (present at its size).
    pub source_imported: bool,
    pub problem: Option<String>,
}

/// A build job and its result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct JobInfo {
    pub job_id: String,
    pub definition_id: Option<String>,
    pub pack_id: Option<String>,
    pub state: Option<JobState>,
    /// Says running but made no progress for a long time.
    pub interrupted: bool,
    pub stage: Option<String>,
    pub articles_done: usize,
    pub articles_total: usize,
    pub updated_at: u64,
    pub error: Option<String>,
    pub report: Option<BuildReport>,
    /// The verified finished pack, if any.
    pub artifact: Option<PathBuf>,
    pub artifact_bytes: Option<u64>,
    pub problem: Option<String>,
}

/// Bytes each part of the workspace uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WorkspaceStorage {
    pub sources_bytes: u64,
    pub jobs_bytes: u64,
    pub definitions_bytes: u64,
}

#[derive(Debug)]
pub enum WorkspaceError {
    Io(io::Error),
    Invalid(String),
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Invalid(reason) => write!(f, "{reason}"),
        }
    }
}

impl From<io::Error> for WorkspaceError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

fn private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = path.with_extension("part");
    {
        let mut file = File::create(&partial)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&partial, path)
}

/// Sum regular-file sizes under `path` without following links, visiting
/// at most `budget` entries.
fn tree_bytes(path: &Path, budget: &mut usize) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        total += tree_bytes(&entry.path(), budget);
    }
    total
}

/// Hash `input` while copying it to `out`, calling `progress` with bytes
/// copied so far.
fn copy_hashing(
    input: &mut impl Read,
    out: &mut File,
    progress: &mut dyn FnMut(u64),
) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut copied = 0u64;
    loop {
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        out.write_all(&buffer[..read])?;
        copied += read as u64;
        progress(copied);
    }
    out.sync_all()?;
    Ok((format!("{:x}", hasher.finalize()), copied))
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// Open (creating if needed) a workspace.
    pub fn open(root: &Path) -> Result<Self, WorkspaceError> {
        for dir in [SOURCES, DEFINITIONS, JOBS] {
            private_dir(&root.join(dir))?;
        }
        Ok(Self {
            root: root.to_owned(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn jobs_root(&self) -> PathBuf {
        self.root.join(JOBS)
    }

    fn source_id(project: &str, generation: &str) -> String {
        format!("{project}-{generation}")
    }

    /// Where `definition`'s dump member is (or would be) imported.
    pub fn member_path(&self, definition: &PackDefinition) -> PathBuf {
        self.root
            .join(SOURCES)
            .join(Self::source_id(
                &definition.project,
                &definition.source.generation,
            ))
            .join(&definition.source.member)
    }

    /// Copy a downloaded dump member into the workspace, checking it
    /// against the SHA-256 `definition` pins. Nothing is published unless it
    /// matches. An identical source already imported is kept as it is.
    pub fn import_source(
        &self,
        definition: &PackDefinition,
        downloaded: &Path,
        progress: &mut dyn FnMut(u64),
    ) -> Result<SourceInfo, WorkspaceError> {
        definition
            .validate()
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        let id = Self::source_id(&definition.project, &definition.source.generation);
        let dir = self.root.join(SOURCES).join(&id);
        let target = dir.join(&definition.source.member);
        if let Some(existing) = self.source(&id)? {
            if existing.record.member == definition.source.member
                && existing.record.member_sha256 == definition.source.member_sha256
                && existing.present
            {
                return Ok(existing);
            }
            return Err(WorkspaceError::Invalid(format!(
                "a different {id} source is already imported"
            )));
        }
        private_dir(&dir)?;
        let partial = dir.join(format!(".{}.part", definition.source.member));
        let mut input = File::open(downloaded)?;
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&partial)?;
        let result = (|| {
            let (found, bytes) = copy_hashing(&mut input, &mut out, progress)?;
            if found != definition.source.member_sha256 {
                return Err(WorkspaceError::Invalid(format!(
                    "SHA-256 {found} does not match the definition's {}",
                    definition.source.member_sha256
                )));
            }
            fs::rename(&partial, &target)?;
            let time = now();
            let record = SourceRecord {
                schema: SOURCE_SCHEMA,
                project: definition.project.clone(),
                generation: definition.source.generation.clone(),
                inventory_sha256: definition.source.inventory_sha256.clone(),
                member: definition.source.member.clone(),
                member_sha256: definition.source.member_sha256.clone(),
                bytes,
                imported_at: time,
                verified_at: time,
            };
            let json = serde_json::to_vec_pretty(&record)
                .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
            write_atomic(&dir.join(SOURCE_FILE), &json)?;
            Ok(SourceInfo {
                id: id.clone(),
                record,
                present: true,
            })
        })();
        if result.is_err() {
            let _ = fs::remove_file(&partial);
            let _ = fs::remove_dir(&dir);
        }
        result
    }

    fn source(&self, id: &str) -> Result<Option<SourceInfo>, WorkspaceError> {
        let dir = self.root.join(SOURCES).join(id);
        let bytes = match fs::read(dir.join(SOURCE_FILE)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let record: SourceRecord = serde_json::from_slice(&bytes)
            .map_err(|e| WorkspaceError::Invalid(format!("{id}/{SOURCE_FILE}: {e}")))?;
        if record.schema != SOURCE_SCHEMA
            || Self::source_id(&record.project, &record.generation) != id
            || record.member.contains(['/', '\\'])
        {
            return Err(WorkspaceError::Invalid(format!(
                "{id}/{SOURCE_FILE} is damaged"
            )));
        }
        let present = fs::symlink_metadata(dir.join(&record.member))
            .is_ok_and(|meta| meta.is_file() && meta.len() == record.bytes);
        Ok(Some(SourceInfo {
            id: id.to_owned(),
            record,
            present,
        }))
    }

    fn names(&self, dir: &str) -> Result<Vec<String>, WorkspaceError> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.root.join(dir))? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            if names.len() == MAX_LISTED {
                break;
            }
            names.push(name);
        }
        names.sort();
        Ok(names)
    }

    /// Imported sources, newest generation first. A damaged record is an
    /// error, not silently skipped.
    pub fn sources(&self) -> Result<Vec<SourceInfo>, WorkspaceError> {
        let mut sources = Vec::new();
        for name in self.names(SOURCES)? {
            if let Some(source) = self.source(&name)? {
                sources.push(source);
            }
        }
        sources.sort_by(|a, b| {
            (&b.record.generation, &a.record.project)
                .cmp(&(&a.record.generation, &b.record.project))
        });
        Ok(sources)
    }

    /// Re-hash an imported source. Records the time if it matches; returns
    /// whether it does.
    pub fn verify_source(&self, id: &str) -> Result<bool, WorkspaceError> {
        let Some(mut source) = self.source(id)? else {
            return Err(WorkspaceError::Invalid(format!("no source {id}")));
        };
        let dir = self.root.join(SOURCES).join(id);
        let matches = source.present
            && hash_file(&dir.join(&source.record.member))? == source.record.member_sha256;
        if matches {
            source.record.verified_at = now();
            let json = serde_json::to_vec_pretty(&source.record)
                .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
            write_atomic(&dir.join(SOURCE_FILE), &json)?;
        }
        Ok(matches)
    }

    /// Save a definition as `definitions/<definition-id>.json`, replacing
    /// an earlier save of the same ID.
    pub fn save_definition(&self, definition: &PackDefinition) -> Result<PathBuf, WorkspaceError> {
        definition
            .validate()
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        let path = self
            .root
            .join(DEFINITIONS)
            .join(format!("{}.json", definition.definition_id));
        let json = serde_json::to_vec_pretty(definition)
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        write_atomic(&path, &json)?;
        Ok(path)
    }

    /// Read a definition file from anywhere and save it in the workspace.
    pub fn add_definition_file(&self, file: &Path) -> Result<PackDefinition, WorkspaceError> {
        let mut bytes = Vec::new();
        File::open(file)?
            .take(MAX_DEFINITION_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_DEFINITION_BYTES {
            return Err(WorkspaceError::Invalid(
                "the definition file is too large".into(),
            ));
        }
        let definition =
            PackDefinition::parse(&bytes).map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        self.save_definition(&definition)?;
        Ok(definition)
    }

    /// Saved definitions; a file that is not a valid definition is listed
    /// with its problem.
    pub fn definitions(&self) -> Result<Vec<DefinitionInfo>, WorkspaceError> {
        let mut listed = Vec::new();
        for file in self.names(DEFINITIONS)? {
            if !file.ends_with(".json") {
                continue;
            }
            let path = self.root.join(DEFINITIONS).join(&file);
            let parsed = fs::symlink_metadata(&path)
                .map_err(|e| e.to_string())
                .and_then(|meta| {
                    if !meta.is_file() || meta.len() > MAX_DEFINITION_BYTES {
                        return Err("not a definition file".to_owned());
                    }
                    fs::read(&path).map_err(|e| e.to_string())
                })
                .and_then(|bytes| PackDefinition::parse(&bytes).map_err(|e| e.to_string()));
            listed.push(match parsed {
                Ok(definition) => {
                    let source_imported = self
                        .source(&Self::source_id(
                            &definition.project,
                            &definition.source.generation,
                        ))
                        .ok()
                        .flatten()
                        .is_some_and(|source| {
                            source.present
                                && source.record.member_sha256 == definition.source.member_sha256
                        });
                    DefinitionInfo {
                        file,
                        sha256: Some(definition.sha256()),
                        titles: definition.titles().len(),
                        source_imported,
                        problem: None,
                        definition: Some(definition),
                    }
                }
                Err(problem) => DefinitionInfo {
                    file,
                    definition: None,
                    sha256: None,
                    titles: 0,
                    source_imported: false,
                    problem: Some(problem),
                },
            });
        }
        Ok(listed)
    }

    /// Build jobs, most recently updated first; a damaged job is listed
    /// with its problem.
    pub fn jobs(&self) -> Result<Vec<JobInfo>, WorkspaceError> {
        let mut listed = Vec::new();
        for name in self.names(JOBS)? {
            let dir = self.jobs_root().join(&name);
            if !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
                continue;
            }
            let opened = BuildJob::open(&dir).and_then(|job| {
                let record = job.record()?;
                let artifact = job.artifact()?;
                Ok((record, artifact))
            });
            listed.push(match opened {
                Ok((record, artifact)) => job_info(&name, record, artifact),
                Err(error) => JobInfo {
                    job_id: name,
                    definition_id: None,
                    pack_id: None,
                    state: None,
                    interrupted: false,
                    stage: None,
                    articles_done: 0,
                    articles_total: 0,
                    updated_at: 0,
                    error: None,
                    report: None,
                    artifact: None,
                    artifact_bytes: None,
                    problem: Some(error.to_string()),
                },
            });
        }
        listed.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then(a.job_id.cmp(&b.job_id))
        });
        Ok(listed)
    }

    pub fn storage(&self) -> WorkspaceStorage {
        let mut budget = 200_000;
        WorkspaceStorage {
            sources_bytes: tree_bytes(&self.root.join(SOURCES), &mut budget),
            jobs_bytes: tree_bytes(&self.root.join(JOBS), &mut budget),
            definitions_bytes: tree_bytes(&self.root.join(DEFINITIONS), &mut budget),
        }
    }
}

fn job_info(name: &str, record: JobRecord, artifact: Option<PathBuf>) -> JobInfo {
    let artifact_bytes = artifact
        .as_ref()
        .and_then(|path| fs::metadata(path).ok())
        .map(|meta| meta.len());
    JobInfo {
        job_id: name.to_owned(),
        definition_id: Some(record.definition.definition_id.clone()),
        pack_id: Some(record.definition.pack_id.clone()),
        interrupted: BuildJob::interrupted(&record),
        state: Some(record.state),
        stage: Some(record.stage),
        articles_done: record.articles_done,
        articles_total: record.articles_total,
        updated_at: record.updated_at,
        error: record.error,
        report: record.report,
        artifact,
        artifact_bytes,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn dir(label: &str) -> Dir {
        let path = std::env::temp_dir().join(format!(
            "wiki-workspace-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Dir(path)
    }

    /// A definition pinning `member` (any bytes stand in for a dump member).
    fn definition(id: &str, member: &[u8]) -> PackDefinition {
        let json = serde_json::json!({
            "schema": 1, "definition_id": id, "pack_id": id, "name": format!("Test {id}"),
            "project": "simplewiki", "language": "en",
            "source": {
                "generation": "2026-11-01", "inventory_sha256": "1".repeat(64),
                "member": "simplewiki-2026-11-01-p1p1289025.xml.bz2",
                "member_sha256": format!("{:x}", Sha256::digest(member)),
            },
            "include": ["Moon", "Tide"], "exclude": [],
        });
        PackDefinition::parse(json.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn an_imported_source_is_listed_checked_and_found_by_its_definitions() {
        let tmp = dir("import");
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        let member = b"stand-in dump member bytes".to_vec();
        let download = tmp.0.join("download.xml.bz2");
        fs::write(&download, &member).unwrap();
        let science = definition("science", &member);

        // A definition saved before its source is imported says so.
        workspace.save_definition(&science).unwrap();
        let listed = workspace.definitions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].titles, 2);
        assert!(!listed[0].source_imported);
        assert_eq!(listed[0].sha256.as_deref(), Some(science.sha256().as_str()));

        let mut seen = 0;
        let source = workspace
            .import_source(&science, &download, &mut |done| seen = done)
            .unwrap();
        assert_eq!(seen, member.len() as u64);
        assert_eq!(source.id, "simplewiki-2026-11-01");
        assert_eq!(source.record.bytes, member.len() as u64);
        assert!(source.present);
        assert_eq!(fs::read(workspace.member_path(&science)).unwrap(), member);
        assert!(workspace.definitions().unwrap()[0].source_imported);
        assert_eq!(workspace.sources().unwrap(), vec![source.clone()]);
        assert!(workspace.verify_source(&source.id).unwrap());
        // Importing the same source again keeps it.
        workspace
            .import_source(&science, &download, &mut |_| {})
            .unwrap();
        assert_eq!(workspace.sources().unwrap().len(), 1);

        // Damage is found by verification and by the size check.
        fs::write(
            workspace.member_path(&science),
            b"changed bytes of a damaged dump",
        )
        .unwrap();
        assert!(!workspace.verify_source(&source.id).unwrap());
        assert!(!workspace.sources().unwrap()[0].present);
        assert!(!workspace.definitions().unwrap()[0].source_imported);
        let storage = workspace.storage();
        assert!(storage.sources_bytes > 0 && storage.definitions_bytes > 0);
    }

    #[test]
    fn a_source_that_does_not_match_its_definition_is_never_imported() {
        let tmp = dir("mismatch");
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        let download = tmp.0.join("download.xml.bz2");
        fs::write(&download, b"not what the definition pins").unwrap();
        let error = workspace
            .import_source(
                &definition("science", b"other bytes"),
                &download,
                &mut |_| {},
            )
            .unwrap_err();
        assert!(error.to_string().contains("does not match"), "{error}");
        assert!(workspace.sources().unwrap().is_empty());
        assert_eq!(
            fs::read_dir(workspace.root().join(SOURCES))
                .unwrap()
                .count(),
            0,
            "no partial file or empty directory is left"
        );
        // A different member for an already imported generation is refused.
        let member = b"the real member".to_vec();
        fs::write(&download, &member).unwrap();
        workspace
            .import_source(&definition("science", &member), &download, &mut |_| {})
            .unwrap();
        fs::write(&download, b"another member").unwrap();
        assert!(workspace
            .import_source(
                &definition("other", b"another member"),
                &download,
                &mut |_| {}
            )
            .is_err());
    }

    #[test]
    fn bad_definition_files_and_jobs_are_listed_with_their_problem() {
        let tmp = dir("problems");
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        fs::write(
            workspace.root().join(DEFINITIONS).join("broken.json"),
            b"{not json",
        )
        .unwrap();
        fs::write(
            workspace.root().join(DEFINITIONS).join("notes.txt"),
            b"ignored",
        )
        .unwrap();
        let listed = workspace.definitions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].file, "broken.json");
        assert!(listed[0].definition.is_none() && listed[0].problem.is_some());

        let external = tmp.0.join("external.json");
        let member = b"m".to_vec();
        fs::write(
            &external,
            serde_json::to_vec(&definition("from-file", &member)).unwrap(),
        )
        .unwrap();
        assert_eq!(
            workspace
                .add_definition_file(&external)
                .unwrap()
                .definition_id,
            "from-file"
        );
        assert!(workspace
            .definitions()
            .unwrap()
            .iter()
            .any(|info| info.file == "from-file.json" && info.problem.is_none()));

        fs::create_dir_all(workspace.jobs_root().join("broken-job")).unwrap();
        let jobs = workspace.jobs().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].job_id, "broken-job");
        assert!(jobs[0].problem.is_some() && jobs[0].artifact.is_none());
    }

    #[test]
    fn a_created_job_is_listed_as_queued_with_no_pack() {
        let tmp = dir("jobs");
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        let member = b"member".to_vec();
        let download = tmp.0.join("download.xml.bz2");
        fs::write(&download, &member).unwrap();
        let science = definition("science", &member);
        workspace
            .import_source(&science, &download, &mut |_| {})
            .unwrap();
        BuildJob::create(
            &workspace.jobs_root(),
            "science-1",
            &science,
            &workspace.member_path(&science),
        )
        .unwrap();
        let jobs = workspace.jobs().unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].state, Some(JobState::Queued));
        assert_eq!(jobs[0].pack_id.as_deref(), Some("science"));
        assert_eq!((jobs[0].articles_done, jobs[0].articles_total), (0, 2));
        assert!(jobs[0].artifact.is_none() && !jobs[0].interrupted);
    }
}
