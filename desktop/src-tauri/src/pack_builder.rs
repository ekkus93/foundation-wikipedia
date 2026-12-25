//! PUI-001: the desktop Pack Builder area. Installed packs come from the
//! shared offline library; official packs from its verified catalog; My
//! Packs, Create Pack and Source Data from the builder workspace that the
//! `wiki-pack workspace` CLI also reads (`<app data>/pack-builder`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;
use wiki_ffi::android::{DownloadObserver, LibraryError, OfficialCatalogInfo};
use wiki_pack_builder::workspace::{
    DefinitionInfo, JobInfo, SourceInfo, Workspace, WorkspaceStorage,
};

use crate::offline_packs::library;

fn workspace<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<Workspace, String> {
    let root = app
        .path()
        .app_data_dir()
        .map_err(|_| "Cannot find the app data directory")?
        .join("pack-builder");
    Workspace::open(&root).map_err(|e| format!("The Pack Builder folder is unavailable: {e}"))
}

/// Free bytes on the volume holding `path`; `None` where unknown.
fn free_bytes(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        rustix::fs::statvfs(path)
            .ok()
            .map(|stat| stat.f_bavail.saturating_mul(stat.f_frsize))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Pack Builder worker stopped".to_owned())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuilderOverview {
    location: String,
    sources: Vec<SourceInfo>,
    definitions: Vec<DefinitionInfo>,
    jobs: Vec<JobInfo>,
    storage: WorkspaceStorage,
    free_bytes: Option<u64>,
}

/// Everything the My Packs, Create Pack and Source Data views show.
#[tauri::command]
pub async fn builder_overview(app: tauri::AppHandle) -> Result<BuilderOverview, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let text = |e: wiki_pack_builder::workspace::WorkspaceError| e.to_string();
        Ok(BuilderOverview {
            location: workspace.root().display().to_string(),
            sources: workspace.sources().map_err(text)?,
            definitions: workspace.definitions().map_err(text)?,
            jobs: workspace.jobs().map_err(text)?,
            storage: workspace.storage(),
            free_bytes: free_bytes(workspace.root()),
        })
    })
    .await
}

fn pick(app: &tauri::AppHandle, title: &str, name: &str, extensions: &[&str]) -> Option<PathBuf> {
    app.dialog()
        .file()
        .set_title(title)
        .add_filter(name, extensions)
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok())
}

/// Choose a definition file and save it in the workspace. `None` if the
/// user cancelled.
#[tauri::command]
pub async fn builder_add_definition(app: tauri::AppHandle) -> Result<Option<String>, String> {
    blocking(move || {
        let Some(file) = pick(&app, "Add a pack definition", "Pack definition", &["json"]) else {
            return Ok(None);
        };
        let definition = workspace(&app)?
            .add_definition_file(&file)
            .map_err(|e| format!("This file is not a valid pack definition: {e}"))?;
        Ok(Some(definition.definition_id))
    })
    .await
}

/// Choose the downloaded dump member a saved definition pins and import
/// it, checking its SHA-256. Progress: `builder-import-progress` (bytes).
#[tauri::command]
pub async fn builder_import_source(
    app: tauri::AppHandle,
    definition_id: String,
) -> Result<Option<String>, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let Some(file) = pick(
            &app,
            &format!("Choose {}", definition.source.member),
            "Wikimedia dump member",
            &["bz2"],
        ) else {
            return Ok(None);
        };
        let emitter = app.clone();
        let source = workspace
            .import_source(&definition, &file, &mut |done| {
                let _ = emitter.emit("builder-import-progress", done);
            })
            .map_err(|e| format!("Not imported: {e}"))?;
        Ok(Some(source.id))
    })
    .await
}

/// Re-hash an imported source.
#[tauri::command]
pub async fn builder_verify_source(app: tauri::AppHandle, id: String) -> Result<bool, String> {
    blocking(move || {
        workspace(&app)?
            .verify_source(&id)
            .map_err(|e| e.to_string())
    })
    .await
}

