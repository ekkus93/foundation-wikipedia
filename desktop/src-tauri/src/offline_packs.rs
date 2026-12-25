//! DUI-001: installed offline packs on the desktop.
//!
//! The desktop uses the same shared `OfflineLibrary` as Android (verified
//! install into one library, offline search and reading across every
//! installed pack; ADR 0012), in a private folder of the app's data
//! directory. Pack HTML is untrusted: it is sanitized with the pack
//! sanitizer, which points images at the app's `packimage` scheme and turns
//! article links into `https://foundation.invalid/wiki/<Title>` for in-app
//! navigation. Nothing here uses the network.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use wiki_ffi::android::{
    pack_trust_description, pack_trust_label, DownloadObserver, InstallReviewer, LibraryError, LibraryPack, LibraryUpgradeObserver,
    OfflineLibrary,
    PackCondition, PackKind, PackReview, PackSource, RepairKind, SearchIndexState, VolumeDependency, VolumeStatus,
};

/// Packs larger than this are refused by the import dialog (the shared
/// library's own limit).
const MAX_PACK_BYTES: u64 = 8 << 30;

/// The app's one offline library, opened on first use.
#[derive(Default)]
pub struct OfflineLibraryState(Mutex<Option<Arc<OfflineLibrary>>>, Arc<UpgradeWatch>);

/// REM-021.4: how the library's upgrade is going, for the window to ask
/// while the command that opened the library is still waiting.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LibraryUpgradeStatus {
    /// The library is open: there is nothing more to ask about.
    opened: bool,
    /// (rows copied, rows in all) of a running upgrade; (0, 0) until counted.
    progress: Option<(u64, u64)>,
    /// Why the upgrade was refused for lack of space.
    no_room: Option<String>,
}

#[derive(Default)]
struct UpgradeWatch(Mutex<LibraryUpgradeStatus>);

impl UpgradeWatch {
    fn status(&self) -> LibraryUpgradeStatus {
        self.0.lock().map(|status| status.clone()).unwrap_or_default()
    }

    fn set(&self, status: LibraryUpgradeStatus) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = status;
        }
    }

    fn opening(&self) {
        self.set(LibraryUpgradeStatus::default());
    }

    /// The opening ended, with `error` if it failed.
    fn finished(&self, error: Option<&LibraryError>) {
        self.set(LibraryUpgradeStatus {
            opened: error.is_none(),
            progress: None,
            no_room: error
                .filter(|error| matches!(error, LibraryError::NoRoomToUpgrade { .. }))
                .map(|error| message(error.clone())),
        });
    }
}

impl LibraryUpgradeObserver for UpgradeWatch {
    fn progress(&self, done: u64, total: u64) {
        self.set(LibraryUpgradeStatus {
            progress: Some((done, total)),
            ..Default::default()
        });
    }
}

/// Never opens the library and never waits for it.
#[tauri::command]
pub fn offline_library_upgrade<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> LibraryUpgradeStatus {
    app.state::<OfflineLibraryState>().1.status()
}

