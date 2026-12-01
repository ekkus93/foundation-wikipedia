//! Downloadable on-device chat models (LOCAL-002, ADR 0011).
//!
//! - [`catalog`]: the models the apps offer, each pinned to one exact file.
//! - [`device`]: which phones qualify (CPU, memory, storage).
//! - [`store`]: verified installation, selection, removal and clean-up.
//! - [`runtime`]: an [`wiki_ai::LlmProvider`] that answers on the phone with
//!   the apps' own llama.cpp build. Its locality is on-device; it never
//!   falls back to a network model.
//!
//! Downloading itself is the platform layer's job (`wiki-ffi`), into
//! [`store::ModelStore::partial_path`]; nothing it fetched is used before
//! [`store::ModelStore::install_downloaded`] verified every byte.

pub mod catalog;
pub mod device;
pub mod runtime;
pub mod store;

use catalog::ModelSpec;
use runtime::{OnDeviceModel, RuntimeError, RuntimeSettings};
use store::{ModelState, ModelStore};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// Not installed, or changed since it was verified.
    NotInstalled,
    /// The phone does not qualify, or too little memory is free now.
    Unqualified(Vec<device::Unqualified>),
    Runtime(RuntimeError),
}

impl ModelStore {
    /// Load an installed, verified model for chat, if the phone qualifies
    /// and has the memory free now.
    pub fn load(
        &self,
        spec: &ModelSpec,
        facts: &device::DeviceFacts,
    ) -> Result<OnDeviceModel, LoadError> {
        if self.state(spec) != ModelState::Installed {
            return Err(LoadError::NotInstalled);
        }
        let problems = device::check_load(spec, facts);
        if !problems.is_empty() {
            return Err(LoadError::Unqualified(problems));
        }
        OnDeviceModel::open(
            &self.model_path(spec),
            spec.id,
            RuntimeSettings::for_spec(spec),
        )
        .map_err(LoadError::Runtime)
    }
}