/// The finished set of a build job (its article packs and the image
/// volumes they need), for review and install together through the
/// `review_offline_packs` / `install_offline_packs` commands (REM-002).
#[tauri::command]
pub async fn builder_job_packs<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    job_id: String,
) -> Result<Vec<String>, String> {
    blocking(move || {
        Ok(workspace(&app)?
            .artifacts(&job_id)
            .map_err(|e| e.to_string())?
            .paths()
            .iter()
            .map(|path| path.display().to_string())
            .collect())
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPackDto {
    pack_id: String,
    /// `articles` or `images` (an image volume article packs share).
    kind: &'static str,
    project: String,
    snapshot: String,
    lineage: String,
    version: u64,
    title: String,
    bytes: u64,
    /// This pack plus the image volumes it needs that are not installed.
    download_bytes: u64,
    downloaded_bytes: u64,
    required_free_bytes: u64,
    installed: bool,
    /// UPD-002: the installed version this one replaces, if any.
    updates_version: Option<u64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialCatalogDto {
    publisher: String,
    sequence: u64,
    generated: String,
    packs: Vec<OfficialPackDto>,
    free_bytes: Option<u64>,
}

fn catalog_dto(catalog: OfficialCatalogInfo, free_bytes: Option<u64>) -> OfficialCatalogDto {
    OfficialCatalogDto {
        publisher: catalog.publisher,
        sequence: catalog.sequence,
        generated: catalog.generated,
        packs: catalog
            .packs
            .into_iter()
            .map(|pack| OfficialPackDto {
                pack_id: pack.pack_id,
                kind: match pack.kind {
                    wiki_ffi::android::PackKind::Articles => "articles",
                    wiki_ffi::android::PackKind::Images => "images",
                },
                project: pack.project,
                snapshot: pack.snapshot,
                lineage: pack.lineage,
                version: pack.version,
                title: pack.title,
                bytes: pack.bytes,
                download_bytes: pack.download_bytes,
                downloaded_bytes: pack.downloaded_bytes,
                required_free_bytes: pack.required_free_bytes,
                installed: pack.installed,
                updates_version: pack.updates_version,
            })
            .collect(),
        free_bytes,
    }
}

fn official_message(error: LibraryError) -> String {
    if let LibraryError::Storage { detail } = &error {
        return crate::offline_packs::with_detail(
            "Storage error. Check free space and try again.",
            detail,
        );
    }
    match error {
        LibraryError::Network => {
            "Could not reach the official catalog. Check the connection and try again."
        }
        LibraryError::CatalogRejected => {
            "The official catalog failed verification or is older than the one already accepted; the verified catalog was kept."
        }
        LibraryError::Cancelled => "Cancelled. A partial download is kept so a retry resumes.",
        LibraryError::VerificationFailed | LibraryError::UnsignedOfficialPack => {
            "The pack failed publisher verification and was not installed."
        }
        LibraryError::AlreadyInstalled => "This pack is already installed.",
        LibraryError::NewerVersionInstalled => {
            "A newer version of this pack is already installed. Nothing was changed."
        }
        _ => "The official pack request failed.",
    }
    .to_owned()
}

/// Progress events and cancellation for catalog and pack downloads.
#[derive(Default)]
pub struct OfficialDownloadState {
    cancel: Arc<AtomicBool>,
}

struct Progress {
    app: tauri::AppHandle,
    cancel: Arc<AtomicBool>,
}

impl DownloadObserver for Progress {
    fn progress(&self, done_bytes: u64, total_bytes: u64) {
        let _ = self
            .app
            .emit("official-download-progress", (done_bytes, total_bytes));
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

fn library_free_bytes(app: &tauri::AppHandle) -> Option<u64> {
    free_bytes(&app.path().app_data_dir().ok()?)
}

/// The verified official catalog. `refresh` downloads it first (network);
/// otherwise the copy verified earlier is shown, if any.
#[tauri::command]
pub async fn builder_official_catalog(
    app: tauri::AppHandle,
    refresh: bool,
    gate: tauri::State<'_, crate::network_gate::NetworkGate>,
) -> Result<Option<OfficialCatalogDto>, String> {
    let cancel = app.state::<OfficialDownloadState>().cancel.clone();
    // Only a refresh uses the network; Work offline stops it like Cancel.
    let request = if refresh { Some(begin_download(&gate, &cancel)?) } else { None };
    cancel.store(false, Ordering::SeqCst);
    if request.as_ref().is_some_and(|r| r.cancelled()) {
        cancel.store(true, Ordering::SeqCst);
    }
    let result = blocking(move || {
        let library = library(&app)?;
        let free = library_free_bytes(&app);
        if refresh {
            let observer = Arc::new(Progress {
                app: app.clone(),
                cancel,
            });
            return library
                .refresh_official_catalog(observer)
                .map(|catalog| Some(catalog_dto(catalog, free)))
                .map_err(official_message);
        }
        Ok(library
            .official_catalog()
            .map(|catalog| catalog_dto(catalog, free)))
    })
    .await;
    match request {
        Some(request) => request.deliver(result),
        None => result,
    }
}

/// A catalog or pack download registered with Work offline: the switch
/// sets the same flag the Cancel button does.
fn begin_download(
    gate: &crate::network_gate::NetworkGate,
    cancel: &Arc<AtomicBool>,
) -> Result<crate::network_gate::Request, String> {
    let stop = cancel.clone();
    gate.begin(move || stop.store(true, Ordering::SeqCst))
}

/// Download (resuming) and install an official pack from the verified
/// catalog, with any image volumes it needs. Each installs only after its
/// publisher signature and every byte verify; it is then listed as
/// Verified publisher. UPD-002: if an older version of the pack is
/// installed, this is its update, and the older version is removed once
/// the new one is in place. Returns the pack's digest.
#[tauri::command]
pub async fn builder_install_official(
    app: tauri::AppHandle,
    pack_id: String,
    gate: tauri::State<'_, crate::network_gate::NetworkGate>,
) -> Result<String, String> {
    let cancel = app.state::<OfficialDownloadState>().cancel.clone();
    let request = begin_download(&gate, &cancel)?;
    cancel.store(false, Ordering::SeqCst);
    if request.cancelled() {
        cancel.store(true, Ordering::SeqCst);
    }
    let result = blocking(move || {
        struct Approve;
        impl wiki_ffi::android::InstallReviewer for Approve {
            // The user chose this pack from the verified catalog; the
            // library calls this only after full publisher verification.
            fn approve(&self, _review: wiki_ffi::android::PackReview) -> bool {
                true
            }
        }
        let observer = Arc::new(Progress {
            app: app.clone(),
            cancel,
        });
        let library = library(&app)?;
        let downloaded = library.download_official_pack(pack_id, observer, Arc::new(Approve));
        crate::offline_packs::merge_search_soon(library);
        downloaded
            .map_err(official_message)?
            .pop()
            .map(|pack| pack.digest)
            .ok_or_else(|| "The official pack request failed.".to_owned())
    })
    .await;
    request.deliver(result)
}

#[tauri::command]
pub fn builder_cancel_download(state: tauri::State<'_, OfficialDownloadState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_failures_say_what_was_kept() {
        assert!(official_message(LibraryError::CatalogRejected).contains("kept"));
        assert!(official_message(LibraryError::Cancelled).contains("resumes"));
        assert!(official_message(LibraryError::VerificationFailed).contains("not installed"));
    }

    #[test]
    fn free_space_is_known_on_unix() {
        let known = free_bytes(&std::env::temp_dir());
        if cfg!(unix) {
            assert!(known.is_some_and(|bytes| bytes > 0));
        }
    }
}

/// PUI-002: a curated topic tile (a ready Simple English definition).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CuratedTileDto {
    topic_id: String,
    label: String,
    articles: usize,
    definition: wiki_pack_builder::pack_build::PackDefinition,
}

/// The curated topics the wizard offers as starting points.
#[tauri::command]
pub fn builder_curated_tiles() -> Vec<CuratedTileDto> {
    wiki_pack_builder::curated::simple_english_tiles()
        .into_iter()
        .map(|tile| CuratedTileDto {
            topic_id: tile.topic.id.to_owned(),
            label: tile.topic.label.to_owned(),
            articles: tile.articles,
            definition: tile.definition,
        })
        .collect()
}

/// Save (or replace, by its ID) a definition the wizard built. It is
/// checked exactly as a definition file is.
#[tauri::command]
pub async fn builder_save_definition(
    app: tauri::AppHandle,
    definition: serde_json::Value,
) -> Result<String, String> {
    blocking(move || {
        let bytes = serde_json::to_vec(&definition).map_err(|e| e.to_string())?;
        let definition = wiki_pack_builder::pack_build::PackDefinition::parse(&bytes)
            .map_err(|e| e.to_string())?;
        workspace(&app)?
            .save_definition(&definition)
            .map_err(|e| e.to_string())?;
        Ok(definition.definition_id)
    })
    .await
}

fn saved_definition(
    workspace: &Workspace,
    definition_id: &str,
) -> Result<wiki_pack_builder::pack_build::PackDefinition, String> {
    // PUI-005: the same lookup and words as `wiki-pack workspace`.
    workspace
        .definition(definition_id)
        .map_err(|e| e.to_string())
}

/// Choose the folder holding a category definition's five downloaded
/// `.sql.gz` tables and import them, each checked against its pinned
/// SHA-256. Progress: `builder-import-progress` (bytes). `None` if the user
/// cancelled.
#[tauri::command]
pub async fn builder_import_tables(
    app: tauri::AppHandle,
    definition_id: String,
) -> Result<Option<u64>, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Choose the folder with the downloaded category tables")
            .blocking_pick_folder()
            .and_then(|folder| folder.into_path().ok())
        else {
            return Ok(None);
        };
        let emitter = app.clone();
        workspace
            .import_tables(&definition, &folder, &mut |done| {
                let _ = emitter.emit("builder-import-progress", done);
            })
            .map(Some)
            .map_err(|e| format!("Not imported: {e}"))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewCategoryDto {
    name: String,
    depth: usize,
    articles: usize,
    subcategories: usize,
    hidden: bool,
    left_out: bool,
    possible_leak: Option<String>,
}

/// PACK-002: an article a related-articles rule adds.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedPageDto {
    title: String,
    /// How many of the topic's articles link to it.
    links: usize,
    /// Links to it from articles across the wiki.
    wiki_links: u64,
}

/// What a category definition selects, before anything is downloaded.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionPreviewDto {
    /// Articles a build would select: the categories' plus named titles.
    pages: usize,
    /// Of those, selected by the categories (not by a related rule).
    category_pages: usize,
    /// Articles a related-articles rule adds (already counted in `pages`),
    /// most linked first.
    related: Vec<RelatedPageDto>,
    left_out_by_title: Vec<String>,
    named_additions: Vec<String>,
    /// The definition's own limit; a build stops above it.
    page_limit: usize,
    manifest_sha256: String,
    categories: Vec<PreviewCategoryDto>,
    warnings: Vec<String>,
    disambiguations: Vec<String>,
    redirects_resolved: usize,
    redirects_dropped: Vec<String>,
    titles: Vec<String>,
}

/// PUI-002/003: resolve a saved category definition against its imported
/// tables: counts, categories reached and warnings. Progress:
/// `builder-preview-progress` (the table being read).
#[tauri::command]
pub async fn builder_preview_definition(
    app: tauri::AppHandle,
    definition_id: String,
) -> Result<DefinitionPreviewDto, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let emitter = app.clone();
        let preview = workspace
            .preview(&definition, &mut |step| {
                let wiki_pack_builder::dump_categories::TopicProgress::Reading { table, pass } =
                    step;
                let _ = emitter.emit("builder-preview-progress", format!("{table} ({pass})"));
            })
            .map_err(|e| e.to_string())?;
        let topic = &preview.topic;
        let title = |id: &u64| {
            topic
                .titles
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.to_string())
        };
        let page_limit = definition
            .categories
            .as_ref()
            .map_or(0, |topic| topic.page_limit);
        Ok(DefinitionPreviewDto {
            pages: preview.articles(),
            category_pages: topic.page_ids.len().saturating_sub(topic.related.len()),
            related: topic
                .related
                .iter()
                .map(|page| RelatedPageDto {
                    title: page.title.clone(),
                    links: page.links,
                    wiki_links: page.wiki_links,
                })
                .collect(),
            left_out_by_title: preview.left_out_by_title.clone(),
            named_additions: preview.named_additions.clone(),
            page_limit,
            manifest_sha256: topic.manifest_sha256(),
            categories: topic
                .categories
                .iter()
                .map(|c| PreviewCategoryDto {
                    name: c.name.clone(),
                    depth: c.depth,
                    articles: c.articles,
                    subcategories: c.subcategories,
                    hidden: c.hidden,
                    left_out: c.left_out,
                    possible_leak: c.possible_leak.map(str::to_owned),
                })
                .collect(),
            // Page IDs in warnings read better with their titles.
            warnings: topic
                .warnings
                .iter()
                .map(|warning| {
                    warning
                        .rsplit_once(": ")
                        .and_then(|(_, id)| id.parse::<u64>().ok())
                        .and_then(|id| topic.titles.get(&id))
                        .map_or_else(|| warning.clone(), |t| format!("{warning} ({t})"))
                })
                .collect(),
            disambiguations: topic.disambiguations.iter().map(title).collect(),
            redirects_resolved: topic.redirects_resolved,
            redirects_dropped: topic.redirects_dropped.clone(),
            titles: topic.page_ids.iter().map(title).collect(),
        })
    })
    .await
}