#[cfg(test)]
impl OfflineLibraryState {
    /// As quitting the app does: close the library, once background work
    /// that shares it has finished. A library folder opens only once.
    pub(crate) fn close(&self) {
        let Some(library) = self.0.lock().unwrap().take() else {
            return;
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while Arc::strong_count(&library) > 1 {
            assert!(std::time::Instant::now() < deadline, "the library stayed in use");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

pub(crate) fn library<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<Arc<OfflineLibrary>, String> {
    let state = app.state::<OfflineLibraryState>();
    let mut slot = state.0.lock().map_err(|_| "Offline library unavailable")?;
    if let Some(library) = slot.as_ref() {
        return Ok(library.clone());
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "Cannot find the app data directory")?
        .join("offline-library");
    std::fs::create_dir_all(&dir).map_err(|_| "Cannot create the offline library folder")?;
    state.1.opening();
    let opened = OfflineLibrary::new_reporting_upgrade(
        dir.to_string_lossy().into_owned(),
        state.1.clone(),
    );
    state.1.finished(opened.as_ref().err());
    let library = opened.map_err(message)?;
    *slot = Some(library.clone());
    warm_search(library.clone());
    merge_search_soon(library.clone());
    Ok(library)
}

/// REM-017.3: read the search index's article lengths and term index once,
/// on its own thread, right after opening, so the first search finds them
/// in memory instead of reading a page of the file for each article it
/// ranks. It changes nothing and holds the library one short step at a
/// time; a failure only means the first search reads those pages itself.
fn warm_search(library: Arc<OfflineLibrary>) {
    struct Never;
    impl DownloadObserver for Never {
        fn progress(&self, _done: u64, _total: u64) {}
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    std::thread::spawn(move || {
        let _ = library.warm_search_index(Arc::new(Never));
    });
}

/// REM-017.3: merge the library's search index a few seconds from now, on
/// its own thread, so the first search after a launch reads fewer index
/// segments. Called after opening and after installs and removals; one run
/// at a time, and one that is already waiting or running covers a call that
/// arrives meanwhile. The merge runs in short committed steps and changes no
/// search result: searching, reading and installing carry on while it
/// runs, and quitting or a crash leaves the index whole for the next call.
pub(crate) fn merge_search_soon(library: Arc<OfflineLibrary>) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    struct Never;
    impl DownloadObserver for Never {
        fn progress(&self, _done: u64, _total: u64) {}
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        // A failure leaves the index as it was; the next call tries again.
        let _ = library.merge_search_index(Arc::new(Never));
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// ADR 0010: the bundled embedding model, a Tauri resource.
const EMBEDDING_MODEL_RESOURCE: &str = "models/all-minilm.gguf";

/// Load the bundled embedding model into the library once per process.
/// False if this build has none (chat then uses keyword search alone).
fn ensure_embedding_model<R: tauri::Runtime>(app: &tauri::AppHandle<R>, library: &OfflineLibrary) -> bool {
    static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LOADED.get_or_init(|| {
        let Ok(path) = app.path().resolve(
            EMBEDDING_MODEL_RESOURCE,
            tauri::path::BaseDirectory::Resource,
        ) else {
            return false;
        };
        let Ok(path) = std::fs::canonicalize(path) else {
            return false;
        };
        library
            .set_embedding_model(path.to_string_lossy().into_owned())
            .is_ok()
    })
}

/// ADR 0010: prepare an opened pack article's passage vectors in the
/// background, so questions about it use hybrid retrieval. Seconds for a
/// long article; kept in memory only; reading never waits for it.
pub(crate) fn prepare_vectors_in_background<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    project: String, page_id: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Ok(library) = library(&app) else { return };
        if ensure_embedding_model(&app, &library) {
            let _ = library.prepare_article_vectors(project, page_id);
        }
    });
}

/// UPD-004: a pack another app version made, in plain words.
const NEEDS_NEWER_APP: &str = "This pack was made for a newer version of Foundation Library. Update the app to use it. Nothing was changed.";
/// UPD-004: the whole library was written by a later app version.
const LIBRARY_NEEDS_NEWER_APP: &str = "Your offline library was saved by a newer version of Foundation Library. Update the app to open it. Nothing was changed.";
const NO_LONGER_SUPPORTED: &str = "This pack uses an older format this version of Foundation Library no longer reads. Install a current copy of it. Nothing was changed.";

/// REM-021.6: a plain sentence, and under it what failed (the line the
/// interface shows quietly, `src/errorDetail.ts`).
pub(crate) fn with_detail(sentence: &str, detail: &str) -> String {
    format!("{sentence}\nDetails: {detail}")
}

/// Plain-language text for a failed pack operation.
fn message(error: LibraryError) -> String {
    if let LibraryError::Storage { detail } = &error {
        return with_detail("Storage error. Check free space and try again.", detail);
    }
    if let LibraryError::NoRoomToUpgrade { needed_bytes, free_bytes } = error {
        let gigabytes = |bytes: u64| format!("{:.1} GB", bytes as f64 / 1e9);
        return format!(
            "There is not enough free space to upgrade your library: {} is needed and {} is free. Your packs are untouched. Free some space and try again.",
            gigabytes(needed_bytes),
            gigabytes(free_bytes)
        );
    }
    match error {
        LibraryError::VerificationFailed => {
            "This pack failed verification: it is damaged or was modified. Nothing was installed."
        }
        LibraryError::UnsignedOfficialPack => {
            "This pack claims to be official but came without a verifiable publisher signature, so it was not installed."
        }
        LibraryError::ConfirmationRequired => "Import cancelled. Nothing was installed.",
        LibraryError::AlreadyInstalled => "This pack is already installed.",
        LibraryError::MediaInvalid => {
            "This pack's images are missing or damaged, so it was not installed."
        }
        LibraryError::ArticleTooComplex => {
            "This pack has an article too large or too deeply nested to display safely, so it was not installed."
        }
        LibraryError::NewerVersionInstalled => {
            "A newer version of this pack is already installed. Nothing was changed."
        }
        LibraryError::ImagesInUse => {
            "These images are used by installed article packs. Remove those packs first."
        }
        LibraryError::NotInstalled => "This pack is not installed.",
        LibraryError::NeedsNewerApp => NEEDS_NEWER_APP,
        LibraryError::LibraryNeedsNewerApp => LIBRARY_NEEDS_NEWER_APP,
        LibraryError::FormatNoLongerSupported => NO_LONGER_SUPPORTED,
        LibraryError::SearchNeedsRebuild => SEARCH_NEEDS_REBUILD,
        LibraryError::Cancelled => "Stopped. Nothing was changed.",
        _ => "The offline pack request was not valid.",
    }
    .to_owned()
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| "Offline pack worker stopped".to_owned())?
}

/// Ask the user for a `.wpack` file. `None` if they cancelled.
#[tauri::command]
pub async fn pick_offline_pack(app: tauri::AppHandle) -> Result<Option<String>, String> {
    blocking(move || {
        Ok(app
            .dialog()
            .file()
            .set_title("Import a Wikipedia pack")
            .add_filter("Wikipedia pack", &["wpack"])
            .blocking_pick_file()
            .and_then(|file| file.into_path().ok())
            .map(|path| path.to_string_lossy().into_owned()))
    })
    .await
}

/// `articles` or `images` (an image volume article packs share).
fn kind_name(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Articles => "articles",
        PackKind::Images => "images",
    }
}

#[derive(Serialize)]
pub struct PackReviewDto {
    digest: String,
    pack_id: String,
    kind: &'static str,
    project: String,
    lineage: String,
    version: u64,
    trust_label: String,
    trust_description: String,
    articles: u64,
    images: u64,
    declared_bytes: u64,
    license_notice: String,
    /// Installing it restores an installed pack that is missing or damaged.
    restores: bool,
}

struct FileSource(Mutex<std::fs::File>);

impl PackSource for FileSource {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        use std::io::Read;
        let mut buffer = vec![0; max_bytes as usize];
        let read = self
            .0
            .lock()
            .map_err(|_| LibraryError::SourceFailed)?
            .read(&mut buffer)
            .map_err(|_| LibraryError::SourceFailed)?;
        buffer.truncate(read);
        Ok(buffer)
    }
}

/// Captures the verified review and declines, so nothing is installed.
struct ReviewOnly(Mutex<Option<PackReview>>);

impl InstallReviewer for ReviewOnly {
    fn approve(&self, review: PackReview) -> bool {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(review);
        }
        false
    }
}

/// The packs the user last reviewed, in install order: each path with the
/// manifest identity they were shown.
#[derive(Default)]
pub struct ReviewedPacks(pub Mutex<Option<Vec<(PathBuf, String)>>>);

/// Approves only the pack whose identity the user reviewed.
struct SamePack(String);

impl InstallReviewer for SamePack {
    fn approve(&self, review: PackReview) -> bool {
        !self.0.is_empty() && review.digest == self.0
    }
}

/// Most files one review takes (a folder of a whole library's packs).
const MAX_REVIEW_FILES: usize = 4096;

fn pack_path(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    if !path.is_absolute() || !path.is_file() {
        return Err("Choose a .wpack file.".to_owned());
    }
    Ok(path)
}

/// Ask the user for a folder and list the `.wpack` files in it (a
/// Pack Builder export, or a copied set of packs). `None` if cancelled.
#[tauri::command]
pub async fn pick_offline_pack_folder(
    app: tauri::AppHandle,
) -> Result<Option<Vec<String>>, String> {
    blocking(move || {
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Import a folder of Wikipedia packs")
            .blocking_pick_folder()
            .and_then(|folder| folder.into_path().ok())
        else {
            return Ok(None);
        };
        folder_packs(&folder).map(Some)
    })
    .await
}

/// The `.wpack` files in `folder`, by name.
pub(crate) fn folder_packs(folder: &std::path::Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(|_| "The folder could not be read.")? {
        let entry = entry.map_err(|_| "The folder could not be read.")?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') || !name.ends_with(".wpack") {
            continue;
        }
        if entry.file_type().is_ok_and(|kind| kind.is_file()) {
            files.push(entry.path().to_string_lossy().into_owned());
        }
        if files.len() > MAX_REVIEW_FILES {
            return Err("The folder holds too many packs to import at once.".to_owned());
        }
    }
    if files.is_empty() {
        return Err("The folder holds no .wpack files.".to_owned());
    }
    files.sort();
    Ok(files)
}

#[derive(Serialize)]
pub struct SetReviewDto {
    /// The packs to install, image volumes first.
    packs: Vec<PackReviewDto>,
    /// Packs among the files that are installed already (skipped).
    already_installed: Vec<String>,
}

/// TRUST-002: both texts follow the trust status itself, never a label
/// that came with it, so a pack can only ever show its own status.
fn review_dto(review: PackReview) -> PackReviewDto {
    PackReviewDto {
        trust_label: pack_trust_label(review.trust),
        trust_description: pack_trust_description(review.trust),
        digest: review.digest,
        pack_id: review.pack_id,
        kind: kind_name(review.kind),
        project: review.project,
        lineage: review.lineage,
        version: review.version,
        articles: review.articles,
        images: review.images,
        declared_bytes: review.declared_bytes,
        license_notice: review.license_notice,
        restores: review.restores,
    }
}

