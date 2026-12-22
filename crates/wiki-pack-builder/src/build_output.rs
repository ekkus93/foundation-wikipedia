//! REM-002 (F02): how a build finishes. A build first writes and verifies
//! one pack in the format before ADR 0012 (`FWPACK01`), which no current
//! app installs; [`complete`] turns it into the supported artifact set — the
//! `FWPACK02` article pack(s) and the image volume(s) they need — written,
//! verified and published as one folder. Build jobs (the desktop app and
//! `wiki-pack job`/`workspace`) and the CLI's direct `wiki-pack build` all
//! finish through it, so they produce the same set.
//!
//! Each build is its own custom family, named for its definition and dump
//! generation, at version 1: it installs beside an earlier build and can
//! never replace (or be taken for) an official pack or another
//! definition's. Rebuilds as updates wait for authenticated custom family
//! identity (REM-004, REM-007).

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use wiki_pack_format::v2::manifest::PackKind;

use crate::convert_v2::{convert, ConvertOptions, OutputNames, SubjectInput, REGISTRY_FILE};
use crate::pack_build::PackDefinition;

/// Largest artifact file read when checking it (an article pack is at most
/// 4 GB, plus its header).
const MAX_ARTIFACT_BYTES: u64 = 5 << 30;

/// One file of a finished build's artifact set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildOutput {
    /// File name in the set's folder.
    pub file: String,
    pub pack_id: String,
    /// `articles` or `images`.
    pub kind: String,
    pub lineage: String,
    /// The pack's digest (SHA-256 of its signed header transcript).
    pub digest: String,
    pub bytes: u64,
    pub articles: u64,
    pub images: u64,
}

/// Whether `path` is `output`: its recorded size, and a pack that verifies
/// in full with the recorded digest.
pub fn intact(path: &Path, output: &BuildOutput) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    if file.metadata().map(|m| m.len()).ok() != Some(output.bytes) {
        return false;
    }
    let mut input = io::BufReader::with_capacity(1 << 20, file);
    matches!(
        wiki_pack_format::v2::container::verify_pack(&mut input, MAX_ARTIFACT_BYTES),
        Ok(header) if header.digest_hex() == output.digest
    )
}

/// The names [`complete`] gives `definition`'s packs.
pub fn output_names(definition: &PackDefinition) -> OutputNames {
    let snapshot = definition.source.generation.replace('-', "");
    OutputNames {
        pack_id: definition.pack_id.clone(),
        lineage: format!(
            "{}/custom/{}/{snapshot}",
            definition.project, definition.definition_id
        ),
        definition_id: definition.definition_id.clone(),
    }
}

fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Convert `built` (the verified pack a build of `definition` wrote) into
/// the folder `destination`, which must not exist: the set is written to a
/// `.part` folder beside it, every file is verified, and only then is the
/// folder renamed into place. Returns the files, image volumes first, so
/// that installing them in order never leaves an article pack waiting for
/// its images. Custom: nothing is signed.
pub fn complete(
    definition: &PackDefinition,
    built: &Path,
    destination: &Path,
) -> Result<Vec<BuildOutput>, String> {
    complete_with(
        definition,
        built,
        destination,
        crate::convert_v2::DEFAULT_ARTICLES_PER_PACK,
    )
}

/// [`complete`] with the number of articles after which the set gets
/// another article pack. Production always takes the default; a smaller
/// value lets a test make a multi-pack set from a few articles.
pub fn complete_with(
    definition: &PackDefinition,
    built: &Path,
    destination: &Path,
    articles_per_pack: usize,
) -> Result<Vec<BuildOutput>, String> {
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} is not a folder name", destination.display()))?;
    if fs::symlink_metadata(destination).is_ok() {
        return Err(format!("{} already exists", destination.display()));
    }
    let partial = destination.with_file_name(format!(".{name}.part"));
    remove_dir(&partial).map_err(|e| format!("removing {}: {e}", partial.display()))?;
    let result = convert_into(definition, built, &partial, articles_per_pack).and_then(|outputs| {
        fs::rename(&partial, destination).map_err(|e| {
            format!(
                "renaming {} to {}: {e}",
                partial.display(),
                destination.display()
            )
        })?;
        if let Some(parent) = destination.parent() {
            if let Ok(dir) = File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(outputs)
    });
    if result.is_err() {
        let _ = remove_dir(&partial);
    }
    result
}