/// PUI-004: builds run on their own threads, so they carry on while the
/// user is elsewhere in the app; everything they report is also in the
/// job's durable `job.json` and `log.jsonl`. A build is started only after
/// an estimate was shown for exactly that definition.
#[derive(Default)]
pub struct BuildRunner {
    running: std::sync::Mutex<std::collections::BTreeSet<String>>,
    /// Definition SHA-256 → the article count its estimate counted.
    estimated: std::sync::Mutex<std::collections::BTreeMap<String, usize>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EstimateDto {
    estimate: wiki_pack_builder::workspace::BuildEstimate,
    free_bytes: Option<u64>,
}

/// Count what a definition selects and scale measured earlier builds to
/// it. Progress: `builder-preview-progress` while category tables are read.
#[tauri::command]
pub async fn builder_estimate(
    app: tauri::AppHandle,
    definition_id: String,
) -> Result<EstimateDto, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let emitter = app.clone();
        let articles = workspace
            .selected_articles(&definition, &mut |step| {
                let wiki_pack_builder::dump_categories::TopicProgress::Reading { table, pass } =
                    step;
                let _ = emitter.emit("builder-preview-progress", format!("{table} ({pass})"));
            })
            .map_err(|e| e.to_string())?;
        let estimate = workspace
            .estimate(&definition, articles)
            .map_err(|e| e.to_string())?;
        if let Ok(mut estimated) = app.state::<BuildRunner>().estimated.lock() {
            estimated.insert(definition.sha256(), articles);
        }
        Ok(EstimateDto {
            estimate,
            free_bytes: free_bytes(workspace.root()),
        })
    })
    .await
}