/// What [`review_offline_packs`] does for a library: verify the headers of
/// `paths` and return each reviewed pack (image volumes first) with the
/// names of files that are already installed.
fn review_set(
    library: &OfflineLibrary,
    paths: &[String],
) -> Result<(Vec<(PathBuf, PackReview)>, Vec<String>), String> {
    let mut reviewed = Vec::new();
    let mut already_installed = Vec::new();
    for path in paths {
        let path = pack_path(path)?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file =
            std::fs::File::open(&path).map_err(|_| format!("{name} could not be read."))?;
        let reviewer = Arc::new(ReviewOnly(Mutex::new(None)));
        let result = library.install_pack_stream(
            Arc::new(FileSource(Mutex::new(file))),
            reviewer.clone(),
            MAX_PACK_BYTES,
        );
        let review = reviewer.0.lock().ok().and_then(|mut slot| slot.take());
        match (result, review) {
            (Err(LibraryError::ConfirmationRequired), Some(review)) => {
                reviewed.push((path, review));
            }
            (Err(LibraryError::AlreadyInstalled), _) => already_installed.push(name),
            (Err(error), _) => return Err(format!("{name}: {}", message(error))),
            (Ok(_), _) => return Err("A pack was installed without review.".to_owned()),
        }
    }
    reviewed.sort_by_key(|(path, review)| (review.kind != PackKind::Images, path.clone()));
    Ok((reviewed, already_installed))
}

/// Verify the headers of `paths` (one file, a folder's files or a built
/// set) and describe them for the user's confirmation, without installing
/// anything (content is verified on install). Image volumes come first, so
/// installing in order never leaves an article pack waiting for images.
#[tauri::command]
pub async fn review_offline_packs<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    paths: Vec<String>,
) -> Result<SetReviewDto, String> {
    blocking(move || {
        if paths.is_empty() || paths.len() > MAX_REVIEW_FILES {
            return Err("Choose one or more .wpack files.".to_owned());
        }
        let (reviewed, already_installed) = review_set(&*library(&app)?, &paths)?;
        // Remember exactly which packs the user is shown, so install can
        // refuse a different file at the same path.
        if let Ok(mut slot) = app.state::<ReviewedPacks>().0.lock() {
            *slot = Some(
                reviewed
                    .iter()
                    .map(|(path, review)| (path.clone(), review.digest.clone()))
                    .collect(),
            );
        }
        Ok(SetReviewDto {
            packs: reviewed
                .into_iter()
                .map(|(_, review)| review_dto(review))
                .collect(),
            already_installed,
        })
    })
    .await
}

/// What [`install_offline_packs`] does for a library: install the reviewed
/// `(path, identity)` packs in order and return their digests.
fn install_reviewed(
    library: &OfflineLibrary,
    reviewed: Vec<(PathBuf, String)>,
) -> Result<Vec<String>, String> {
    let mut installed = Vec::new();
    let mut failed = Vec::new();
    for (path, identity) in reviewed {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        match install_one(library, &path, identity) {
            Ok(digest) => installed.push(digest),
            Err(why) => failed.push(format!("{name} was not installed: {why}")),
        }
    }
    let Some(first) = failed.first() else {
        return Ok(installed);
    };
    let others = match failed.len() - 1 {
        0 => String::new(),
        more => format!(" {more} more were not installed."),
    };
    Err(format!(
        "{first}{others} Packs installed: {}.",
        installed.len()
    ))
}

/// Install one reviewed pack and return its digest, or say why not.
fn install_one(
    library: &OfflineLibrary,
    path: &std::path::Path,
    identity: String,
) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|_| "it could not be read.".to_owned())?;
    library
        .install_pack_stream(
            Arc::new(FileSource(Mutex::new(file))),
            Arc::new(SamePack(identity)),
            MAX_PACK_BYTES,
        )
        .map(|pack| pack.digest)
        .map_err(|error| match error {
            LibraryError::ConfirmationRequired => {
                "it changed after it was reviewed; review it again.".to_owned()
            }
            other => message(other),
        })
}

/// Install the packs the user just reviewed and confirmed, in order (each
/// verified in full; a newer version replaces the installed one of its
/// lineage). Returns their digests. The files are read, never moved. A pack
/// that fails does not stop the others (a damaged image volume leaves its
/// article packs installed, as Android's folder import does); the error
/// then names it and counts what was installed.
#[tauri::command]
pub async fn install_offline_packs<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<Vec<String>, String> {
    blocking(move || {
        let reviewed = app
            .state::<ReviewedPacks>()
            .0
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        let Some(reviewed) = reviewed.filter(|packs| !packs.is_empty()) else {
            return Err("Review the packs before installing them.".to_owned());
        };
        let library = library(&app)?;
        let installed = install_reviewed(&library, reviewed);
        // One merge for the batch (also after a failure: the other packs
        // are installed).
        merge_search_soon(library);
        installed
    })
    .await
}

#[derive(Serialize)]
pub struct InstalledPackDto {
    /// The pack's identity, used to remove it and list its notices.
    digest: String,
    pack_id: String,
    kind: &'static str,
    project: String,
    lineage: String,
    version: u64,
    trust_label: String,
    trust_description: String,
    articles: u64,
    images: u64,
    bytes: u64,
    /// Article packs: image volumes they use that are not installed.
    missing_volumes: Vec<String>,
    /// Article packs: every image volume they name, with its state (REM-014).
    volumes: Vec<VolumeDto>,
    /// Its text is installed and read; says nothing about images.
    text_installed: bool,
    /// Every image volume it names is present.
    images_complete: bool,
    /// What can be done about each volume that is not present.
    repair_actions: Vec<RepairActionDto>,
    /// False when the pack's file has gone or it failed verification; it is
    /// not read until it returns or verifies again.
    available: bool,
    /// Why it is not read: "ready", "missing", "failed-verification" or
    /// "damaged" (REM-003, REM-005).
    condition: &'static str,
}

/// One image volume an article pack names, with its state: "present",
/// "not-installed", "file-missing", "damaged", "failed-verification" or
/// "other-source".
#[derive(Serialize)]
pub struct VolumeDto {
    lineage: String,
    status: &'static str,
}

/// A named repair: "download-official-volume", "import-volume-file" or
/// "restore-volume-file", for the volume of that lineage.
#[derive(Serialize)]
pub struct RepairActionDto {
    kind: &'static str,
    lineage: String,
}

/// An image an article uses that cannot be shown, with the volume that
/// should hold it (`volume` is absent for an older pack with no per-image map).
#[derive(Serialize)]
pub struct UnavailableImageDto {
    file: String,
    sha256: String,
    volume: Option<VolumeDto>,
}

