//! LOCAL-002: the downloadable on-device chat models, for the Android app.
//!
//! The models the app offers are pinned in `wiki_local_model::catalog`. A
//! download is opt-in, resumable, goes only to the pinned Hugging Face URL
//! (and one redirect to its download network), and is used only after its
//! size and SHA-256 matched. Installed models, the user's choice and partial
//! downloads live in `<data dir>/chat-models` and survive restarts. Inference
//! needs no network: the provider's locality is on-device.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use wiki_local_model::catalog::{self, ModelSpec};
use wiki_local_model::device::{self, DeviceFacts, Unqualified};
use wiki_local_model::runtime::OnDeviceModel;
use wiki_local_model::store::{ModelState, ModelStore, StoreError};
use wiki_local_model::LoadError;

use crate::pack_download::{download_resumable_from, Connector, DownloadError, Origin};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum OnDeviceModelError {
    /// Not a model the app offers, or a malformed request.
    InvalidInput,
    /// This phone cannot use the model (see the problems).
    Unqualified {
        problems: Vec<OnDeviceProblem>,
    },
    /// The download failed; a partial download is kept so a retry resumes.
    Network,
    Cancelled,
    /// The downloaded file is not the pinned model; it was deleted.
    VerificationFailed,
    /// The model is not installed and verified.
    NotInstalled,
    /// The model file could not be loaded.
    LoadFailed,
    /// Reading or writing the models directory failed.
    Storage,
    /// The OS certificate verifier has not been initialised.
    NotReady,
}

impl std::fmt::Display for OnDeviceModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for OnDeviceModelError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for OnDeviceModelError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Storage
    }
}

impl From<StoreError> for OnDeviceModelError {
    fn from(error: StoreError) -> Self {
        match error {
            // Its text is free-form, so it is not repeated.
            StoreError::Io(_) => {
                crate::storage::report("on-device model files");
                Self::Storage
            }
            StoreError::SizeMismatch => Self::Storage,
            StoreError::DigestMismatch => Self::VerificationFailed,
            StoreError::NotInstalled => Self::NotInstalled,
            StoreError::Cancelled => Self::Cancelled,
        }
    }
}

impl From<DownloadError> for OnDeviceModelError {
    fn from(error: DownloadError) -> Self {
        match error {
            DownloadError::Cancelled => Self::Cancelled,
            DownloadError::Storage(cause) => {
                crate::storage::report(&cause);
                Self::Storage
            }
            DownloadError::Unsupported => Self::NotReady,
            _ => Self::Network,
        }
    }
}

impl From<LoadError> for OnDeviceModelError {
    fn from(error: LoadError) -> Self {
        match error {
            LoadError::NotInstalled => Self::NotInstalled,
            LoadError::Unqualified(problems) => Self::Unqualified {
                problems: problems.into_iter().map(Into::into).collect(),
            },
            LoadError::Runtime(_) => Self::LoadFailed,
        }
    }
}

/// Why this phone cannot use a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OnDeviceProblem {
    NotArm64,
    /// No ARMv8.2 dot-product instructions: answers would take minutes.
    NoDotProduct,
    /// The phone has less memory than the model needs.
    TooLittleMemory {
        needed_bytes: u64,
    },
    /// Too little memory is free right now to load it.
    TooLittleFreeMemory {
        needed_bytes: u64,
    },
    /// Too little free storage to download it.
    TooLittleStorage {
        needed_bytes: u64,
    },
    /// The phone is too hot to answer now; it can once it cools down.
    TooHot,
}

impl From<Unqualified> for OnDeviceProblem {
    fn from(problem: Unqualified) -> Self {
        match problem {
            Unqualified::NotArm64 => Self::NotArm64,
            Unqualified::NoDotProduct => Self::NoDotProduct,
            Unqualified::TooLittleMemory { needed } => Self::TooLittleMemory {
                needed_bytes: needed,
            },
            Unqualified::TooLittleFreeMemory { needed } => Self::TooLittleFreeMemory {
                needed_bytes: needed,
            },
            Unqualified::TooLittleStorage { needed } => Self::TooLittleStorage {
                needed_bytes: needed,
            },
            Unqualified::TooHot => Self::TooHot,
        }
    }
}

/// Memory, storage and temperature as the app measured them just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct DeviceMeasurements {
    pub total_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub free_storage_bytes: u64,
    /// Android's `PowerManager.getCurrentThermalStatus()` (0 = none; 0 when
    /// unknown). From "severe" (3) on, on-device answers wait.
    pub thermal_status: u32,
    /// Debuggable builds only (the owner's choice for LOCAL-003 testing):
    /// an x86_64 CPU with AVX2, as in the Android emulator, counts as a
    /// qualified phone. Release builds must pass `false`.
    pub debug_emulator: bool,
}