/// Whether `free` leaves room for `needed`, in words when it does not.
fn space_problem(needed: Option<u64>, free: Option<u64>) -> Option<String> {
    match (needed, free) {
        (Some(needed), Some(free)) if free < needed => Some(format!(
            "This build needs about {} free while it runs, but only {} is free.",
            human_bytes(needed),
            human_bytes(free)
        )),
        _ => None,
    }
}

fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobProgressEvent {
    job_id: String,
    stage: String,
    done: usize,
    total: usize,
    downloaded_bytes: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobFinishedEvent {
    job_id: String,
    error: Option<String>,
}

/// Run job `job_id` on its own thread. Events: `builder-job-progress` and,
/// at the end, `builder-job-finished`.
fn spawn_run(app: tauri::AppHandle, job_id: String, takeover: bool) -> Result<(), String> {
    use wiki_pack_builder::build_job::Takeover;
    use wiki_pack_builder::pack_build::{BuildProgress, MapSources};
    let job = workspace(&app)?.job(&job_id).map_err(|e| e.to_string())?;
    // Work offline stops a running build the way Cancel does and abandons
    // the request it is making.
    let request = {
        let stop_app = app.clone();
        let stop_id = job_id.clone();
        app.state::<crate::network_gate::NetworkGate>().begin(move || {
            if let Ok(workspace) = workspace(&stop_app) {
                if let Ok(job) = workspace.job(&stop_id) {
                    let _ = job.cancel();
                }
            }
        })?
    };
    {
        let runner = app.state::<BuildRunner>();
        let mut running = runner
            .running
            .lock()
            .map_err(|_| "Build state unavailable")?;
        if !running.insert(job_id.clone()) {
            return Err("This build is already running.".into());
        }
    }
    let thread_app = app.clone();
    let key = job_id.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("pack-build-{job_id}"))
        .spawn(move || {
            let app = thread_app;
            let emit_id = job_id.clone();
            let emitter = app.clone();
            let mut transport = request.transport();
            let result = job.run(
                &mut transport,
                &MapSources::default(),
                if takeover {
                    Takeover::Force
                } else {
                    Takeover::IfStale
                },
                &mut |step| {
                    let (stage, done, total, downloaded_bytes) = match step {
                        BuildProgress::ResolvingTopic { table, pass } => (
                            format!("Choosing articles: reading {table} (pass {pass})"),
                            0,
                            0,
                            0,
                        ),
                        BuildProgress::ReadingSource {
                            compressed_bytes,
                            read_bytes,
                        } => (
                            format!(
                                "Reading the dump: {} of {}",
                                human_bytes(read_bytes),
                                human_bytes(compressed_bytes)
                            ),
                            0,
                            0,
                            0,
                        ),
                        BuildProgress::Article {
                            done,
                            total,
                            title,
                            downloaded_bytes,
                        } => (
                            format!("Article {done} of {total}: {title}"),
                            done.saturating_sub(1),
                            total,
                            downloaded_bytes,
                        ),
                        BuildProgress::Maps => ("Drawing maps".to_owned(), 0, 0, 0),
                        BuildProgress::Writing => {
                            ("Writing and verifying the pack".to_owned(), 0, 0, 0)
                        }
                    };
                    let _ = emitter.emit(
                        "builder-job-progress",
                        JobProgressEvent {
                            job_id: emit_id.clone(),
                            stage,
                            done,
                            total,
                            downloaded_bytes,
                        },
                    );
                },
            );
            if let Ok(mut running) = app.state::<BuildRunner>().running.lock() {
                running.remove(&job_id);
            }
            drop(request);
            let _ = app.emit(
                "builder-job-finished",
                JobFinishedEvent {
                    job_id,
                    error: result.err().map(|e| e.to_string()),
                },
            );
        });
    if spawned.is_err() {
        if let Ok(mut running) = app.state::<BuildRunner>().running.lock() {
            running.remove(&key);
        }
        return Err("Could not start the build.".into());
    }
    Ok(())
}

