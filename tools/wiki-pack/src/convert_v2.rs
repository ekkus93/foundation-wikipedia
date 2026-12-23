//! `wiki-pack convert-v2`: turn v1 series packs into FWPACK02 article packs
//! and image volumes (ADR 0012).

use std::ffi::OsString;
use std::path::PathBuf;

use wiki_pack_builder::build_job::ImageCleanupResult;
use wiki_pack_builder::convert_v2::{add_image_volume_map, convert, ConvertOptions, SubjectInput};
use wiki_pack_builder::wiki_pack_format::signature::{key_id, public_key, OFFICIAL_KEYS};

pub const USAGE: &str = "wiki-pack convert-v2 [--sign <secret-key-file>] [--registry <dir>] [--per-pack <articles>] <out-dir> --subject <name> <v1.wpack>... [--subject <name> <v1.wpack>...]";

pub fn run(args: Vec<OsString>) -> Result<(), String> {
    let mut options = ConvertOptions::default();
    let mut out: Option<PathBuf> = None;
    let mut subjects: Vec<SubjectInput> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let text = arg.to_str().map(str::to_owned);
        match text.as_deref() {
            Some("--sign") => {
                let path = PathBuf::from(args.next().ok_or("--sign needs a key file")?);
                let secret = crate::signing::read_secret(&path)?;
                let id = key_id(&public_key(&secret));
                let pinned = OFFICIAL_KEYS
                    .iter()
                    .find(|key| key.key_id() == id)
                    .ok_or("that signing key is not pinned in the app")?;
                options.signer = Some((pinned.publisher.to_owned(), secret));
            }
            Some("--registry") => {
                options.registry_dir = Some(PathBuf::from(
                    args.next().ok_or("--registry needs a directory")?,
                ));
            }
            Some("--per-pack") => {
                options.articles_per_pack = args
                    .next()
                    .and_then(|v| v.to_str().and_then(|v| v.parse().ok()))
                    .filter(|n: &usize| *n > 0)
                    .ok_or("--per-pack needs a positive number")?;
            }
            Some("--subject") => {
                let name = args
                    .next()
                    .and_then(|v| v.to_str().map(str::to_owned))
                    .ok_or("--subject needs a name")?;
                subjects.push(SubjectInput {
                    subject: name,
                    packs: Vec::new(),
                });
            }
            _ => match subjects.last_mut() {
                Some(subject) => subject.packs.push(PathBuf::from(arg)),
                None if out.is_none() => out = Some(PathBuf::from(arg)),
                None => return Err(format!("usage: {USAGE}")),
            },
        }
    }
    let out = out.ok_or_else(|| format!("usage: {USAGE}"))?;
    if subjects.is_empty() || subjects.iter().any(|s| s.packs.is_empty()) {
        return Err(format!("usage: {USAGE}"));
    }
    let report = convert(&subjects, &out, &options).map_err(|error| error.to_string())?;
    for pack in &report.packs {
        println!(
            "{} {} v{} {} bytes, {} articles, {} images, {}",
            pack.pack_id,
            pack.lineage,
            pack.version,
            pack.bytes,
            pack.articles,
            pack.images,
            pack.digest
        );
    }
    println!(
        "{} packs; duplicate pages {}; redirects dropped {}; titles dropped {}; images reused {}; images missing {}",
        report.packs.len(),
        report.duplicate_pages,
        report.redirects_dropped,
        report.titles_dropped,
        report.images_reused,
        report.images_missing
    );
    if !report.job_image_cleanups.is_empty() {
        let (mut cleaned, mut kept, mut skipped) = (0, 0, 0);
        for entry in &report.job_image_cleanups {
            match &entry.result {
                Ok(ImageCleanupResult::Kept) => kept += 1,
                Ok(_) => cleaned += 1,
                Err(why) => {
                    skipped += 1;
                    println!("image cache of {} kept: {why}", entry.job.display());
                }
            }
        }
        println!(
            "image caches of {cleaned} jobs cleaned: {} bytes reclaimed ({kept} marked keep, {skipped} skipped)",
            report.reclaimed_bytes()
        );
    }
    Ok(())
}

pub const ADD_MAP_USAGE: &str = "wiki-pack add-image-map --sign <secret-key-file> --registry <dir> <out-dir> <article.wpack>...";

/// Add the image-volume map to official article packs converted before
/// they carried it, as each subject's next version (2026-12-23).
pub fn add_map(args: Vec<OsString>) -> Result<(), String> {
    let mut signer = None;
    let mut registry = None;
    let mut rest: Vec<PathBuf> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--sign") => {
                let path = PathBuf::from(args.next().ok_or("--sign needs a key file")?);
                let secret = crate::signing::read_secret(&path)?;
                let id = key_id(&public_key(&secret));
                let pinned = OFFICIAL_KEYS
                    .iter()
                    .find(|key| key.key_id() == id)
                    .ok_or("that signing key is not pinned in the app")?;
                signer = Some((pinned.publisher.to_owned(), secret));
            }
            Some("--registry") => {
                registry = Some(PathBuf::from(
                    args.next().ok_or("--registry needs a directory")?,
                ));
            }
            _ => rest.push(PathBuf::from(arg)),
        }
    }
    let (Some(signer), Some(registry)) = (signer, registry) else {
        return Err(format!("usage: {ADD_MAP_USAGE}"));
    };
    if rest.len() < 2 {
        return Err(format!("usage: {ADD_MAP_USAGE}"));
    }
    let out = rest.remove(0);
    let report = add_image_volume_map(&rest, &out, &registry, &signer, OFFICIAL_KEYS)
        .map_err(|error| error.to_string())?;
    for pack in &report.packs {
        println!(
            "{} {} v{} {} bytes, {} articles, {}",
            pack.pack_id, pack.lineage, pack.version, pack.bytes, pack.articles, pack.digest
        );
    }
    println!(
        "{} packs; images mapped {}; images in no published volume {}",
        report.packs.len(),
        report.images_mapped,
        report.images_unknown
    );
    Ok(())
}

pub const INSTALL_USAGE: &str = "wiki-pack library-install <library-dir> <pack.wpack>...";

/// Install FWPACK02 packs into a library directory, timing each one (for
/// checking converted packs on a computer before they go to a phone).
pub fn install(args: Vec<OsString>) -> Result<(), String> {
    let mut args = args.into_iter();
    let root = PathBuf::from(
        args.next()
            .ok_or_else(|| format!("usage: {INSTALL_USAGE}"))?,
    );
    let packs: Vec<PathBuf> = args.map(PathBuf::from).collect();
    if packs.is_empty() {
        return Err(format!("usage: {INSTALL_USAGE}"));
    }
    let started = std::time::Instant::now();
    let library = wiki_store::library::Library::open(&root, OFFICIAL_KEYS)
        .map_err(|error| error.to_string())?;
    println!("opened in {} ms", started.elapsed().as_millis());
    for path in packs {
        let started = std::time::Instant::now();
        let file =
            std::fs::File::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        match library.install(
            std::io::BufReader::with_capacity(1 << 20, file),
            u64::MAX,
            |_| true,
        ) {
            Ok(pack) => println!(
                "{} installed in {} ms ({} articles, {} images, {})",
                pack.pack_id,
                started.elapsed().as_millis(),
                pack.articles,
                pack.images,
                pack.publisher.as_deref().unwrap_or("custom")
            ),
            Err(error) => println!("{}: {error}", path.display()),
        }
    }
    Ok(())
}