/// A visual the pack deliberately left out under an accepted category
/// (REM-014.2): `category` is its stable code, e.g. `too-large`.
#[derive(Serialize)]
pub struct OmittedImageDto {
    file: String,
    category: &'static str,
    label: String,
    reason: String,
}

fn omitted_dto(image: wiki_ffi::android::OmittedImage) -> OmittedImageDto {
    use wiki_ffi::android::OmissionCategory as C;
    OmittedImageDto {
        file: image.file,
        category: match image.category {
            C::NoLicence => "no-licence",
            C::Unverifiable => "unverifiable",
            C::TooLarge => "too-large",
            C::NotConvertible => "not-convertible",
            C::MapNotDrawn => "map-not-drawn",
        },
        label: image.label,
        reason: image.reason,
    }
}

fn volume_dto(volume: VolumeDependency) -> VolumeDto {
    VolumeDto {
        lineage: volume.lineage,
        status: match volume.status {
            VolumeStatus::Present => "present",
            VolumeStatus::NotInstalled => "not-installed",
            VolumeStatus::FileMissing => "file-missing",
            VolumeStatus::Damaged => "damaged",
            VolumeStatus::FailedVerification => "failed-verification",
            VolumeStatus::OtherSource => "other-source",
        },
    }
}

fn repair_action_dto(action: wiki_ffi::android::RepairAction) -> RepairActionDto {
    RepairActionDto {
        kind: match action.kind {
            RepairKind::DownloadOfficialVolume => "download-official-volume",
            RepairKind::ImportVolumeFile => "import-volume-file",
            RepairKind::RestoreVolumeFile => "restore-volume-file",
        },
        lineage: action.lineage,
    }
}

/// One installed pack as Settings lists it; both trust texts follow its
/// trust status (TRUST-002), as in [`review_dto`].
fn installed_pack_dto(pack: LibraryPack) -> InstalledPackDto {
    InstalledPackDto {
        trust_label: pack_trust_label(pack.trust),
        trust_description: pack_trust_description(pack.trust),
        condition: match pack.condition {
            PackCondition::Ready => "ready",
            PackCondition::Missing => "missing",
            PackCondition::FailedVerification => "failed-verification",
            PackCondition::Damaged => "damaged",
        },
        digest: pack.digest,
        pack_id: pack.pack_id,
        kind: kind_name(pack.kind),
        project: pack.project,
        lineage: pack.lineage,
        version: pack.version,
        articles: pack.articles,
        images: pack.images,
        bytes: pack.bytes,
        missing_volumes: pack.missing_volumes,
        volumes: pack.volumes.into_iter().map(volume_dto).collect(),
        text_installed: pack.text_installed,
        images_complete: pack.images_complete,
        repair_actions: pack
            .repair_actions
            .into_iter()
            .map(repair_action_dto)
            .collect(),
        available: pack.available,
    }
}

#[tauri::command]
pub async fn list_offline_packs<R: tauri::Runtime>(app: tauri::AppHandle<R>) -> Result<Vec<InstalledPackDto>, String> {
    blocking(move || {
        Ok(library(&app)?
            .list_packs()
            .map_err(message)?
            .into_iter()
            .map(installed_pack_dto)
            .collect())
    })
    .await
}

/// Whether packs from before the single library (ADR 0012) are still on
/// disk; they are not read and can only be removed.
/// Shown when search is refused because its index must be rebuilt (REM-006).
const SEARCH_NEEDS_REBUILD: &str = "Search needs rebuilding. You can still open articles. Choose Rebuild search in Settings › Wikipedia & Offline Data.";

/// Whether search covers the library (REM-006): "ready", "missing",
/// "incompatible", "stale", "incomplete" or "corrupt". `deep` also checks
/// the whole index.
#[tauri::command]
pub async fn offline_search_state(
    app: tauri::AppHandle,
    deep: bool,
) -> Result<&'static str, String> {
    blocking(move || {
        let library = library(&app)?;
        let state = if deep {
            library.check_search(true)
        } else {
            library.search_state()
        };
        Ok(match state {
            SearchIndexState::Ready => "ready",
            SearchIndexState::Missing => "missing",
            SearchIndexState::Incompatible => "incompatible",
            SearchIndexState::Stale => "stale",
            SearchIndexState::Incomplete => "incomplete",
            SearchIndexState::Corrupt => "corrupt",
        })
    })
    .await
}

#[derive(Default)]
pub struct SearchRebuildState(Mutex<Option<Arc<SearchRebuildProgress>>>);

struct SearchRebuildProgress {
    channel: Channel<(u64, u64)>,
    cancelled: AtomicBool,
}