/// Start a build of a saved definition, after its estimate was shown.
/// Returns the new job's ID; the build continues in the background.
#[tauri::command]
pub async fn builder_start_build(
    app: tauri::AppHandle,
    definition_id: String,
) -> Result<String, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let articles = app
            .state::<BuildRunner>()
            .estimated
            .lock()
            .map_err(|_| "Build state unavailable")?
            .get(&definition.sha256())
            .copied()
            .ok_or("Estimate this definition before building it.")?;
        let estimate = workspace
            .estimate(&definition, articles)
            .map_err(|e| e.to_string())?;
        if let Some(problem) = space_problem(estimate.working_bytes, free_bytes(workspace.root())) {
            return Err(problem);
        }
        let job_id = workspace
            .create_job(&definition_id)
            .map_err(|e| format!("Not started: {e}"))?;
        spawn_run(app.clone(), job_id.clone(), false)?;
        Ok(job_id)
    })
    .await
}

/// Run a cancelled, failed or interrupted build again. It reuses the
/// images it already downloaded and verified. `takeover` resumes a job
/// that says it is running but whose process is gone.
#[tauri::command]
pub async fn builder_run_job(
    app: tauri::AppHandle,
    job_id: String,
    takeover: bool,
) -> Result<(), String> {
    blocking(move || spawn_run(app, job_id, takeover)).await
}

