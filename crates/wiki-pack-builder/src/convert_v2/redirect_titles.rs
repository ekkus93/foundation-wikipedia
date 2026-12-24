//! REM-022.4: give published article packs their redirect titles.

use std::path::{Path, PathBuf};

use wiki_pack_format::signature::TrustedKey;

use super::{ConvertError, OutputPack};
use crate::dump_redirect_names::{RedirectNames, RedirectTables};

/// Names added to one pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RedirectPackCount {
    pub pack_id: String,
    pub names_added: u64,
    pub record_bytes_before: u64,
    pub record_bytes_after: u64,
}

/// What [`add_redirect_titles`] published.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddRedirectsReport {
    pub packs: Vec<OutputPack>,
    pub counts: Vec<RedirectPackCount>,
    /// What the dump gave, before anything was skipped.
    pub dump: RedirectNames,
    /// Redirect names that are some input article's own title.
    pub skipped_shadowing: u64,
    /// Redirect names an input pack already gives to another page.
    pub skipped_taken: u64,
    /// Redirect names that are not valid navigation titles.
    pub skipped_invalid: u64,
    /// Names added whose redirect points at a section of the article.
    pub section_names: u64,
    /// Subjects with no new name: nothing published for them.
    pub unchanged_subjects: Vec<String>,
}

/// Republish official article packs as their subject's next version with the
/// redirect titles of their articles added to the title table.
pub fn add_redirect_titles(
    _packs: &[PathBuf],
    _tables: &RedirectTables,
    _out_dir: &Path,
    _registry_dir: &Path,
    _signer: &(String, [u8; 32]),
    _keyring: &[TrustedKey],
    _progress: &mut dyn FnMut(&'static str, usize),
) -> Result<AddRedirectsReport, ConvertError> {
    Err(ConvertError::Input("not implemented".into()))
}