/// Flush a finished file to disk. Windows only flushes a handle opened for
/// writing (`FlushFileBuffers` needs `GENERIC_WRITE`), so a read-only
/// `File::open` fails there with "Access is denied"; opening for write
/// without truncating works on every platform.
fn sync_file(path: &Path) -> io::Result<()> {
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

/// Flush a folder's entries (the renames into it) to disk. Unix opens a
/// directory like a file; Windows cannot open one without special flags and
/// NTFS journals its metadata, so there is nothing to do there.
pub(crate) fn sync_dir(path: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(path)?.sync_all()
}

fn convert_into(
    definition: &PackDefinition,
    built: &Path,
    partial: &Path,
    articles_per_pack: usize,
) -> Result<Vec<BuildOutput>, String> {
    let failed = |why: String| format!("converting the pack: {why}");
    let report = convert(
        &[SubjectInput {
            subject: definition.definition_id.replace('_', "-"),
            packs: vec![built.to_owned()],
        }],
        partial,
        &ConvertOptions {
            names: Some(output_names(definition)),
            articles_per_pack,
            ..ConvertOptions::default()
        },
    )
    .map_err(|e| failed(e.to_string()))?;
    if report.images_missing > 0 {
        return Err(failed(format!(
            "{} images the articles use are missing",
            report.images_missing
        )));
    }
    // Converter state; a self-contained build ships every image it uses.
    let registry = partial.join(REGISTRY_FILE);
    fs::remove_file(&registry)
        .map_err(|e| failed(format!("removing {}: {e}", registry.display())))?;
    let mut outputs: Vec<BuildOutput> = report
        .packs
        .iter()
        .map(|pack| BuildOutput {
            file: pack
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned(),
            pack_id: pack.pack_id.clone(),
            kind: match pack.kind {
                PackKind::Articles => "articles",
                PackKind::Images => "images",
            }
            .to_owned(),
            lineage: pack.lineage.clone(),
            digest: pack.digest.clone(),
            bytes: pack.bytes,
            articles: pack.articles,
            images: pack.images,
        })
        .collect();
    outputs.sort_by_key(|output| (output.kind != "images", output.file.clone()));
    let listed: BTreeSet<&str> = outputs.iter().map(|output| output.file.as_str()).collect();
    for entry in fs::read_dir(partial).map_err(|e| failed(e.to_string()))? {
        let name = entry.map_err(|e| failed(e.to_string()))?.file_name();
        if !name.to_str().is_some_and(|name| listed.contains(name)) {
            return Err(failed(format!("unexpected output {name:?}")));
        }
    }
    for output in &outputs {
        let path = partial.join(&output.file);
        if output.file.is_empty() || !intact(&path, output) {
            return Err(failed(format!("{} does not verify", output.file)));
        }
        sync_file(&path).map_err(|e| failed(format!("syncing {}: {e}", path.display())))?;
    }
    sync_dir(partial).map_err(|e| failed(format!("syncing {}: {e}", partial.display())))?;
    Ok(outputs)
}

/// REM-013.4: what the set in `folder` takes once installed, measured by
/// installing it: its files plus the rows the library adds for it (titles,
/// search index, records). The set is installed, in its order, into an empty
/// scratch library beside `folder`, which is removed again; that needs free
/// space for one more copy of the set while it runs. Images shared with packs
/// already installed elsewhere are counted in full.
pub fn installed_bytes(folder: &Path, outputs: &[BuildOutput]) -> Result<u64, String> {
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} is not a folder name", folder.display()))?;
    let scratch = folder.with_file_name(format!(".{name}.measure"));
    let failed = |why: String| format!("measuring the installed size: {why}");
    remove_dir(&scratch).map_err(|e| failed(format!("{}: {e}", scratch.display())))?;
    let measured = (|| {
        drop(wiki_store::library::Library::open(&scratch, &[]).map_err(|e| e.to_string())?);
        let empty = tree_bytes(&scratch).map_err(|e| e.to_string())?;
        let library =
            wiki_store::library::Library::open(&scratch, &[]).map_err(|e| e.to_string())?;
        for path in paths(folder, outputs) {
            let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            library
                .install(
                    io::BufReader::with_capacity(1 << 20, file),
                    u64::MAX,
                    |_| true,
                )
                .map_err(|e| format!("{}: {e}", path.display()))?;
        }
        drop(library);
        let full = tree_bytes(&scratch).map_err(|e| e.to_string())?;
        Ok(full.saturating_sub(empty))
    })()
    .map_err(failed);
    let _ = remove_dir(&scratch);
    measured
}

fn tree_bytes(path: &Path) -> io::Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        total += if meta.is_dir() {
            tree_bytes(&entry.path())?
        } else {
            meta.len()
        };
    }
    Ok(total)
}

/// The paths of `outputs` in `folder`, in their order.
pub fn paths(folder: &Path, outputs: &[BuildOutput]) -> Vec<PathBuf> {
    outputs
        .iter()
        .map(|output| folder.join(&output.file))
        .collect()
}