/// Ask a build to stop at its next step. What it downloaded is kept.
#[tauri::command]
pub async fn builder_cancel_job(app: tauri::AppHandle, job_id: String) -> Result<(), String> {
    blocking(move || {
        workspace(&app)?
            .job(&job_id)
            .and_then(|job| {
                job.cancel().map_err(|e| {
                    wiki_pack_builder::workspace::WorkspaceError::Invalid(e.to_string())
                })
            })
            .map_err(|e| e.to_string())
    })
    .await
}

/// Most log lines returned, newest last.
const MAX_LOG_LINES: usize = 200;

/// A build's diagnostics: its durable log, newest last.
#[tauri::command]
pub async fn builder_job_log(
    app: tauri::AppHandle,
    job_id: String,
) -> Result<Vec<serde_json::Value>, String> {
    blocking(move || {
        let mut lines = workspace(&app)?
            .job(&job_id)
            .map_err(|e| e.to_string())?
            .log_lines();
        let skip = lines.len().saturating_sub(MAX_LOG_LINES);
        lines.drain(..skip);
        Ok(lines)
    })
    .await
}

/// Save a copy of a finished build's whole set (its article packs and the
/// image volumes they need) as a new folder, named for the pack, inside a
/// folder the user chooses; Settings › Import a folder of packs (or the
/// Android app's folder import) installs it. Every copy is verified before
/// the folder appears. `None` if the user cancelled.
#[tauri::command]
pub async fn builder_export_job(
    app: tauri::AppHandle,
    job_id: String,
) -> Result<Option<String>, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let pack_id = workspace
            .job(&job_id)
            .and_then(|job| {
                job.record().map_err(|e| {
                    wiki_pack_builder::workspace::WorkspaceError::Invalid(e.to_string())
                })
            })
            .map_err(|e| e.to_string())?
            .definition
            .pack_id;
        let Some(parent) = app
            .dialog()
            .file()
            .set_title("Export the packs into a folder")
            .blocking_pick_folder()
            .and_then(|folder| folder.into_path().ok())
        else {
            return Ok(None);
        };
        let destination = parent.join(&pack_id);
        let bytes = workspace
            .export_job(&job_id, &destination)
            .map_err(|e| format!("Not exported: {e}"))?;
        // The export removed the job's image cache unless it is marked to be
        // kept (REM-013.3); the receipt is in the job's record.
        let record = workspace.job(&job_id).and_then(|job| {
            job.record()
                .map_err(|e| wiki_pack_builder::workspace::WorkspaceError::Invalid(e.to_string()))
        });
        let (cleanup, kept) = record
            .map(|record| (record.image_cleanup, record.keep_images))
            .unwrap_or((None, false));
        Ok(Some(export_message(&destination, bytes, cleanup, kept)))
    })
    .await
}

