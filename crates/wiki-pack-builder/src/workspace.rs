//! PUI-001: the Pack Builder's workspace, shared by the desktop app and the
//! `wiki-pack` CLI, so both see the same imported sources, saved
//! definitions and build jobs.
//!
//! ```text
//! <root>/sources/<project>-<generation>/<member>.xml.bz2
//! <root>/sources/<project>-<generation>/source.json
//! <root>/sources/<project>-<generation>/<project>-<date>-<table>.sql.gz
//! <root>/sources/<project>-<generation>/tables.json   (PACK-002 tables)
//! <root>/definitions/<definition-id>.json
//! <root>/jobs/<job-id>/            (PACK-006 build jobs)
//! ```
//!
//! An imported dump member is copied and hashed in one pass and published
//! only if it matches the SHA-256 a definition pins; `source.json` records
//! what was checked and when. Nothing here downloads anything.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::build_job::{ArtifactSet, BuildJob, JobRecord, JobState};
use crate::dump_categories::{DumpCategoryTables, DumpTopic, TopicProgress};
use crate::pack_build::{title_key, BuildReport, DumpSource, PackDefinition, TopicResolveError};
use crate::rebuild_compare::{compare_sets, PackComparison};

const SOURCES: &str = "sources";
const DEFINITIONS: &str = "definitions";
const JOBS: &str = "jobs";
const SOURCE_FILE: &str = "source.json";
const TABLES_FILE: &str = "tables.json";
/// Most articles a preview counts (a definition may allow far fewer).
pub const PREVIEW_PAGE_LIMIT: usize = 50_000;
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
    /// For a definition that chooses by category: its five tables are
    /// imported with the SHA-256s it pins (present at their sizes).
    pub tables_imported: bool,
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
    /// Bytes the current or last run downloaded so far.
    pub downloaded_bytes: u64,
    pub updated_at: u64,
    pub error: Option<String>,
    pub report: Option<BuildReport>,
    /// The verified finished artifact set (article packs and the image
    /// volumes they need), if the job succeeded and every file is intact.
    pub artifacts: Option<ArtifactSet>,
    /// Their total size.
    pub artifact_bytes: Option<u64>,
    pub problem: Option<String>,
}

/// UPD-003: the newer dump to pin a definition to (see
/// [`Workspace::rebase_definition`]).
#[derive(Clone, Copy, Debug)]
pub struct RebaseRequest<'a> {
    /// `YYYY-MM-DD`.
    pub generation: &'a str,
    /// The generation's exact `SHA256SUMS` bytes.
    pub inventory: &'a [u8],
    /// Their SHA-256, obtained independently.
    pub inventory_sha256: &'a str,
    /// The member to use when the generation has several.
    pub member: Option<&'a str>,
    /// The folder with the generation's five category tables.
    pub tables_from: Option<&'a Path>,
}

/// UPD-003: a definition pinned to a newer dump, and what it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rebase {
    pub previous: PackDefinition,
    pub definition: PackDefinition,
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

/// PUI-003: what a definition selects, as a build would select it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionPreview {
    /// The categories' selection, after titles left out by name.
    pub topic: DumpTopic,
    /// Titles the categories selected that the definition leaves out.
    pub left_out_by_title: Vec<String>,
    /// Titles the definition names that the categories did not select.
    pub named_additions: Vec<String>,
}

impl SelectionPreview {
    /// Articles a build would select.
    pub fn articles(&self) -> usize {
        self.topic.page_ids.len() + self.named_additions.len()
    }
}

/// PUI-004: what building a definition is expected to take. Only counted
/// and measured numbers: the article count is counted from the definition
/// (and its category tables), the source is the file on disk, and sizes
/// are scaled from earlier finished builds of the same wiki in this
/// workspace. With no earlier build, sizes are unknown (`None`), never
/// guessed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildEstimate {
    pub articles: usize,
    /// The imported dump member, already on disk.
    pub source_bytes: u64,
    /// Earlier finished builds the sizes are scaled from, and their articles.
    pub based_on_builds: usize,
    pub based_on_articles: usize,
    pub images: Option<u64>,
    /// Rendered articles and image files to download.
    pub download_bytes: Option<u64>,
    pub pack_bytes: Option<u64>,
    pub installed_bytes: Option<u64>,
    /// Saved by storing an image shown by several articles once.
    pub deduplicated_bytes: Option<u64>,
    /// Space a run uses at its peak: its image downloads, plus the pack
    /// tree and built pack while it builds, or the built pack and the
    /// converted set while it converts, whichever is larger.
    pub working_bytes: Option<u64>,
}