impl wiki_ffi::android::DownloadObserver for SearchRebuildProgress {
    fn progress(&self, done: u64, total: u64) {
        let _ = self.channel.send((done, total));
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Rebuild search from the installed packs (REM-006), with no network. The
/// result says how many articles are searchable and which packs were found
/// damaged.
#[tauri::command]
pub async fn rebuild_offline_search(
    app: tauri::AppHandle,
    progress: Channel<(u64, u64)>,
) -> Result<String, String> {
    let state = app.state::<SearchRebuildState>();
    let observer = Arc::new(SearchRebuildProgress {
        channel: progress,
        cancelled: AtomicBool::new(false),
    });
    {
        let mut active = state.0.lock().map_err(|_| "Search rebuild is unavailable.")?;
        if active.is_some() {
            return Err("A search rebuild is already running.".to_owned());
        }
        *active = Some(observer.clone());
    }
    let worker_app = app.clone();
    let result = blocking(move || {
        let _ = observer.channel.send((0, 0));
        let library = library(&worker_app)?;
        let result = match library.rebuild_search(observer) {
            Ok(result) => result,
            Err(LibraryError::Cancelled) => return Ok("Search rebuild canceled.".to_owned()),
            Err(error) => return Err(message(error)),
        };
        let mut text = format!("Search rebuilt: {} articles are searchable.", result.articles);
        if !result.damaged_packs.is_empty() {
            text.push_str(&format!(
                " {} pack(s) could not be read and are now marked damaged; import them again to restore them.",
                result.damaged_packs.len()
            ));
        }
        Ok(text)
    })
    .await;
    *state.0.lock().map_err(|_| "Search rebuild is unavailable.")? = None;
    result
}

#[tauri::command]
pub fn cancel_offline_search_rebuild(app: tauri::AppHandle, channel_id: u32) -> Result<(), String> {
    let state = app.state::<SearchRebuildState>();
    let active = state.0.lock().map_err(|_| "Search rebuild is unavailable.")?;
    if let Some(observer) = active.as_ref().filter(|observer| observer.channel.id() == channel_id) {
        observer.cancelled.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub async fn has_legacy_offline_packs(app: tauri::AppHandle) -> Result<bool, String> {
    blocking(move || Ok(library(&app)?.has_legacy_packs())).await
}

/// Delete the packs from before the single library.
#[tauri::command]
pub async fn remove_legacy_offline_packs(app: tauri::AppHandle) -> Result<(), String> {
    blocking(move || library(&app)?.remove_legacy_packs().map_err(message)).await
}

/// One image credit shown on the licence and credits screen (SEC-002).
#[derive(Serialize)]
pub struct PackCreditDto {
    file: String,
    creator: String,
    license: String,
    source_link: Option<String>,
    note: Option<String>,
}

/// The licence and image credits of an installed pack (SEC-002), all plain
/// text read from the pack on disk.
#[derive(Serialize)]
pub struct PackNoticesDto {
    license_name: String,
    license_link: Option<String>,
    total_credits: u64,
    truncated: bool,
    offset: u64,
    credits: Vec<PackCreditDto>,
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

fn notices_dto(notices: wiki_ffi::android::PackNotices) -> PackNoticesDto {
    PackNoticesDto {
        license_name: notices.license_name,
        license_link: non_empty(notices.license_link),
        total_credits: notices.total_credits,
        truncated: notices.truncated,
        offset: notices.offset,
        credits: notices
            .credits
            .into_iter()
            .map(|credit| PackCreditDto {
                file: credit.file,
                creator: credit.creator,
                license: credit.license,
                source_link: non_empty(credit.source_link),
                note: non_empty(credit.note),
            })
            .collect(),
    }
}

fn notices_message(error: LibraryError) -> String {
    match error {
        LibraryError::NotInstalled => "This pack is not installed.".to_owned(),
        other => message(other),
    }
}

/// The text licence the pack declares and a page of its image credits, for
/// any installed pack, with no network.
#[tauri::command]
pub async fn offline_pack_notices(
    app: tauri::AppHandle,
    digest: String,
    offset: u64,
    limit: u32,
) -> Result<PackNoticesDto, String> {
    blocking(move || {
        library(&app)?
            .pack_notices(digest, offset, limit)
            .map(notices_dto)
            .map_err(notices_message)
    })
    .await
}

#[tauri::command]
pub async fn remove_offline_pack(app: tauri::AppHandle, digest: String) -> Result<(), String> {
    blocking(move || {
        let library = library(&app)?;
        let removed = library.remove_pack(digest).map_err(message);
        merge_search_soon(library);
        removed
    })
    .await
}

/// Search every installed pack (no network). `(project, page ID, title)`.
#[tauri::command]
pub async fn search_offline_packs<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    query: String,
) -> Result<Vec<(String, u64, String)>, String> {
    blocking(move || search_installed(&*library(&app)?, query)).await
}

/// What [`search_offline_packs`] does for a library.
fn search_installed(
    library: &OfflineLibrary,
    query: String,
) -> Result<Vec<(String, u64, String)>, String> {
    Ok(library
        .search(query, 20)
        .map_err(message)?
        .into_iter()
        .map(|hit| (hit.project, hit.page_id, hit.title))
        .collect())
}

/// `(page ID, revision ID, title, sanitized body HTML)` of an installed
/// article, or `None` if no installed pack has it.
/// Page ID, revision ID, title, HTML, the images it uses that cannot be
/// shown (REM-014), and what its pack deliberately left out (REM-014.2).
pub type OfflineArticle = Option<PackArticle>;

/// One installed article, as [`OfflineArticle`] describes.
pub type PackArticle = (
    u64,
    u64,
    String,
    String,
    Vec<UnavailableImageDto>,
    Vec<OmittedImageDto>,
);

/// Where the article frame loads pack images: the app's `packimage`
/// scheme, which Tauri exposes as `http://packimage.localhost/` on Windows.
pub const PACK_IMAGE_BASE: &str = if cfg!(windows) {
    "http://packimage.localhost/"
} else {
    "packimage://localhost/"
};

fn sanitized(page: wiki_ffi::android::ArticlePage) -> PackArticle {
    // `open_page_for_display` has already sanitized the body (TRUST-003).
    (
        page.page_id,
        page.revision_id,
        page.display_title,
        with_attribution(page.html, &page.attribution_html),
        page.unavailable_images
            .into_iter()
            .map(|image| UnavailableImageDto {
                file: image.file,
                sha256: image.sha256,
                volume: image.volume.map(volume_dto),
            })
            .collect(),
        page.omitted_images.into_iter().map(omitted_dto).collect(),
    )
}

/// The page body followed by its attribution section (SEC-002).
fn with_attribution(body: String, attribution: &str) -> String {
    format!("{body}{attribution}")
}

/// Serve `packimage://localhost/<sha256>` from the installed image volumes
/// (or a saved article), re-hashed;
/// anything else is 404. Only `GET` of a bare digest path is answered.
pub fn pack_image_response(
    app: &tauri::AppHandle,
    request: &tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    let not_found = || {
        tauri::http::Response::builder()
            .status(404)
            .body(Vec::new())
            .expect("static response")
    };
    if request.method() != tauri::http::Method::GET {
        return not_found();
    }
    if request.uri().path() == MATH_FONT_PATH {
        return math_font_response();
    }
    let digest = request.uri().path().trim_start_matches('/');
    let Ok(library) = library(app) else {
        return not_found();
    };
    match library.read_image(digest.to_owned()) {
        Ok(Some(image)) => image_response(image),
        _ => not_found(),
    }
}

/// Where the article frame's stylesheet asks for the bundled math font
/// (REM-014.3).
pub const MATH_FONT_PATH: &str = "/fonts/stix_two_math.otf";

/// STIX Two Math 2.13 b171 (SIL Open Font License 1.1; the licence text
/// ships with the app). The same file the Android app bundles.
const MATH_FONT: &[u8] = include_bytes!("../../../android/app/src/main/res/font/stix_two_math.otf");

/// The bundled math font. The article frame is sandboxed (an opaque
/// origin), so a font load from it is a CORS request: the font, which
/// is public, allows any origin.
fn math_font_response() -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", "font/otf")
        .header("X-Content-Type-Options", "nosniff")
        .header("Access-Control-Allow-Origin", "*")
        .header("Cache-Control", "max-age=86400")
        .body(MATH_FONT.to_vec())
        .expect("static response")
}

/// A verified pack image as served to the reader: exactly its recorded
/// image type, never sniffed, and sandboxed so that even a polyglot (a
/// valid image header followed by HTML) can never run as a page.
fn image_response(image: wiki_ffi::android::PackImageFile) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", image.mime)
        .header("X-Content-Type-Options", "nosniff")
        .header(
            "Content-Security-Policy",
            wiki_store::pack_media::PACK_IMAGE_CSP,
        )
        .header("Cache-Control", "no-store")
        .body(image.bytes)
        .unwrap_or_else(|_| {
            tauri::http::Response::builder()
                .status(404)
                .body(Vec::new())
                .expect("static response")
        })
}

/// The official catalog's pack ID for an image volume's lineage, from the
/// last verified catalog (no network); null before the first refresh or
/// when the catalog does not list it (REM-014).
#[tauri::command]
pub async fn official_volume_pack_id(
    app: tauri::AppHandle,
    lineage: String,
) -> Result<Option<String>, String> {
    blocking(move || Ok(library(&app)?.official_volume_pack_id(lineage))).await
}

/// What [`open_offline_page`] does for a library: the article as the reader
/// shows it, with its images addressed through the app's image scheme.
fn display_page(
    library: &OfflineLibrary,
    project: String,
    page_id: u64,
) -> Result<OfflineArticle, String> {
    Ok(library
        .open_page_for_display(project, page_id, PACK_IMAGE_BASE)
        .map_err(message)?
        .map(sanitized))
}

#[tauri::command]
pub async fn open_offline_page<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    project: String,
    page_id: u64,
) -> Result<OfflineArticle, String> {
    blocking(move || {
        let page = display_page(&*library(&app)?, project.clone(), page_id)?;
        if page.is_some() {
            prepare_vectors_in_background(&app, project, page_id);
        }
        Ok(page)
    })
    .await
}

/// Resolve an in-pack article link (title or installed redirect).
#[tauri::command]
pub async fn open_offline_title(
    app: tauri::AppHandle,
    project: String,
    title: String,
) -> Result<OfflineArticle, String> {
    blocking(move || {
        let library = library(&app)?;
        let Some(page) = library
            .open_reader_title(project.clone(), title, false)
            .map_err(message)?
        else {
            return Ok(None);
        };
        let opened = library
            .open_page_for_display(project.clone(), page.page_id, PACK_IMAGE_BASE)
            .map_err(message)?
            .map(sanitized);
        if opened.is_some() {
            prepare_vectors_in_background(&app, project, page.page_id);
        }
        Ok(opened)
    })
    .await
}

#[cfg(test)]
mod upgrade_tests {
    use super::*;

