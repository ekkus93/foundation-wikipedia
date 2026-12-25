//! UX-004: the reader's Offline action on the desktop. The shared library
//! saves an article with all its images (over its own rustls client to
//! Wikipedia and Wikimedia's media hosts only), reports where an article is
//! available offline, and removes a saved article without touching images
//! an installed pack owns. Saved articles open through the same offline
//! commands as pack articles.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::Serialize;
use tauri::{Emitter, Manager};
use wiki_ffi::android::{DownloadObserver, LibraryError};
use wiki_ffi::saved_offline::{
    ArticleOfflineStatus, OfflineAvailability, SaveOutcome, SavedArticleInfo,
};

use crate::offline_packs::library;

/// Cancels the save in progress (one at a time).
#[derive(Default)]
pub struct OfflineSaveState {
    cancel: Arc<AtomicBool>,
    busy: AtomicBool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedArticleDto {
    project: String,
    page_id: u64,
    revision_id: u64,
    title: String,
    saved_at: u64,
    images: u64,
    total_bytes: u64,
}

impl From<SavedArticleInfo> for SavedArticleDto {
    fn from(saved: SavedArticleInfo) -> Self {
        Self {
            project: saved.project,
            page_id: saved.page_id,
            revision_id: saved.revision_id,
            title: saved.title,
            saved_at: saved.saved_at,
            images: saved.images,
            total_bytes: saved.total_bytes,
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OfflineStatusDto {
    /// `pack`, `saved`, `cached` or `online`.
    availability: &'static str,
    label: String,
    description: String,
    pack_revision: Option<u64>,
    saved: Option<SavedArticleDto>,
    pack_adds_images: bool,
}

fn availability_name(availability: OfflineAvailability) -> &'static str {
    match availability {
        OfflineAvailability::PackOwned => "pack",
        OfflineAvailability::Saved => "saved",
        OfflineAvailability::CachedOnly => "cached",
        OfflineAvailability::OnlineOnly => "online",
    }
}

impl From<ArticleOfflineStatus> for OfflineStatusDto {
    fn from(status: ArticleOfflineStatus) -> Self {
        Self {
            availability: availability_name(status.availability),
            label: status.label,
            description: status.description,
            pack_revision: status.pack_revision,
            saved: status.saved.map(SavedArticleDto::from),
            pack_adds_images: status.pack_adds_images,
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveOutcomeDto {
    saved: SavedArticleDto,
    downloaded_bytes: u64,
    shared_image_bytes: u64,
    replaced_revision: Option<u64>,
    missing_images: u64,
}

impl From<SaveOutcome> for SaveOutcomeDto {
    fn from(outcome: SaveOutcome) -> Self {
        Self {
            saved: outcome.saved.into(),
            downloaded_bytes: outcome.downloaded_bytes,
            shared_image_bytes: outcome.shared_image_bytes,
            replaced_revision: outcome.replaced_revision,
            missing_images: outcome.missing_images,
        }
    }
}

fn save_message(error: LibraryError) -> String {
    if let LibraryError::Storage { detail } = &error {
        return crate::offline_packs::with_detail(
            "Storage error. Check free space and try again. Nothing was saved.",
            detail,
        );
    }
    match error {
        LibraryError::Network => {
            "Could not download the article and its images. Check the connection and try again. Nothing was saved."
        }
        LibraryError::Cancelled => "Save cancelled. Nothing was saved.",
        LibraryError::MediaInvalid => {
            "An image of this article failed verification, so the article was not saved."
        }
        LibraryError::ArticleTooComplex => {
            "This article is too large or too deeply nested to display safely, so it was not saved."
        }
        LibraryError::VerificationFailed => {
            "Wikipedia's reply could not be verified, so the article was not saved."
        }
        _ => "This article cannot be saved.",
    }
    .to_owned()
}

/// Progress events (`offline-save-progress`, bytes downloaded so far) and
/// the shared cancel flag.
struct Progress {
    app: tauri::AppHandle,
    cancel: Arc<AtomicBool>,
}

impl DownloadObserver for Progress {
    fn progress(&self, done_bytes: u64, _total_bytes: u64) {
        let _ = self.app.emit("offline-save-progress", done_bytes);
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Offline worker stopped".to_owned())?
}

/// Where an article is available offline. `cached` is whether the reader
/// shows a copy it fetched online (kept only in memory).
#[tauri::command]
pub async fn offline_article_status(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
    cached: bool,
) -> Result<OfflineStatusDto, String> {
    blocking(move || {
        library(&app)?
            .article_offline_status(project, page_id, cached)
            .map(OfflineStatusDto::from)
            .map_err(|_| "Offline status unavailable.".to_owned())
    })
    .await
}

/// Save the current revision with all its images. One save at a time.
#[tauri::command]
pub async fn save_offline_article(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
    gate: tauri::State<'_, crate::network_gate::NetworkGate>,
) -> Result<SaveOutcomeDto, String> {
    let state = app.state::<OfflineSaveState>();
    let cancel = state.cancel.clone();
    // Work offline stops a save in progress: it sets the same flag Cancel does.
    let stop = cancel.clone();
    let request = gate.begin(move || stop.store(true, Ordering::SeqCst))?;
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("Another article is being saved.".into());
    }
    cancel.store(false, Ordering::SeqCst);
    // Work offline may have been switched on between begin and here.
    if request.cancelled() {
        cancel.store(true, Ordering::SeqCst);
    }
    let worker = app.clone();
    let result = blocking(move || {
        let observer = Arc::new(Progress {
            app: worker.clone(),
            cancel,
        });
        library(&worker)?
            .save_article_offline(project, page_id, observer)
            .map_err(save_message)?
            .map(SaveOutcomeDto::from)
            .ok_or_else(|| "This article no longer exists on Wikipedia.".to_owned())
    })
    .await;
    app.state::<OfflineSaveState>()
        .busy
        .store(false, Ordering::SeqCst);
    request.deliver(result)
}

/// Save the installed pack's copy of an article, with no network request, so
/// it is not held back by Work offline (owner decision 18b). `None` if no
/// installed pack holds the page.
#[tauri::command]
pub async fn save_pack_offline_article(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
) -> Result<Option<SaveOutcomeDto>, String> {
    blocking(move || {
        library(&app)?
            .save_pack_article_offline(project, page_id)
            .map(|outcome| outcome.map(SaveOutcomeDto::from))
            .map_err(save_message)
    })
    .await
}

#[tauri::command]
pub fn cancel_offline_save(state: tauri::State<'_, OfflineSaveState>) {
    state.cancel.store(true, Ordering::SeqCst);
}

/// Remove a saved article; images a pack or another saved article lists
/// stay. Returns whether it was saved.
#[tauri::command]
pub async fn remove_saved_offline_article(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
) -> Result<bool, String> {
    blocking(move || {
        library(&app)?
            .remove_saved_article(project, page_id)
            .map_err(|_| "The saved article could not be removed.".to_owned())
    })
    .await
}

#[tauri::command]
pub async fn list_saved_offline_articles(
    app: tauri::AppHandle,
) -> Result<Vec<SavedArticleDto>, String> {
    blocking(move || {
        Ok(library(&app)?
            .list_saved_articles()
            .map_err(|_| "Saved articles are unavailable.".to_owned())?
            .into_iter()
            .map(SavedArticleDto::from)
            .collect())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_save_failure_says_nothing_was_saved_or_why() {
        for error in [
            LibraryError::Network,
            LibraryError::Cancelled,
            LibraryError::Storage {
                detail: "saving an article: SQLITE_FULL (13)".into(),
            },
        ] {
            assert!(
                save_message(error.clone()).contains("Nothing was saved"),
                "{error:?}"
            );
        }
        for error in [
            LibraryError::MediaInvalid,
            LibraryError::ArticleTooComplex,
            LibraryError::VerificationFailed,
        ] {
            assert!(save_message(error.clone()).contains("not saved"), "{error:?}");
        }
    }

    #[test]
    fn the_pack_save_command_is_registered_and_the_reply_carries_missing_images() {
        assert!(include_str!("lib.rs").contains("saved_offline::save_pack_offline_article,"));
        let reply = serde_json::to_value(SaveOutcomeDto::from(SaveOutcome {
            saved: SavedArticleInfo {
                project: "enwiki".into(),
                page_id: 1,
                revision_id: 2,
                title: "T".into(),
                saved_at: 3,
                images: 4,
                total_bytes: 5,
            },
            downloaded_bytes: 0,
            shared_image_bytes: 0,
            replaced_revision: None,
            missing_images: 4,
        }))
        .unwrap();
        assert_eq!(reply["missingImages"], 4);
    }

    #[test]
    fn availability_names_are_the_ones_the_frontend_expects() {
        let names: Vec<_> = [
            OfflineAvailability::PackOwned,
            OfflineAvailability::Saved,
            OfflineAvailability::CachedOnly,
            OfflineAvailability::OnlineOnly,
        ]
        .into_iter()
        .map(availability_name)
        .collect();
        assert_eq!(names, ["pack", "saved", "cached", "online"]);
        let frontend = include_str!("../../src/offlineArticle.ts");
        for name in names {
            assert!(frontend.contains(&format!("\"{name}\"")), "{name}");
        }
    }
}