impl DeviceMeasurements {
    fn facts(&self) -> DeviceFacts {
        let mut facts = DeviceFacts::this_device(
            self.total_ram_bytes,
            self.available_ram_bytes,
            self.free_storage_bytes,
            self.thermal_status >= device::ANDROID_THERMAL_SEVERE,
        );
        if self.debug_emulator && x86_64_with_avx2() {
            facts.arm64 = true;
            facts.dot_product = true;
        }
        facts
    }
}

#[cfg(target_arch = "x86_64")]
fn x86_64_with_avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2")
}

#[cfg(not(target_arch = "x86_64"))]
fn x86_64_with_avx2() -> bool {
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum OnDeviceModelState {
    NotDownloaded,
    /// Part is downloaded; downloading again resumes.
    Partial {
        downloaded_bytes: u64,
    },
    Installed,
    /// The file changed since it was verified; verify or remove it.
    NeedsCheck,
}

impl From<ModelState> for OnDeviceModelState {
    fn from(state: ModelState) -> Self {
        match state {
            ModelState::NotDownloaded => Self::NotDownloaded,
            ModelState::Partial { bytes } => Self::Partial {
                downloaded_bytes: bytes,
            },
            ModelState::Installed => Self::Installed,
            ModelState::NeedsCheck => Self::NeedsCheck,
        }
    }
}

/// One model the app offers, and where it stands on this phone.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnDeviceModelInfo {
    pub id: String,
    pub name: String,
    /// Repository, commit and original authors.
    pub source: String,
    pub license: String,
    pub license_url: String,
    pub bytes: u64,
    /// The model offered first; others are optional upgrades.
    pub recommended: bool,
    pub state: OnDeviceModelState,
    /// The model chat uses on this device.
    pub selected: bool,
    /// Why it cannot be downloaded here (empty: it can).
    pub download_problems: Vec<OnDeviceProblem>,
}

/// What a long model task is doing, for its progress bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModelTaskPhase {
    Downloading,
    Verifying,
}

/// Progress and cancellation of a download or verification, called on the
/// working thread.
#[uniffi::export(with_foreign)]
pub trait ModelTaskObserver: Send + Sync {
    fn progress(&self, phase: ModelTaskPhase, done_bytes: u64, total_bytes: u64);
    fn is_cancelled(&self) -> bool;
}

fn spec(id: &str) -> Result<&'static ModelSpec, OnDeviceModelError> {
    catalog::find(id).ok_or(OnDeviceModelError::InvalidInput)
}

/// The on-device models of one app data directory.
#[derive(uniffi::Object)]
pub struct OnDeviceModels {
    store: ModelStore,
    /// The one model kept loaded for chat (memory-mapped), if any.
    loaded: Mutex<Option<OnDeviceModel>>,
    /// Test-only: download through this connector instead of the platform's.
    connector: Option<Arc<dyn Connector>>,
}