/// The export result: where the set went, and what happened to the job's
/// downloaded-image cache (freed, kept on request, or nothing to say).
fn export_message(
    destination: &Path,
    bytes: u64,
    cleanup: Option<wiki_pack_builder::build_job::ImageCleanup>,
    keep_images: bool,
) -> String {
    let mut message = format!("{} ({})", destination.display(), human_bytes(bytes));
    if keep_images {
        message.push_str(". The job's downloaded images were kept as you asked");
    } else if let Some(done) = cleanup {
        message.push_str(&format!(
            ". Freed {} of downloaded images",
            human_bytes(done.reclaimed_bytes)
        ));
    }
    message
}

#[cfg(test)]
mod build_tests {
    use super::*;

    #[test]
    fn export_message_reports_the_freed_image_cache() {
        let freed = wiki_pack_builder::build_job::ImageCleanup {
            reclaimed_bytes: 12_300_000,
            files_removed: 4,
            ..Default::default()
        };
        let message = export_message(Path::new("out/pack"), 2_000_000, Some(freed), false);
        assert!(message.contains("2.0 MB"), "{message}");
        assert!(message.contains("Freed 12.3 MB"), "{message}");
        let kept = export_message(Path::new("out/pack"), 2_000_000, None, true);
        assert!(kept.contains("kept"), "{kept}");
        let unknown = export_message(Path::new("out/pack"), 2_000_000, None, false);
        assert!(!unknown.contains("Freed"), "{unknown}");
    }