/// The job ID for a definition's `n`th build: `<definition-id>-<n>`.
fn job_id_for(definition_id: &str, n: u32) -> String {
    let suffix = format!("-{n}");
    let keep = 64 - suffix.len();
    let base: String = definition_id.chars().take(keep).collect();
    format!("{base}{suffix}")
}

/// One imported category table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportedTable {
    sha256: String,
    bytes: u64,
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

    /// One table file, as `tables.json` records it.
    fn tables_record(&self, definition: &PackDefinition) -> BTreeMap<String, ImportedTable> {
        let dir = self.source_dir(definition);
        fs::read(dir.join(TABLES_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn source_dir(&self, definition: &PackDefinition) -> PathBuf {
        self.root.join(SOURCES).join(Self::source_id(
            &definition.project,
            &definition.source.generation,
        ))
    }

    /// The tables `definition` pins (the five category tables, and
    /// `pagelinks` with a related-articles rule), where the workspace keeps
    /// them (beside the dump member, where a build reads them).
    pub fn table_paths(&self, definition: &PackDefinition) -> Vec<(&'static str, PathBuf)> {
        let Some(topic) = &definition.categories else {
            return Vec::new();
        };
        let dir = self.source_dir(definition);
        let date = definition.source.generation.replace('-', "");
        topic
            .table_names()
            .into_iter()
            .map(|name| {
                (
                    name,
                    dir.join(DumpCategoryTables::file_name(
                        &definition.project,
                        &date,
                        name,
                    )),
                )
            })
            .collect()
    }

    /// Whether a category definition's tables are imported with the
    /// digests it pins and still at their recorded sizes.
    pub fn tables_imported(&self, definition: &PackDefinition) -> bool {
        let Some(topic) = &definition.categories else {
            return false;
        };
        let record = self.tables_record(definition);
        self.table_paths(definition).iter().all(|(name, path)| {
            record.get(*name).is_some_and(|table| {
                Some(&table.sha256) == topic.tables.get(*name)
                    && fs::symlink_metadata(path)
                        .is_ok_and(|meta| meta.is_file() && meta.len() == table.bytes)
            })
        })
    }

    /// Copy the five category tables a definition pins from `from` (the
    /// folder they were downloaded to, under the dump's own file names),
    /// checking each SHA-256. All or nothing: a table that does not match
    /// removes the ones this call copied. Tables already imported with the
    /// right digest are kept.
    pub fn import_tables(
        &self,
        definition: &PackDefinition,
        from: &Path,
        progress: &mut dyn FnMut(u64),
    ) -> Result<u64, WorkspaceError> {
        definition
            .validate()
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        let Some(topic) = &definition.categories else {
            return Err(WorkspaceError::Invalid(
                "this definition does not choose articles by category".into(),
            ));
        };
        let dir = self.source_dir(definition);
        private_dir(&dir)?;
        let mut record = self.tables_record(definition);
        let mut copied: Vec<PathBuf> = Vec::new();
        let mut total = 0u64;
        let result = (|| {
            for (name, target) in self.table_paths(definition) {
                let pinned = &topic.tables[name];
                let file_name = target.file_name().expect("a table file name").to_owned();
                if record.get(name).is_some_and(|t| &t.sha256 == pinned)
                    && fs::symlink_metadata(&target).is_ok_and(|m| {
                        m.is_file() && Some(m.len()) == record.get(name).map(|t| t.bytes)
                    })
                {
                    continue;
                }
                let partial = dir.join(format!(".{}.part", file_name.to_string_lossy()));
                let mut input = File::open(from.join(&file_name)).map_err(|e| {
                    WorkspaceError::Invalid(format!("{}: {e}", file_name.to_string_lossy()))
                })?;
                let mut out = fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(&partial)?;
                let base = total;
                let outcome = copy_hashing(&mut input, &mut out, &mut |done| progress(base + done));
                let (found, bytes) = match outcome {
                    Ok(done) => done,
                    Err(error) => {
                        let _ = fs::remove_file(&partial);
                        return Err(error.into());
                    }
                };
                if &found != pinned {
                    let _ = fs::remove_file(&partial);
                    return Err(WorkspaceError::Invalid(format!(
                        "{}: SHA-256 {found} does not match the definition's {pinned}",
                        file_name.to_string_lossy()
                    )));
                }
                fs::rename(&partial, &target)?;
                copied.push(target.clone());
                total += bytes;
                record.insert(
                    name.to_owned(),
                    ImportedTable {
                        sha256: found,
                        bytes,
                    },
                );
            }
            let json = serde_json::to_vec_pretty(&record)
                .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
            write_atomic(&dir.join(TABLES_FILE), &json)?;
            Ok(total)
        })();
        if result.is_err() {
            for path in copied {
                let _ = fs::remove_file(path);
            }
        }
        result
    }

    /// PUI-002/003: what a category definition selects, before anything is
    /// downloaded: counts, the categories reached and the resolver's
    /// warnings (depth, fan-out, hidden categories, redirects,
    /// disambiguation pages). Needs the tables imported. The selection is
    /// counted up to [`PREVIEW_PAGE_LIMIT`], so it may hold more pages than
    /// the definition's own limit: the caller compares the two.
    pub fn preview(
        &self,
        definition: &PackDefinition,
        progress: &mut dyn FnMut(TopicProgress),
    ) -> Result<SelectionPreview, WorkspaceError> {
        let Some(topic) = &definition.categories else {
            return Err(WorkspaceError::Invalid(
                "this definition does not choose articles by category".into(),
            ));
        };
        if !self.tables_imported(definition) {
            return Err(WorkspaceError::Invalid(
                "the definition's category tables are not imported into this workspace yet".into(),
            ));
        }
        // Count past the definition's own limit, so a preview can say how
        // far over it a selection is instead of only that it is.
        let mut rules = topic.rules();
        rules.page_limit = rules.page_limit.max(PREVIEW_PAGE_LIMIT);
        let mut resolved = topic
            .resolve(
                &rules,
                &self.source_dir(definition),
                &definition.project,
                &definition.source.generation,
                progress,
            )
            .map_err(|e| match e {
                TopicResolveError::Changed(name, _) => WorkspaceError::Invalid(format!(
                    "the {name} table changed since it was imported"
                )),
                other => WorkspaceError::Invalid(other.to_string()),
            })?;
        // The definition's title rules, as a build applies them: titles left
        // out are removed; named titles are added (matched against the dump
        // when building).
        let excluded: BTreeSet<String> = definition.exclude.iter().map(|t| title_key(t)).collect();
        let mut left_out_by_title = Vec::new();
        let titles = resolved.titles.clone();
        resolved.page_ids.retain(|id| {
            let title = &titles[id];
            if excluded.contains(&title_key(title)) {
                left_out_by_title.push(title.clone());
                false
            } else {
                true
            }
        });
        let kept: BTreeSet<u64> = resolved.page_ids.iter().copied().collect();
        resolved.titles.retain(|id, _| kept.contains(id));
        resolved.related.retain(|page| kept.contains(&page.page_id));
        resolved.disambiguations.retain(|id| kept.contains(id));
        let selected: BTreeSet<String> = resolved.titles.values().map(|t| title_key(t)).collect();
        let named_additions = definition
            .titles()
            .into_iter()
            .filter(|title| !selected.contains(title))
            .collect();
        Ok(SelectionPreview {
            topic: resolved,
            left_out_by_title,
            named_additions,
        })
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
                    let source_imported = self.source_imported(&definition);
                    DefinitionInfo {
                        file,
                        sha256: Some(definition.sha256()),
                        titles: definition.titles().len(),
                        source_imported,
                        tables_imported: self.tables_imported(&definition),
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
                    tables_imported: false,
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
                let artifact = job.artifacts()?;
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
                    downloaded_bytes: 0,
                    updated_at: 0,
                    error: None,
                    report: None,
                    artifacts: None,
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

    /// The saved definition `definition_id`.
    pub fn definition(&self, definition_id: &str) -> Result<PackDefinition, WorkspaceError> {
        self.definitions()?
            .into_iter()
            .find_map(|info| {
                info.definition
                    .filter(|definition| definition.definition_id == definition_id)
            })
            .ok_or_else(|| WorkspaceError::Invalid(format!("no saved definition {definition_id}")))
    }

    /// Whether `definition`'s dump member is imported with its pinned
    /// SHA-256 and still present.
    pub fn source_imported(&self, definition: &PackDefinition) -> bool {
        self.source(&Self::source_id(
            &definition.project,
            &definition.source.generation,
        ))
        .ok()
        .flatten()
        .is_some_and(|source| {
            source.present && source.record.member_sha256 == definition.source.member_sha256
        })
    }

    /// Articles a build of `definition` selects: its named titles, or for a
    /// category definition the counted preview.
    pub fn selected_articles(
        &self,
        definition: &PackDefinition,
        progress: &mut dyn FnMut(TopicProgress),
    ) -> Result<usize, WorkspaceError> {
        if definition.categories.is_none() {
            return Ok(definition.titles().len());
        }
        Ok(self.preview(definition, progress)?.articles())
    }

    /// PUI-004: an estimate for building `articles` articles of
    /// `definition`, from measured numbers only (see [`BuildEstimate`]).
    pub fn estimate(
        &self,
        definition: &PackDefinition,
        articles: usize,
    ) -> Result<BuildEstimate, WorkspaceError> {
        let source_bytes = fs::metadata(self.member_path(definition)).map_or(0, |m| m.len());
        let earlier: Vec<BuildReport> = self
            .jobs()?
            .into_iter()
            .filter(|job| job.state == Some(JobState::Succeeded) && job.artifacts.is_some())
            .filter_map(|job| job.report)
            .filter(|report| report.project == definition.project && report.articles > 0)
            .collect();
        let based_on_articles: usize = earlier.iter().map(|r| r.articles).sum();
        let scaled = |part: fn(&BuildReport) -> u64| {
            (based_on_articles > 0).then(|| {
                let total: u128 = earlier.iter().map(|r| u128::from(part(r))).sum();
                let value = total * articles as u128 / based_on_articles as u128;
                u64::try_from(value).unwrap_or(u64::MAX)
            })
        };
        let download_bytes = scaled(|r| r.downloaded_bytes);
        let pack_bytes = scaled(|r| r.pack_bytes);
        let installed_bytes = scaled(|r| r.installed_bytes);
        let working_bytes = match (download_bytes, installed_bytes, pack_bytes) {
            (Some(d), Some(i), Some(p)) => Some(d.saturating_add(p).saturating_add(i.max(p))),
            _ => None,
        };
        Ok(BuildEstimate {
            articles,
            source_bytes,
            based_on_builds: earlier.len(),
            based_on_articles,
            images: scaled(|r| r.images as u64),
            download_bytes,
            pack_bytes,
            installed_bytes,
            deduplicated_bytes: scaled(|r| r.deduplicated_bytes),
            working_bytes,
        })
    }

    /// PUI-004: create a build job for the saved definition
    /// `definition_id`, as `<definition-id>-<n>`. Its dump member (and
    /// category tables) must be imported. Returns the job ID.
    pub fn create_job(&self, definition_id: &str) -> Result<String, WorkspaceError> {
        let definition = self.definition(definition_id)?;
        if !self.source_imported(&definition) {
            return Err(WorkspaceError::Invalid(format!(
                "the dump member {} is not imported into this workspace yet",
                definition.source.member
            )));
        }
        if definition.categories.is_some() && !self.tables_imported(&definition) {
            return Err(WorkspaceError::Invalid(
                "import the definition's category tables first".into(),
            ));
        }
        let taken: BTreeSet<String> = self.names(JOBS)?.into_iter().collect();
        let id = (1..=u32::MAX)
            .map(|n| job_id_for(definition_id, n))
            .find(|id| !taken.contains(id))
            .ok_or_else(|| WorkspaceError::Invalid("no free job ID".into()))?;
        BuildJob::create(
            &self.jobs_root(),
            &id,
            &definition,
            &self.member_path(&definition),
        )
        .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        Ok(id)
    }

    /// The build job `job_id`; only a job listed in the workspace.
    pub fn job(&self, job_id: &str) -> Result<BuildJob, WorkspaceError> {
        if !self.names(JOBS)?.iter().any(|name| name == job_id) {
            return Err(WorkspaceError::Invalid(format!("no build job {job_id}")));
        }
        BuildJob::open(&self.jobs_root().join(job_id))
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))
    }

    /// Job `job_id`'s verified artifact set; an error if it has none.
    pub fn artifacts(&self, job_id: &str) -> Result<ArtifactSet, WorkspaceError> {
        self.job(job_id)?
            .artifacts()
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?
            .ok_or_else(|| {
                WorkspaceError::Invalid(format!(
                    "job {job_id} has no finished, verified set of packs"
                ))
            })
    }

    /// PUI-004, REM-002: copy job `job_id`'s whole artifact set (article
    /// packs and the image volumes they need) into the new folder
    /// `destination`, for the apps' folder import. The copies are written
    /// to a temporary folder beside it, each verified as an installer
    /// would, and only then is the folder renamed into place: a partial set
    /// never appears. Returns the bytes copied.
    pub fn export_job(&self, job_id: &str, destination: &Path) -> Result<u64, WorkspaceError> {
        let set = self.artifacts(job_id)?;
        let name = destination
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.starts_with('.') && !name.chars().any(char::is_control))
            .ok_or_else(|| {
                WorkspaceError::Invalid(format!(
                    "{} is not a folder to export to",
                    destination.display()
                ))
            })?;
        let parent = match destination.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        if !parent.is_dir() {
            return Err(WorkspaceError::Invalid(format!(
                "{} is not a folder",
                parent.display()
            )));
        }
        if fs::symlink_metadata(destination).is_ok() {
            return Err(WorkspaceError::Invalid(format!(
                "{} already exists",
                destination.display()
            )));
        }
        let partial = parent.join(format!(".{name}.part"));
        let result = (|| {
            match fs::remove_dir_all(&partial) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            fs::create_dir(&partial)?;
            let mut total = 0;
            for file in &set.files {
                let copy = partial.join(&file.output.file);
                let mut out = File::create(&copy)?;
                total += io::copy(&mut File::open(&file.path)?, &mut out)?;
                out.sync_all()?;
                drop(out);
                let header = wiki_pack_format::v2::container::verify_pack(
                    &mut io::BufReader::with_capacity(1 << 20, File::open(&copy)?),
                    u64::MAX,
                )
                .map_err(|e| {
                    WorkspaceError::Invalid(format!(
                        "the exported copy of {} does not verify: {e:?}",
                        file.output.file
                    ))
                })?;
                if header.digest_hex() != file.output.digest {
                    return Err(WorkspaceError::Invalid(format!(
                        "the exported copy of {} is a different pack",
                        file.output.file
                    )));
                }
            }
            // Windows cannot open a folder as a file ("Access is denied").
            crate::build_output::sync_dir(&partial)?;
            fs::rename(&partial, destination)?;
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
            // REM-013.3: the packs are verified and exported, so the job's
            // image cache is no longer needed (unless marked to be kept).
            if let Ok(job) = self.job(job_id) {
                job.clean_images_after_export();
            }
            Ok(total)
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&partial);
        }
        result
    }

    /// UPD-003: pin the saved definition `definition_id` to a newer dump
    /// generation and save it in place of the earlier one (earlier jobs
    /// keep their own copy). Everything the user chose is kept.
    ///
    /// Provenance: `inventory` must be the generation's exact `SHA256SUMS`
    /// bytes, matching `inventory_sha256` (obtained independently, as for
    /// the original definition), for this project and generation. The dump
    /// member is the one that list declares: `member` names it when the
    /// generation has several. A category definition also needs that
    /// generation's five tables in `tables_from`; they are imported and
    /// their SHA-256s pinned. The member itself is imported later, against
    /// the pinned digest, before a build can start.
    pub fn rebase_definition(
        &self,
        definition_id: &str,
        request: &RebaseRequest<'_>,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Rebase, WorkspaceError> {
        let RebaseRequest {
            generation,
            inventory,
            inventory_sha256,
            member,
            tables_from,
        } = *request;
        let previous = self.definition(definition_id)?;
        let pinned = wiki_source::public_dump_pinned::parse_pinned_inventory(
            inventory,
            &previous.project,
            generation,
            inventory_sha256,
        )
        .map_err(|e| {
            WorkspaceError::Invalid(format!(
                "the {generation} checksum list does not check out: {e:?}"
            ))
        })?;
        let members = pinned.members();
        let chosen = match member {
            Some(name) => members
                .iter()
                .find(|m| m.relative_path == name)
                .ok_or_else(|| {
                    WorkspaceError::Invalid(format!("the {generation} checksum list has no {name}"))
                })?,
            None if members.len() == 1 => &members[0],
            None => {
                return Err(WorkspaceError::Invalid(format!(
                    "the {generation} dump is split into {} files; name the one to use",
                    members.len()
                )))
            }
        };
        let source = DumpSource {
            generation: generation.to_owned(),
            inventory_sha256: pinned.inventory_sha256().to_ascii_lowercase(),
            member: chosen.relative_path.clone(),
            member_sha256: chosen.sha256.to_ascii_lowercase(),
        };
        let tables = match (&previous.categories, tables_from) {
            (Some(topic), Some(dir)) => {
                let date = generation.replace('-', "");
                let mut pins = BTreeMap::new();
                for name in topic.table_names() {
                    let path = dir.join(DumpCategoryTables::file_name(
                        &previous.project,
                        &date,
                        name,
                    ));
                    let mut input = File::open(&path)
                        .map_err(|e| WorkspaceError::Invalid(format!("{}: {e}", path.display())))?;
                    let mut hasher = Sha256::new();
                    io::copy(&mut input, &mut hasher)?;
                    pins.insert((*name).to_owned(), format!("{:x}", hasher.finalize()));
                }
                Some(pins)
            }
            (Some(_), None) => {
                return Err(WorkspaceError::Invalid(
                    "choose the folder with the new generation's category tables".into(),
                ))
            }
            (None, _) => None,
        };
        let definition = previous
            .rebased(source, tables)
            .map_err(|e| WorkspaceError::Invalid(e.to_string()))?;
        if let (Some(_), Some(dir)) = (&definition.categories, tables_from) {
            self.import_tables(&definition, dir, progress)?;
        }
        self.save_definition(&definition)?;
        Ok(Rebase {
            previous,
            definition,
        })
    }

    /// UPD-003: what changed between job `old_job`'s pack and job
    /// `new_job`'s (articles by page ID and revision, images by digest).
    pub fn compare_jobs(
        &self,
        old_job: &str,
        new_job: &str,
    ) -> Result<PackComparison, WorkspaceError> {
        let (old, new) = (self.artifacts(old_job)?, self.artifacts(new_job)?);
        compare_sets(&old.paths(), &new.paths()).map_err(WorkspaceError::from)
    }

    /// UPD-003: the latest finished job of `definition_id` whose pack was
    /// built from an earlier generation than `job_id`'s, to compare with.
    pub fn previous_build(&self, job_id: &str) -> Result<Option<String>, WorkspaceError> {
        let jobs = self.jobs()?;
        let Some(this) = jobs.iter().find(|job| job.job_id == job_id) else {
            return Err(WorkspaceError::Invalid(format!("no build job {job_id}")));
        };
        let (Some(definition_id), Some(report)) = (&this.definition_id, &this.report) else {
            return Ok(None);
        };
        Ok(jobs
            .iter()
            .filter(|job| job.definition_id.as_ref() == Some(definition_id))
            .filter(|job| job.artifacts.is_some())
            .filter_map(|job| job.report.as_ref().map(|r| (job, r)))
            .filter(|(_, r)| r.generation < report.generation)
            .max_by(|(a, ra), (b, rb)| {
                ra.generation
                    .cmp(&rb.generation)
                    .then(a.updated_at.cmp(&b.updated_at))
            })
            .map(|(job, _)| job.job_id.clone()))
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

fn job_info(name: &str, record: JobRecord, artifacts: Option<ArtifactSet>) -> JobInfo {
    let artifact_bytes = artifacts.as_ref().map(ArtifactSet::total_bytes);
    JobInfo {
        job_id: name.to_owned(),
        definition_id: Some(record.definition.definition_id.clone()),
        pack_id: Some(record.definition.pack_id.clone()),
        interrupted: BuildJob::interrupted(&record),
        state: Some(record.state),
        stage: Some(record.stage),
        articles_done: record.articles_done,
        articles_total: record.articles_total,
        downloaded_bytes: record.downloaded_bytes,
        updated_at: record.updated_at,
        error: record.error,
        report: record.report,
        artifacts,
        artifact_bytes,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dump_categories::TABLE_NAMES;
    use crate::pack_build::CategoryTopic;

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
        assert!(jobs[0].problem.is_some() && jobs[0].artifacts.is_none());
    }

    #[test]
    fn a_related_rule_pins_pagelinks_imports_it_and_its_pages_are_previewed() {
        use crate::dump_categories::fixtures::gz;
        use crate::dump_related::PAGELINKS;
        let tmp = dir("related");
        let downloads = tmp.0.join("downloads");
        fs::create_dir(&downloads).unwrap();
        let mut definition = category_definition(&downloads);
        // Force and Lever (the topic) both link to Moon; one article
        // outside it does too.
        let links = DumpCategoryTables::pagelinks_in(&downloads, "simplewiki", "20261101");
        gz(
            &links,
            &PAGELINKS,
            &["(1,0,4)".into(), "(2,0,4)".into(), "(9,0,4)".into()],
        );
        let topic = definition.categories.as_mut().unwrap();
        topic.related = Some(crate::dump_related::RelatedLinks {
            min_links: 2,
            max_pages: 5,
            max_wiki_links: None,
            skip_template_links: false,
        });
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        // Without the pagelinks digest the definition is not valid.
        assert!(workspace
            .import_tables(&definition, &downloads, &mut |_| {})
            .is_err());
        definition.categories.as_mut().unwrap().tables.insert(
            "pagelinks".into(),
            format!("{:x}", Sha256::digest(fs::read(&links).unwrap())),
        );
        workspace.save_definition(&definition).unwrap();
        assert!(!workspace.tables_imported(&definition));
        workspace
            .import_tables(&definition, &downloads, &mut |_| {})
            .unwrap();
        assert!(workspace.tables_imported(&definition));
        assert_eq!(workspace.table_paths(&definition).len(), 6);

        let preview = workspace.preview(&definition, &mut |_| {}).unwrap();
        assert_eq!(preview.topic.page_ids, [1, 2, 3]);
        assert_eq!(preview.topic.related.len(), 1);
        let moon = &preview.topic.related[0];
        assert_eq!(
            (moon.title.as_str(), moon.links, moon.wiki_links),
            ("Moon", 2, 3)
        );
        assert_eq!(preview.articles(), 3);
        // Leaving a related article out by title removes it from the list.
        let mut ruled = definition.clone();
        ruled.exclude = vec!["Moon".into()];
        let ruled = workspace.preview(&ruled, &mut |_| {}).unwrap();
        assert!(ruled.topic.related.is_empty());
        assert_eq!(ruled.topic.page_ids, [1, 2]);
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
        assert!(jobs[0].artifacts.is_none() && !jobs[0].interrupted);
    }

    /// PUI-002: a category definition with its tables in `from` (the
    /// PACK-002 synthetic wiki).
    fn category_definition(from: &Path) -> PackDefinition {
        use crate::dump_categories::fixtures::{gz, link, page};
        use crate::dump_categories::{CATEGORYLINKS, LINKTARGET, PAGE, PAGE_PROPS, REDIRECT};
        let tables = CategoryTopic::tables_in(from, "simplewiki", "2026-11-01");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(1, 0, "Force", false),
                page(2, 0, "Lever", false),
                page(100, 14, "Mechanics", false),
                page(101, 14, "Physics_stubs", false),
                // In no category: only a related-articles rule reaches it.
                page(3, 0, "Moon", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &[
                "(1,14,'Physics')".into(),
                "(2,14,'Mechanics')".into(),
                "(3,14,'Physics_stubs')".into(),
                "(4,0,'Moon')".into(),
            ],
        );
        gz(
            &tables.categorylinks,
            &CATEGORYLINKS,
            &[
                link(1, "page", 1),
                link(100, "subcat", 1),
                link(101, "subcat", 1),
                link(2, "page", 2),
                link(100, "subcat", 2),
            ],
        );
        gz(&tables.redirect, &REDIRECT, &[]);
        gz(
            &tables.page_props,
            &PAGE_PROPS,
            &["(101,'hiddencat','',NULL)".into()],
        );
        let digest = |path: &Path| format!("{:x}", Sha256::digest(fs::read(path).unwrap()));
        let pinned = TABLE_NAMES
            .iter()
            .zip([
                &tables.page,
                &tables.linktarget,
                &tables.categorylinks,
                &tables.redirect,
                &tables.page_props,
            ])
            .map(|(name, path)| ((*name).to_owned(), digest(path)))
            .collect();
        let mut definition = definition("physics", b"member");
        definition.include.clear();
        definition.exclude.clear();
        definition.categories = Some(CategoryTopic {
            roots: vec!["Category:Physics".into()],
            depth: 1,
            page_limit: 100,
            include_page_ids: Vec::new(),
            exclude_page_ids: Vec::new(),
            exclude_categories: Vec::new(),
            tables: pinned,
            related: None,
        });
        definition
    }

    #[test]
    fn a_saved_category_definition_reopens_and_edits_without_losing_rules() {
        let tmp = dir("rules");
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        let mut definition = category_definition(&tmp.0);
        definition.include = vec!["Moon".into()];
        definition.exclude = vec!["Tide".into()];
        let topic = definition.categories.as_mut().unwrap();
        topic.roots.push("Category:Optics".into());
        topic.include_page_ids = vec![7];
        topic.exclude_page_ids = vec![9];
        workspace.save_definition(&definition).unwrap();
        let reopened = |workspace: &Workspace| {
            workspace.definitions().unwrap()[0]
                .definition
                .clone()
                .unwrap()
        };
        assert_eq!(reopened(&workspace), definition);
        // Edit and save again under the same ID: one file, the new rules.
        definition.categories.as_mut().unwrap().depth = 0;
        definition.name = "Physics, shallow".into();
        workspace.save_definition(&definition).unwrap();
        let listed = workspace.definitions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].definition.as_ref(), Some(&definition));
        assert!(!listed[0].tables_imported);
    }

    #[test]
    fn category_tables_import_checked_and_the_definition_previews() {
        let tmp = dir("tables");
        let downloads = tmp.0.join("downloads");
        fs::create_dir(&downloads).unwrap();
        let definition = category_definition(&downloads);
        let workspace = Workspace::open(&tmp.0.join("ws")).unwrap();
        workspace.save_definition(&definition).unwrap();
        assert!(workspace.preview(&definition, &mut |_| {}).is_err());

        // One table not the pinned one: nothing is kept.
        let mut wrong = definition.clone();
        wrong
            .categories
            .as_mut()
            .unwrap()
            .tables
            .insert("redirect".into(), "0".repeat(64));
        let error = workspace
            .import_tables(&wrong, &downloads, &mut |_| {})
            .unwrap_err();
        assert!(error.to_string().contains("redirect.sql.gz"), "{error}");
        assert!(workspace
            .table_paths(&definition)
            .iter()
            .all(|(_, path)| !path.exists()));

        let mut seen = 0;
        let bytes = workspace
            .import_tables(&definition, &downloads, &mut |done| seen = done)
            .unwrap();
        assert!(bytes > 0 && seen == bytes);
        assert!(workspace.definitions().unwrap()[0].tables_imported);
        // Importing again copies nothing.
        assert_eq!(
            workspace
                .import_tables(&definition, &downloads, &mut |_| {})
                .unwrap(),
            0
        );

        let preview = workspace.preview(&definition, &mut |_| {}).unwrap();
        let topic = &preview.topic;
        assert_eq!(topic.page_ids, [1, 2]);
        // A preview counts past the definition's own limit, so it can say
        // by how much a selection is too big (a build would stop).
        let mut small = definition.clone();
        small.categories.as_mut().unwrap().page_limit = 1;
        assert_eq!(
            workspace
                .preview(&small, &mut |_| {})
                .unwrap()
                .topic
                .page_ids
                .len(),
            2
        );
        // Title rules and left-out categories apply as in a build.
        let mut ruled = definition.clone();
        ruled.exclude = vec!["lever".into()];
        ruled.include = vec!["Moon".into(), "Force".into()];
        let ruled_preview = workspace.preview(&ruled, &mut |_| {}).unwrap();
        assert_eq!(ruled_preview.topic.page_ids, [1]);
        assert_eq!(ruled_preview.left_out_by_title, ["Lever"]);
        assert_eq!(ruled_preview.named_additions, ["Moon"]);
        assert_eq!(ruled_preview.articles(), 2);
        let mut without = definition.clone();
        without.categories.as_mut().unwrap().exclude_categories = vec!["Category:Mechanics".into()];
        let without_preview = workspace.preview(&without, &mut |_| {}).unwrap();
        assert_eq!(without_preview.topic.page_ids, [1]);
        assert!(without_preview.topic.categories.iter().any(|c| c.left_out));
        assert!(topic
            .warnings
            .iter()
            .any(|w| w.contains("Skipped administrative category: Category:Physics stubs")));

        // A table replaced after import is noticed.
        let (_, page) = &workspace.table_paths(&definition)[0];
        fs::write(page, b"changed").unwrap();
        assert!(!workspace.tables_imported(&definition));
    }
}