impl OnDeviceModels {
    fn connector(&self) -> Result<Arc<dyn Connector>, OnDeviceModelError> {
        match &self.connector {
            Some(connector) => Ok(connector.clone()),
            None => Ok(Arc::new(crate::pack_download::TlsConnector::platform()?)),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(dir: PathBuf, connector: Arc<dyn Connector>) -> Arc<Self> {
        Arc::new(Self {
            store: ModelStore::open(dir).unwrap(),
            loaded: Mutex::new(None),
            connector: Some(connector),
        })
    }

    fn download_spec(
        &self,
        spec: &ModelSpec,
        facts: &DeviceFacts,
        observer: &dyn ModelTaskObserver,
    ) -> Result<(), OnDeviceModelError> {
        if self.store.state(spec) == ModelState::Installed {
            return Ok(());
        }
        let problems = device::check_download(spec, facts, self.store.partial_bytes(spec));
        if !problems.is_empty() {
            return Err(OnDeviceModelError::Unqualified {
                problems: problems.into_iter().map(Into::into).collect(),
            });
        }
        let cancelled = || observer.is_cancelled();
        download_resumable_from(
            self.connector()?.as_ref(),
            Origin::PinnedModel,
            spec.url,
            spec.bytes,
            &self.store.partial_path(spec),
            &cancelled,
            &|done, total| observer.progress(ModelTaskPhase::Downloading, done, total),
        )?;
        self.store
            .install_downloaded(spec, &cancelled, &|done, total| {
                observer.progress(ModelTaskPhase::Verifying, done, total)
            })?;
        Ok(())
    }

    /// The selected model, loaded (once) for chat. Checks the phone's free
    /// memory now. `None` when no model is selected.
    pub(crate) fn chat_model(
        &self,
        measurements: DeviceMeasurements,
    ) -> Result<Option<OnDeviceModel>, OnDeviceModelError> {
        let Some(spec) = self.store.selected() else {
            *self
                .loaded
                .lock()
                .map_err(|_| OnDeviceModelError::Storage)? = None;
            return Ok(None);
        };
        let mut loaded = self
            .loaded
            .lock()
            .map_err(|_| OnDeviceModelError::Storage)?;
        let facts = measurements.facts();
        if let Some(model) = loaded.as_ref().filter(|model| model.id() == spec.id) {
            if let Some(problem) = device::check_answer(&facts) {
                return Err(OnDeviceModelError::Unqualified {
                    problems: vec![problem.into()],
                });
            }
            return Ok(Some(model.clone()));
        }
        // Release the old model before loading another.
        *loaded = None;
        let model = self.store.load(spec, &facts)?;
        *loaded = Some(model.clone());
        Ok(Some(model))
    }

    fn unload(&self, id: &str) {
        if let Ok(mut loaded) = self.loaded.lock() {
            if loaded.as_ref().is_some_and(|model| model.id() == id) {
                *loaded = None;
            }
        }
    }
}

#[uniffi::export]
impl OnDeviceModels {
    /// Open the models of an absolute app-private data directory (the same
    /// one as the offline library). Leftover files of models the app no
    /// longer offers are deleted.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, OnDeviceModelError> {
        let dir = PathBuf::from(&data_dir);
        if !dir.is_absolute() || data_dir.contains('\0') {
            return Err(OnDeviceModelError::InvalidInput);
        }
        let store = ModelStore::open(dir.join("chat-models"))?;
        store.clean_up()?;
        Ok(Arc::new(Self {
            store,
            loaded: Mutex::new(None),
            connector: None,
        }))
    }

    /// Every model the app offers, recommended first, with its state here.
    pub fn models(&self, measurements: DeviceMeasurements) -> Vec<OnDeviceModelInfo> {
        let facts = measurements.facts();
        let selected = self.store.selected().map(|spec| spec.id);
        catalog::MODELS
            .iter()
            .map(|spec| OnDeviceModelInfo {
                id: spec.id.to_owned(),
                name: spec.name.to_owned(),
                source: spec.source.to_owned(),
                license: spec.license.to_owned(),
                license_url: spec.license_url.to_owned(),
                bytes: spec.bytes,
                recommended: spec.default,
                state: self.store.state(spec).into(),
                selected: selected == Some(spec.id),
                download_problems: device::check_download(
                    spec,
                    &facts,
                    self.store.partial_bytes(spec),
                )
                .into_iter()
                .map(Into::into)
                .collect(),
            })
            .collect()
    }

    /// Download (resuming any earlier attempt), verify and install a model.
    /// The caller must have the user's consent and an allowed network. A
    /// model already installed is left as it is.
    pub fn download(
        &self,
        id: String,
        measurements: DeviceMeasurements,
        observer: Arc<dyn ModelTaskObserver>,
    ) -> Result<(), OnDeviceModelError> {
        self.download_spec(spec(&id)?, &measurements.facts(), observer.as_ref())
    }

    /// Hash an installed model again. `false`: it no longer matched and was
    /// removed.
    pub fn verify(
        &self,
        id: String,
        observer: Arc<dyn ModelTaskObserver>,
    ) -> Result<bool, OnDeviceModelError> {
        let spec = spec(&id)?;
        self.unload(spec.id);
        Ok(self
            .store
            .verify(spec, &|| observer.is_cancelled(), &|done, total| {
                observer.progress(ModelTaskPhase::Verifying, done, total)
            })?)
    }

    /// Delete a model, its partial download and, if chosen, the choice.
    pub fn remove(&self, id: String) -> Result<(), OnDeviceModelError> {
        let spec = spec(&id)?;
        self.unload(spec.id);
        Ok(self.store.remove(spec)?)
    }

    /// Choose the model chat uses on this device (`None`: none). Only an
    /// installed, verified model can be chosen.
    pub fn select(&self, id: Option<String>) -> Result<(), OnDeviceModelError> {
        let spec = id.as_deref().map(spec).transpose()?;
        Ok(self.store.select(spec)?)
    }

    /// The chosen model's identifier, if it is still installed and verified.
    pub fn selected(&self) -> Option<String> {
        self.store.selected().map(|spec| spec.id.to_owned())
    }

    /// Bytes the models directory takes, partial downloads included.
    pub fn used_bytes(&self) -> u64 {
        self.store.used_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_download::tests::fake_server;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    #[derive(Default)]
    struct Watch {
        cancel: AtomicBool,
        downloaded: AtomicU64,
        verified: AtomicU64,
    }

    impl ModelTaskObserver for Watch {
        fn progress(&self, phase: ModelTaskPhase, done: u64, _total: u64) {
            match phase {
                ModelTaskPhase::Downloading => self.downloaded.store(done, Ordering::Relaxed),
                ModelTaskPhase::Verifying => self.verified.store(done, Ordering::Relaxed),
            }
        }

        fn is_cancelled(&self) -> bool {
            self.cancel.load(Ordering::Relaxed)
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wiki-ffi-models-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The A54 as the app measures it.
    const A54: DeviceMeasurements = DeviceMeasurements {
        total_ram_bytes: 5_600_000_000,
        available_ram_bytes: 2 << 30,
        free_storage_bytes: 20 << 30,
        thermal_status: 0,
        debug_emulator: false,
    };

    /// The A54 (an arm64 phone with dot-product), whatever runs the tests.
    const A54_PHONE: DeviceFacts = DeviceFacts {
        arm64: true,
        dot_product: true,
        total_ram: 5_600_000_000,
        available_ram: 2 << 30,
        free_storage: 20 << 30,
        too_hot: false,
    };

    fn spec_for(bytes: &[u8]) -> ModelSpec {
        use sha2::Digest;
        ModelSpec {
            bytes: bytes.len() as u64,
            sha256: Box::leak(format!("{:x}", sha2::Sha256::digest(bytes)).into_boxed_str()),
            min_total_ram: 0,
            ..catalog::QWEN35_0_8B
        }
    }

    fn respond_with(body: &'static [u8]) -> impl Fn(&str, &str) -> Vec<u8> + Send + Sync {
        move |sni: &str, _head: &str| {
            if sni == "huggingface.co" {
                b"HTTP/1.1 302 Found\r\nLocation: https://us.aws.cdn.hf.co/xet/abc?sig=1\r\nContent-Length: 0\r\n\r\n".to_vec()
            } else {
                let mut response =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len())
                        .into_bytes();
                response.extend_from_slice(body);
                response
            }
        }
    }

    #[test]
    fn a_model_downloads_from_its_pinned_url_and_installs_only_when_verified() {
        const BODY: &[u8] = b"pretend GGUF model";
        let server = fake_server(
            vec!["huggingface.co".into(), "us.aws.cdn.hf.co".into()],
            respond_with(BODY),
        );
        let seen = server.seen.clone();
        let dir = scratch("download");
        let models = OnDeviceModels::for_test(dir.clone(), Arc::new(server.connector));
        let spec = spec_for(BODY);
        let watch = Watch::default();
        models.download_spec(&spec, &A54_PHONE, &watch).unwrap();
        assert_eq!(models.store.state(&spec), ModelState::Installed);
        assert_eq!(watch.downloaded.load(Ordering::Relaxed), BODY.len() as u64);
        assert_eq!(watch.verified.load(Ordering::Relaxed), BODY.len() as u64);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, "huggingface.co");
        assert!(seen[0].1.starts_with(&format!(
            "GET {} HTTP/1.1",
            spec.url.trim_start_matches("https://huggingface.co")
        )));
        assert_eq!(seen[1].0, "us.aws.cdn.hf.co");
        drop(seen);

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_download_that_is_not_the_pinned_file_is_deleted() {
        let server = fake_server(
            vec!["huggingface.co".into(), "us.aws.cdn.hf.co".into()],
            respond_with(b"tampered model!!!!"),
        );
        let dir = scratch("tampered");
        let models = OnDeviceModels::for_test(dir.clone(), Arc::new(server.connector));
        let spec = spec_for(b"pretend GGUF model");
        assert_eq!(
            models.download_spec(&spec, &A54_PHONE, &Watch::default()),
            Err(OnDeviceModelError::VerificationFailed)
        );
        assert_eq!(models.store.state(&spec), ModelState::NotDownloaded);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_redirect_off_the_model_network_is_refused() {
        let server = fake_server(
            vec!["huggingface.co".into(), "evil.example".into()],
            |sni: &str, _: &str| {
                assert_eq!(sni, "huggingface.co", "no request may reach the other host");
                b"HTTP/1.1 302 Found\r\nLocation: https://evil.example/model\r\nContent-Length: 0\r\n\r\n".to_vec()
            },
        );
        let dir = scratch("redirect");
        let models = OnDeviceModels::for_test(dir.clone(), Arc::new(server.connector));
        let spec = spec_for(b"pretend GGUF model");
        assert_eq!(
            models.download_spec(&spec, &A54_PHONE, &Watch::default()),
            Err(OnDeviceModelError::Network)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unqualified_phone_downloads_nothing() {
        let server = fake_server(vec!["huggingface.co".into()], |_: &str, _: &str| {
            panic!("no request may be made")
        });
        let dir = scratch("unqualified");
        let models = OnDeviceModels::for_test(dir.clone(), Arc::new(server.connector));
        let full = DeviceFacts {
            free_storage: 10,
            ..A54_PHONE
        };
        let spec = spec_for(b"pretend GGUF model");
        assert!(matches!(
            models.download_spec(&spec, &full, &Watch::default()),
            Err(OnDeviceModelError::Unqualified { .. })
        ));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_listed_models_show_the_a54_can_have_only_the_default_one() {
        let dir = scratch("list");
        let models = OnDeviceModels::new(dir.to_string_lossy().into_owned()).unwrap();
        let listed = models.models(A54);
        assert_eq!(listed.len(), 2);
        assert!(listed[0].recommended);
        assert_eq!(listed[0].state, OnDeviceModelState::NotDownloaded);
        assert!(!listed[0].selected);
        let on_arm = cfg!(target_arch = "aarch64");
        assert_eq!(
            listed[0].download_problems.is_empty(),
            on_arm && device_has_dotprod()
        );
        assert!(listed[1]
            .download_problems
            .iter()
            .any(|p| matches!(p, OnDeviceProblem::TooLittleMemory { .. })));
        assert_eq!(
            models.select(Some(listed[0].id.clone())),
            Err(OnDeviceModelError::NotInstalled)
        );
        assert_eq!(
            models.select(Some("qwen3.5-9b".into())),
            Err(OnDeviceModelError::InvalidInput)
        );
        assert_eq!(models.selected(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_says_why_the_on_device_model_cannot_answer() {
        use crate::android::OnDeviceChatProblem as Why;
        let dir = scratch("why");
        let models = OnDeviceModels::new(dir.to_string_lossy().into_owned()).unwrap();
        // Nothing chosen: no model, and no other model is offered instead.
        assert_eq!(models.chat_model(A54).map(|m| m.is_none()), Ok(true));
        let problems =
            |problems: Vec<OnDeviceProblem>| OnDeviceModelError::Unqualified { problems };
        for (error, why) in [
            (OnDeviceModelError::NotInstalled, Why::ModelMissing),
            (OnDeviceModelError::VerificationFailed, Why::ModelMissing),
            (
                problems(vec![OnDeviceProblem::NotArm64]),
                Why::PhoneUnqualified,
            ),
            (
                problems(vec![OnDeviceProblem::TooLittleFreeMemory {
                    needed_bytes: 1,
                }]),
                Why::LowMemory,
            ),
            (
                problems(vec![
                    OnDeviceProblem::TooLittleFreeMemory { needed_bytes: 1 },
                    OnDeviceProblem::TooHot,
                ]),
                Why::TooHot,
            ),
            (OnDeviceModelError::LoadFailed, Why::LoadFailed),
        ] {
            assert_eq!(Why::from(error.clone()), why, "{error:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_debug_build_on_an_avx2_x86_64_counts_as_qualified() {
        let release = A54.facts();
        let debug = DeviceMeasurements {
            debug_emulator: true,
            ..A54
        }
        .facts();
        let on_arm = cfg!(target_arch = "aarch64");
        assert_eq!(release.arm64, on_arm);
        assert_eq!(debug.arm64, on_arm || x86_64_with_avx2());
        assert_eq!(debug.dot_product, release.dot_product || x86_64_with_avx2());
    }

    #[test]
    fn a_severe_thermal_status_makes_the_phone_too_hot() {
        let at = |thermal_status| {
            DeviceMeasurements {
                thermal_status,
                ..A54
            }
            .facts()
            .too_hot
        };
        assert!(!at(0));
        assert!(!at(2));
        assert!(at(3));
        assert!(at(6));
    }

    fn device_has_dotprod() -> bool {
        DeviceFacts::this_device(0, 0, 0, false).dot_product
    }
}
