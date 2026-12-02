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

fn workspace(app: &tauri::AppHandle) -> Result<Workspace, String> {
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
        let definition = workspace
            .definitions()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find_map(|info| info.definition.filter(|d| d.definition_id == definition_id))
            .ok_or("No saved definition has this ID.")?;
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

/// The finished pack of a build job, for review and install (the existing
/// `review_offline_pack` / `install_offline_pack` commands take this path).
#[tauri::command]
pub async fn builder_job_pack(app: tauri::AppHandle, job_id: String) -> Result<String, String> {
    blocking(move || {
        workspace(&app)?
            .jobs()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|job| job.job_id == job_id)
            .and_then(|job| job.artifact)
            .map(|path| path.display().to_string())
            .ok_or_else(|| "This job has no finished, verified pack.".to_owned())
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialPackDto {
    pack_id: String,
    project: String,
    snapshot: String,
    title: String,
    bytes: u64,
    downloaded_bytes: u64,
    required_free_bytes: u64,
    installed: bool,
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
                project: pack.project,
                snapshot: pack.snapshot,
                title: pack.title,
                bytes: pack.bytes,
                downloaded_bytes: pack.downloaded_bytes,
                required_free_bytes: pack.required_free_bytes,
                installed: pack.installed,
            })
            .collect(),
        free_bytes,
    }
}

fn official_message(error: LibraryError) -> String {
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
        LibraryError::Storage => "Storage error. Check free space and try again.",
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
) -> Result<Option<OfficialCatalogDto>, String> {
    let cancel = app.state::<OfficialDownloadState>().cancel.clone();
    cancel.store(false, Ordering::SeqCst);
    blocking(move || {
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
    .await
}

/// Download (resuming) and install an official pack from the verified
/// catalog. It installs only after its publisher signature and every byte
/// verify; it is then listed as Verified publisher.
#[tauri::command]
pub async fn builder_install_official(
    app: tauri::AppHandle,
    pack_id: String,
) -> Result<String, String> {
    let cancel = app.state::<OfficialDownloadState>().cancel.clone();
    cancel.store(false, Ordering::SeqCst);
    blocking(move || {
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
        library(&app)?
            .download_official_pack(pack_id, observer, Arc::new(Approve))
            .map(|installed| installed.snapshot_id)
            .map_err(official_message)
    })
    .await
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
    workspace
        .definitions()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find_map(|info| info.definition.filter(|d| d.definition_id == definition_id))
        .ok_or_else(|| "No saved definition has this ID.".to_owned())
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

/// What a category definition selects, before anything is downloaded.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionPreviewDto {
    /// Articles a build would select: the categories' plus named titles.
    pages: usize,
    /// Of those, selected by the categories.
    category_pages: usize,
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
        let title = |id: &u64| topic.titles.get(id).cloned().unwrap_or_else(|| id.to_string());
        let page_limit = definition
            .categories
            .as_ref()
            .map_or(0, |topic| topic.page_limit);
        Ok(DefinitionPreviewDto {
            pages: preview.articles(),
            category_pages: topic.page_ids.len(),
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