    #[test]
    fn a_build_without_room_says_how_much_it_needs() {
        let problem = space_problem(Some(3_200_000_000), Some(1_500_000_000)).unwrap();
        assert!(
            problem.contains("3.2 GB") && problem.contains("1.5 GB"),
            "{problem}"
        );
        assert_eq!(space_problem(Some(10), Some(10)), None);
        assert_eq!(
            space_problem(None, Some(0)),
            None,
            "unknown size is not refused"
        );
        assert_eq!(space_problem(Some(10), None), None);
        assert_eq!(human_bytes(999), "999 bytes");
    }
}

/// UPD-003: what a rebase did, for the message shown.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RebaseDto {
    generation: String,
    member: String,
    pack_id: String,
    previous_pack_id: String,
    previous_generation: String,
}

/// UPD-003: pin a saved definition to a newer dump generation, keeping its
/// selection. The generation's checksum list is fetched over verified HTTPS
/// from dumps.wikimedia.org and must match `inventory_sha256`, which the
/// user obtained independently. A category definition also asks for the
/// folder with that generation's downloaded tables. `None` if cancelled.
#[tauri::command]
pub async fn builder_rebase_definition(
    app: tauri::AppHandle,
    definition_id: String,
    generation: String,
    inventory_sha256: String,
    member: Option<String>,
    gate: tauri::State<'_, crate::network_gate::NetworkGate>,
) -> Result<Option<RebaseDto>, String> {
    // The checksum list download is a network request: refused while Work
    // offline is on, and killed the moment it is switched on.
    let request = gate.begin_plain()?;
    let cancel = request.check();
    let result = blocking(move || {
        let workspace = workspace(&app)?;
        let definition = saved_definition(&workspace, &definition_id)?;
        let tables = if definition.categories.is_some() {
            let Some(folder) = app
                .dialog()
                .file()
                .set_title(format!(
                    "Choose the folder with the {generation} category tables"
                ))
                .blocking_pick_folder()
                .and_then(|folder| folder.into_path().ok())
            else {
                return Ok(None);
            };
            Some(folder)
        } else {
            None
        };
        let inventory = wiki_source::public_dump_https::InventoryCurl::new()
            .with_cancel(cancel)
            .fetch_verified_inventory(&definition.project, &generation, inventory_sha256.trim())
            .map_err(|e| match e {
                wiki_source::public_dump_https::InventoryFetchError::Cancelled => {
                    "The checksum list download was stopped. Nothing was changed.".to_owned()
                }
                e => format!(
                    "The {generation} checksum list was not accepted: {e:?}. Nothing was changed."
                ),
            })?;
        let emitter = app.clone();
        let rebase = workspace
            .rebase_definition(
                &definition_id,
                &wiki_pack_builder::workspace::RebaseRequest {
                    generation: &generation,
                    inventory: &inventory,
                    inventory_sha256: inventory_sha256.trim(),
                    member: member.as_deref().filter(|name| !name.trim().is_empty()),
                    tables_from: tables.as_deref(),
                },
                &mut |done| {
                    let _ = emitter.emit("builder-import-progress", done);
                },
            )
            .map_err(|e| format!("Not changed: {e}"))?;
        Ok(Some(RebaseDto {
            generation: rebase.definition.source.generation,
            member: rebase.definition.source.member,
            pack_id: rebase.definition.pack_id,
            previous_pack_id: rebase.previous.pack_id,
            previous_generation: rebase.previous.source.generation,
        }))
    })
    .await;
    // Not `request.deliver`: the download already drops a reply that ends
    // after the switch, and the rest is local work that has been saved by
    // now, so reporting it as stopped would be wrong.
    drop(request);
    result
}

/// UPD-003: job `job_id`'s pack compared with the latest earlier build of
/// the same definition from an older dump. `None` if there is none.
#[tauri::command]
pub async fn builder_compare_previous(
    app: tauri::AppHandle,
    job_id: String,
) -> Result<Option<wiki_pack_builder::rebuild_compare::PackComparison>, String> {
    blocking(move || {
        let workspace = workspace(&app)?;
        let Some(previous) = workspace
            .previous_build(&job_id)
            .map_err(|e| e.to_string())?
        else {
            return Ok(None);
        };
        workspace
            .compare_jobs(&previous, &job_id)
            .map(Some)
            .map_err(|e| e.to_string())
    })
    .await
}
