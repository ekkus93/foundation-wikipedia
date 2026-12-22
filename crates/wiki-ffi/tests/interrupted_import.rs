//! REM-009.3: a document provider that fails or ends early partway through
//! an import leaves no pack and no partial copy, is reported as what it is,
//! and the same pack installs on a retry.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use wiki_ffi::android::{LibraryError, OfflineLibrary, PackSource};

mod support;
use support::*;

/// Streams `bytes` up to `stop`, then ends (`fails == false`) or errors, as
/// a provider whose card was pulled or whose access was revoked does.
struct LostSource {
    bytes: Vec<u8>,
    stop: usize,
    fails: bool,
    position: Mutex<usize>,
}

impl PackSource for LostSource {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        let mut position = self.position.lock().unwrap();
        if *position >= self.stop && self.fails {
            return Err(LibraryError::SourceFailed);
        }
        let end = (*position + max_bytes as usize).min(self.stop);
        let chunk = self.bytes[*position..end].to_vec();
        *position = end;
        Ok(chunk)
    }
}

fn lost(bytes: &[u8], stop: usize, fails: bool) -> Arc<LostSource> {
    Arc::new(LostSource {
        bytes: bytes.to_vec(),
        stop,
        fails,
        position: Mutex::new(0),
    })
}

/// Cut points inside the magic, the header and the payload, and one byte
/// short of the whole pack.
fn cuts(length: usize) -> Vec<usize> {
    let mut cuts = vec![0, 4, 10, 40, 200];
    cuts.extend((1..16).map(|part| length * part / 16));
    cuts.push(length - 1);
    cuts
}

fn leftovers(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for child in ["incoming", "packs", "images"] {
        for entry in fs::read_dir(dir.join("library/library").join(child)).unwrap() {
            names.push(entry.unwrap().path().display().to_string());
        }
    }
    names
}

fn stream(
    library: &OfflineLibrary,
    source: Arc<LostSource>,
    length: usize,
) -> Result<(), LibraryError> {
    library
        .install_pack_stream(source, Arc::new(Reviewer::default()), length as u64)
        .map(|_| ())
}

fn lose_then_retry(fails: bool, expected: LibraryError) {
    let dir = test_dir(if fails { "lost-error" } else { "lost-short" });
    let pack = build_pack(&dir.0, "moon-pack");
    let bytes = fs::read(&pack).unwrap();
    let library = library(&dir.0);
    for stop in cuts(bytes.len()) {
        assert_eq!(
            stream(&library, lost(&bytes, stop, fails), bytes.len()),
            Err(expected.clone()),
            "cut at {stop} of {}",
            bytes.len()
        );
        assert_eq!(library.list_packs().unwrap(), vec![], "cut at {stop}");
        assert_eq!(leftovers(&dir.0), Vec::<String>::new(), "cut at {stop}");
    }
    install(&library, &pack).unwrap();
    assert_eq!(library.list_packs().unwrap().len(), 1);
    assert!(library.open_page("enwiki".into(), 1).unwrap().is_some());
}

#[test]
fn a_provider_that_errors_partway_is_a_source_failure_and_a_retry_installs() {
    lose_then_retry(true, LibraryError::SourceFailed);
}

#[test]
fn a_provider_that_ends_early_installs_nothing_and_a_retry_installs() {
    lose_then_retry(false, LibraryError::VerificationFailed);
}

#[test]
fn the_installed_check_reports_a_provider_error_as_a_source_failure() {
    let dir = test_dir("lost-check");
    let pack = build_pack(&dir.0, "moon-pack");
    let bytes = fs::read(&pack).unwrap();
    let library = library(&dir.0);
    for stop in [0, 4, 10, 40] {
        assert_eq!(
            library.pack_is_installed(lost(&bytes, stop, true), bytes.len() as u64),
            Err(LibraryError::SourceFailed),
            "cut at {stop}"
        );
    }
}