    #[test]
    fn the_upgrade_status_follows_an_opening() {
        let watch = UpgradeWatch::default();
        watch.progress(3, 4);
        assert_eq!(watch.status().progress, Some((3, 4)));
        assert!(!watch.status().opened);

        watch.finished(Some(&LibraryError::NoRoomToUpgrade {
            needed_bytes: 1_500_000_000,
            free_bytes: 200_000_000,
        }));
        let refused = watch.status();
        assert_eq!((refused.opened, refused.progress), (false, None));
        assert_eq!(
            refused.no_room.as_deref(),
            Some("There is not enough free space to upgrade your library: 1.5 GB is needed and 0.2 GB is free. Your packs are untouched. Free some space and try again.")
        );

        // A later try starts clean.
        watch.opening();
        assert_eq!(watch.status(), LibraryUpgradeStatus::default());
        watch.finished(None);
        assert!(watch.status().opened);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiki_ffi::android::{pack_trust_label, PackTrust};

    /// REM-002.5: a build's output set (an article-pack folder as `wiki-pack`
    /// and the Pack Builder make it), driven through the functions the
    /// review, install, search and open commands call.
    mod build_output_set {
        use super::*;
        use std::path::Path;
        use wiki_model::{
            Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION,
        };
        use wiki_pack_builder::build_output::{complete_with, BuildOutput};
        use wiki_pack_builder::pack_build::{DumpSource, PackDefinition, DEFINITION_SCHEMA};
        use wiki_pack_builder::public_dump_pack::{
            write_dump_pack, DumpMediaStore, DumpPackIdentity,
        };

        const ARTICLES: [(u64, &str, &str); 5] = [
            (11, "Aardvark", "termites"),
            (12, "Bobbin", "spindle"),
            (13, "Cormorant", "fishing"),
            (14, "Dulcimer", "hammered"),
            (15, "Egret", "plumage"),
        ];

        fn article(page_id: u64, title: &str, word: &str) -> Article {
            Article {
                schema_version: ARTICLE_SCHEMA_VERSION,
                key: ArticleKey {
                    project: "enwiki".into(),
                    page_id,
                },
                revision: Revision {
                    revision_id: 7000 + page_id,
                    timestamp: "2026-11-01T00:00:00Z".into(),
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
                    content: BlockContent::Paragraph(format!("{title} is the word {word}.")),
                }],
                sections: vec![],
                references: vec![],
                links: vec![],
                media: vec![],
                rendered_html: format!("<article><h1>{title}</h1><p>{title} is the word {word}.</p></article>"),
                is_disambiguation: false,
                omitted_media: Vec::new(),
            }
        }

        fn definition() -> PackDefinition {
            PackDefinition {
                schema: DEFINITION_SCHEMA,
                definition_id: "desktop_set".into(),
                pack_id: "desktop-set".into(),
                name: "desktop-set".into(),
                project: "enwiki".into(),
                language: "en".into(),
                source: DumpSource {
                    generation: "2026-11-01".into(),
                    inventory_sha256: "ab".repeat(32),
                    member: "enwiki-20261101-pages-articles.xml.bz2".into(),
                    member_sha256: "ef".repeat(32),
                },
                include: Vec::new(),
                exclude: Vec::new(),
                categories: None,
                image_width: None,
            }
        }

        /// A set of several article packs (two articles to a pack) in
        /// `dir/set`, made by the build's own finishing step.
        fn build_set(dir: &Path) -> (PathBuf, Vec<BuildOutput>) {
            let media = DumpMediaStore::create(&dir.join("media")).unwrap();
            let articles: Vec<Article> = ARTICLES
                .iter()
                .map(|(page_id, title, word)| article(*page_id, title, word))
                .collect();
            let built = dir.join("built.wpack");
            write_dump_pack(
                &articles,
                &media,
                &DumpPackIdentity {
                    pack_id: "desktop-set",
                    project: "enwiki",
                    generation: "2026-11-01",
                    inventory_sha256: &"ab".repeat(32),
                    definition_sha256: &"cd".repeat(32),
                    definition_id: "desktop_set",
                },
                &dir.join("tree"),
                &mut std::fs::File::create(&built).unwrap(),
            )
            .unwrap();
            let folder = dir.join("set");
            let outputs = complete_with(&definition(), &built, &folder, 2).unwrap();
            (folder, outputs)
        }

        fn scratch(label: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!("desktop-{label}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn open_library(dir: &Path) -> Arc<OfflineLibrary> {
            OfflineLibrary::new(dir.join("offline-library").to_string_lossy().into_owned())
                .unwrap()
        }

        fn every_article_reads(library: &OfflineLibrary) {
            for (page_id, title, word) in ARTICLES {
                let hits = search_installed(library, title.to_owned()).unwrap();
                assert!(
                    hits.contains(&("enwiki".to_owned(), page_id, title.to_owned())),
                    "{title}: {hits:?}"
                );
                let by_body = search_installed(library, word.to_owned()).unwrap();
                assert!(by_body.iter().any(|hit| hit.1 == page_id), "{word}");
                let page = display_page(library, "enwiki".to_owned(), page_id)
                    .unwrap()
                    .unwrap_or_else(|| panic!("{title} did not open"));
                assert_eq!(page.2, title);
                assert!(page.3.contains(word), "{}", page.3);
            }
        }

        #[test]
        fn a_multi_pack_build_set_reviews_installs_restarts_and_reads() {
            let dir = scratch("set");
            let (folder, outputs) = build_set(&dir);
            let article_packs = outputs.iter().filter(|o| o.kind == "articles").count();
            assert!(article_packs >= 2, "{outputs:?}");
            let paths: Vec<String> = outputs
                .iter()
                .rev()
                .map(|o| folder.join(&o.file).to_string_lossy().into_owned())
                .collect();

            let library = open_library(&dir);
            // Review, as the commands do, then install exactly what was shown.
            let (reviewed, already) = review_set(&library, &paths).unwrap();
            assert!(already.is_empty());
            assert_eq!(reviewed.len(), outputs.len());
            assert!(library.list_packs().unwrap().is_empty(), "review installs nothing");
            let identities: Vec<(PathBuf, String)> = reviewed
                .iter()
                .map(|(path, review)| (path.clone(), review.digest.clone()))
                .collect();
            let digests = install_reviewed(&library, identities).unwrap();
            assert_eq!(digests.len(), outputs.len());
            for output in &outputs {
                assert!(digests.contains(&output.digest), "{}", output.file);
            }
            every_article_reads(&library);

            // The set is now installed: reviewing it again finds every pack
            // already there.
            let (again, already) = review_set(&library, &paths).unwrap();
            assert!(again.is_empty());
            assert_eq!(already.len(), outputs.len());

            // Restart: a new library on the same folder reads the same set.
            drop(library);
            let library = open_library(&dir);
            assert_eq!(library.list_packs().unwrap().len(), outputs.len());
            every_article_reads(&library);
            // Windows cannot delete the folder while the library holds its files open.
            drop(library);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn a_damaged_pack_in_the_set_is_refused_and_named() {
            let dir = scratch("damaged");
            let (folder, outputs) = build_set(&dir);
            let paths: Vec<String> = outputs
                .iter()
                .map(|o| folder.join(&o.file).to_string_lossy().into_owned())
                .collect();
            let library = open_library(&dir);
            let (reviewed, _) = review_set(&library, &paths).unwrap();
            let identities: Vec<(PathBuf, String)> = reviewed
                .iter()
                .map(|(path, review)| (path.clone(), review.digest.clone()))
                .collect();
            // Flip a byte near the end of the last pack after the review.
            let (last, _) = identities.last().unwrap().clone();
            let mut bytes = std::fs::read(&last).unwrap();
            let at = bytes.len() - 100;
            bytes[at] ^= 0xff;
            std::fs::write(&last, &bytes).unwrap();
            let name = last.file_name().unwrap().to_string_lossy().into_owned();
            let error = install_reviewed(&library, identities).unwrap_err();
            assert!(error.contains(&name), "{error}");
            let installed = format!("Packs installed: {}.", outputs.len() - 1);
            assert!(error.contains(&installed), "{error}");
            // The damaged pack is not offered; the others stay.
            assert_eq!(library.list_packs().unwrap().len(), outputs.len() - 1);
            // A pack file that is not a pack is refused at review.
            let garbage = dir.join("garbage.wpack");
            std::fs::write(&garbage, b"not a pack").unwrap();
            assert!(review_set(&library, &[garbage.to_string_lossy().into_owned()]).is_err());
            // A relative path is refused.
            assert_eq!(
                review_set(&library, &["set/a.wpack".to_owned()]).unwrap_err(),
                "Choose a .wpack file."
            );
            drop(library);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }

    #[test]
    fn a_pack_image_is_served_with_its_type_unsniffed_and_sandboxed() {
        let polyglot = b"\x89PNG\r\n\x1a\n<html><script>alert(1)</script></html>".to_vec();
        let response = image_response(wiki_ffi::android::PackImageFile {
            mime: "image/png".into(),
            bytes: polyglot.clone(),
        });
        let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
        assert_eq!(response.status(), 200);
        assert_eq!(header("Content-Type"), "image/png");
        assert_eq!(header("X-Content-Type-Options"), "nosniff");
        assert_eq!(
            header("Content-Security-Policy"),
            wiki_store::pack_media::PACK_IMAGE_CSP
        );
        assert!(header("Content-Security-Policy").contains("sandbox"));
        assert_eq!(header("Cache-Control"), "no-store");
        assert_eq!(response.body(), &polyglot);
    }

    #[test]
    fn pack_notices_reach_the_screen_as_plain_optional_text() {
        let dto = notices_dto(wiki_ffi::android::PackNotices {
            digest: "p".into(),
            license_name: "CC BY-SA 4.0".into(),
            license_link: String::new(),
            total_credits: 1,
            truncated: false,
            offset: 0,
            credits: vec![wiki_ffi::android::PackCredit {
                file: "A.png".into(),
                creator: "<b>Ann</b>".into(),
                license: "CC0".into(),
                source_link: String::new(),
                note: "Converted to WebP without loss of quality.".into(),
            }],
        });
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["license_name"], "CC BY-SA 4.0");
        assert!(json["license_link"].is_null());
        assert_eq!(json["credits"][0]["creator"], "<b>Ann</b>");
        assert!(json["credits"][0]["source_link"].is_null());
        assert_eq!(
            json["credits"][0]["note"],
            "Converted to WebP without loss of quality."
        );
    }

    #[test]
    fn notices_of_a_missing_or_badly_named_pack_are_refused_in_plain_words() {
        let dir = std::env::temp_dir().join(format!("pack-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let library = OfflineLibrary::new(dir.to_string_lossy().into_owned()).unwrap();
        let missing = library.pack_notices("0".repeat(64), 0, 10).unwrap_err();
        assert_eq!(notices_message(missing), "This pack is not installed.");
        let bad = library.pack_notices("../escape".into(), 0, 10).unwrap_err();
        assert_eq!(
            notices_message(bad),
            "The offline pack request was not valid."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_desktop_page_ends_with_the_attribution_section() {
        let page = wiki_ffi::android::ArticlePage {
            project: "enwiki".into(),
            page_id: 1,
            revision_id: 2,
            title: "T".into(),
            display_title: "T".into(),
            html: "<p>Body</p>".into(),
            images: Default::default(),
            still_images: vec![],
            attribution_html: "<section class=\"foundation-attribution\">credits</section>".into(),
            unavailable_images: vec![],
            omitted_images: vec![],
        };
        let (_, _, _, html, _, _) = sanitized(page);
        assert!(html.starts_with("<p>Body</p>"), "{html}");
        assert!(
            html.ends_with("<section class=\"foundation-attribution\">credits</section>"),
            "{html}"
        );
    }

    #[test]
    fn tree_sizes_count_files_without_following_links() {
        let dir = std::env::temp_dir().join(format!("tree-bytes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/one"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("a/b/two"), [0u8; 5]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/usr", dir.join("link")).unwrap();
        let mut budget = 100;
        assert_eq!(tree_bytes(&dir, &mut budget), 15);
        let mut tiny = 1;
        assert!(tree_bytes(&dir, &mut tiny) <= 15);
        assert_eq!(tree_bytes(&dir.join("missing"), &mut budget), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_existing_absolute_files_are_accepted_as_packs() {
        assert!(pack_path("relative/pack.wpack").is_err());
        assert!(pack_path("/definitely/not/here.wpack").is_err());
        let dir = std::env::temp_dir();
        assert!(pack_path(&dir.to_string_lossy()).is_err(), "a directory");
        let file = dir.join(format!("offline-packs-{}.wpack", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(pack_path(&file.to_string_lossy()).unwrap(), file);
        std::fs::remove_file(file).unwrap();
    }

    fn listed(trust: PackTrust, trust_label: &str, condition: PackCondition) -> wiki_ffi::android::LibraryPack {
        wiki_ffi::android::LibraryPack {
            digest: "a".repeat(64),
            pack_id: "enwiki-test-01".to_owned(),
            kind: PackKind::Articles,
            project: "enwiki".to_owned(),
            snapshot: "20261201".to_owned(),
            lineage: "enwiki/test/01".to_owned(),
            version: 1,
            trust,
            trust_label: trust_label.to_owned(),
            articles: 3,
            images: 0,
            bytes: 1024,
            missing_volumes: Vec::new(),
            volumes: Vec::new(),
            text_installed: condition == PackCondition::Ready,
            images_complete: true,
            repair_actions: Vec::new(),
            available: condition == PackCondition::Ready,
            condition,
        }
    }

    fn reviewed(trust: PackTrust, trust_label: &str) -> PackReview {
        PackReview {
            digest: "b".repeat(64),
            pack_id: "enwiki-test-01".to_owned(),
            kind: PackKind::Articles,
            project: "enwiki".to_owned(),
            lineage: "enwiki/test/01".to_owned(),
            version: 1,
            trust,
            trust_label: trust_label.to_owned(),
            articles: 3,
            images: 0,
            declared_bytes: 1024,
            license_notice: "CC BY-SA 4.0".to_owned(),
            restores: false,
        }
    }

    /// TRUST-002: a pack that failed verification is listed in Settings
    /// with the shared "Verification failed" label and description, and
    /// nothing else's.
    #[test]
    fn a_pack_that_failed_verification_shows_the_shared_failed_status() {
        let failed = PackTrust::VerificationFailed;
        let dto = installed_pack_dto(listed(failed, &pack_trust_label(failed), PackCondition::FailedVerification));
        assert_eq!(dto.trust_label, pack_trust_label(failed));
        assert_eq!(dto.trust_description, pack_trust_description(failed));
        assert_eq!(dto.condition, "failed-verification");
        assert!(!dto.available);
        for other in [PackTrust::VerifiedPublisher, PackTrust::CustomIntegrityVerified, PackTrust::NotYetChecked] {
            assert_ne!(dto.trust_label, pack_trust_label(other));
            assert_ne!(dto.trust_description, pack_trust_description(other));
        }
    }

    /// TRUST-002: a custom pack never shows the publisher status, in the
    /// import review or the Settings list, even if the label text it comes
    /// with says otherwise: both texts follow the trust status itself.
    #[test]
    fn a_custom_pack_never_shows_the_publisher_status() {
        let custom = PackTrust::CustomIntegrityVerified;
        let publisher = pack_trust_label(PackTrust::VerifiedPublisher);
        for label in [pack_trust_label(custom), publisher.clone()] {
            let review = review_dto(reviewed(custom, &label));
            let installed = installed_pack_dto(listed(custom, &label, PackCondition::Ready));
            for (shown, description) in [
                (&review.trust_label, &review.trust_description),
                (&installed.trust_label, &installed.trust_description),
            ] {
                assert_eq!(shown, &pack_trust_label(custom));
                assert_ne!(shown, &publisher);
                assert_eq!(description, &pack_trust_description(custom));
                assert!(!description.starts_with("Signed by the official publisher"));
            }
        }
    }

    #[test]
    fn failures_are_explained_without_claiming_trust() {
        let failed = message(LibraryError::VerificationFailed);
        assert!(failed.contains("Nothing was installed"));
        let official = message(LibraryError::UnsignedOfficialPack);
        assert!(official.contains("not installed"));
        assert!(!official.to_lowercase().contains("verified publisher"));
        assert!(message(LibraryError::ImagesInUse).contains("Remove those packs first"));
        assert!(message(LibraryError::NewerVersionInstalled).contains("Nothing was changed"));
        let search = message(LibraryError::SearchNeedsRebuild);
        assert!(search.contains("Rebuild search in Settings › Wikipedia & Offline Data"));
        assert!(search.contains("You can still open articles"));
        // UPD-004: another format is named, never called damage.
        assert!(message(LibraryError::NeedsNewerApp).contains("newer version"));
        assert!(message(LibraryError::FormatNoLongerSupported).contains("older format"));
        let library = message(LibraryError::LibraryNeedsNewerApp);
        assert!(library.contains("newer version") && library.contains("Update the app"));
        assert!(!library.contains("damaged") && !library.contains("not valid"));
        for text in [
            message(LibraryError::NeedsNewerApp),
            message(LibraryError::FormatNoLongerSupported),
        ] {
            assert!(!text.contains("damaged"), "{text}");
        }
    }
}

/// Bytes used on disk, by area (STATE-002 Storage settings).
#[derive(Serialize)]
pub struct StorageUsageDto {
    /// `(pack ID, bytes)` of each installed pack and image volume.
    packs: Vec<(String, u64)>,
    /// Partial downloads kept for resuming.
    downloads: u64,
    /// Interrupted-install residue (cleared automatically).
    staging: u64,
    /// Packs from before the single library, not read, removable.
    legacy: u64,
    /// The private reading-state database (bookmarks, history, chats, settings).
    personal_data: u64,
}

/// Sum regular-file sizes under `path`, never following symbolic links and
/// visiting at most `budget` entries.
fn tree_bytes(path: &std::path::Path, budget: &mut usize) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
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

#[tauri::command]
pub async fn offline_storage_usage(app: tauri::AppHandle) -> Result<StorageUsageDto, String> {
    blocking(move || {
        let base = app
            .path()
            .app_data_dir()
            .map_err(|_| "Cannot find the app data directory")?;
        let root = base.join("offline-library");
        let mut budget = 200_000;
        let mut packs: Vec<(String, u64)> = library(&app)?
            .list_packs()
            .map_err(message)?
            .into_iter()
            .map(|pack| (pack.pack_id, pack.bytes))
            .collect();
        packs.sort();
        // Only what removing the old packs frees: saved articles share
        // these folders and are not old packs (REM-001).
        let legacy = wiki_store::legacy_store::legacy_store_bytes(&root, budget);
        Ok(StorageUsageDto {
            packs,
            downloads: tree_bytes(&root.join("library-holding"), &mut budget),
            staging: tree_bytes(&root.join("library").join("incoming"), &mut budget),
            legacy,
            personal_data: tree_bytes(&base.join("reader-state"), &mut budget),
        })
    })
    .await
}

/// Where the app keeps its data, for the Advanced settings page.
#[tauri::command]
pub fn app_data_location(app: tauri::AppHandle) -> Result<String, String> {
    app.path()
        .app_data_dir()
        .map(|path| path.to_string_lossy().into_owned())
        .map_err(|_| "Cannot find the app data directory".to_owned())
}
