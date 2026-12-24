//! `wiki-pack convert-v2`: turn v1 series packs into FWPACK02 article packs
//! and image volumes (ADR 0012).

use std::ffi::OsString;
use std::path::PathBuf;

use wiki_pack_builder::build_job::ImageCleanupResult;
use wiki_pack_builder::convert_v2::{
    add_image_volume_map, add_redirect_titles, convert, ConvertOptions, SubjectInput,
};
use wiki_pack_builder::dump_categories::DumpCategoryTables;
use wiki_pack_builder::dump_redirect_names::RedirectTables;
use wiki_pack_builder::wiki_pack_format::signature::{key_id, public_key, OFFICIAL_KEYS};
use wiki_pack_builder::wiki_pack_format::v2::container::read_header;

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

pub const ADD_REDIRECTS_USAGE: &str = "wiki-pack add-redirect-titles --sign <secret-key-file> --registry <dir> --tables <dump-tables-dir> --digests <selection-tables.tsv> <out-dir> <article.wpack>...";

/// The `file` and `sha256` columns of a dump-tables list such as
/// `data/science-series/<dump>/selection-tables.tsv`.
fn table_digest(list: &str, file: &str) -> Result<String, String> {
    list.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(file))
                .then(|| fields.nth(1))
                .flatten()
        })
        .find(|sha| sha.len() == 64)
        .map(str::to_owned)
        .ok_or_else(|| format!("the digest list has no SHA-256 for {file}"))
}

/// Add their articles' redirect titles to official article packs, as each
/// subject's next version (REM-022.4).
pub fn add_redirects(args: Vec<OsString>) -> Result<(), String> {
    let usage = || format!("usage: {ADD_REDIRECTS_USAGE}");
    let (mut signer, mut registry, mut tables, mut digests) = (None, None, None, None);
    let mut rest: Vec<PathBuf> = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().map(PathBuf::from).ok_or_else(usage);
        match arg.to_str() {
            Some("--sign") => {
                let secret = crate::signing::read_secret(&value()?)?;
                let id = key_id(&public_key(&secret));
                let pinned = OFFICIAL_KEYS
                    .iter()
                    .find(|key| key.key_id() == id)
                    .ok_or("that signing key is not pinned in the app")?;
                signer = Some((pinned.publisher.to_owned(), secret));
            }
            Some("--registry") => registry = Some(value()?),
            Some("--tables") => tables = Some(value()?),
            Some("--digests") => digests = Some(value()?),
            _ => rest.push(PathBuf::from(arg)),
        }
    }
    let (Some(signer), Some(registry), Some(tables), Some(digests)) =
        (signer, registry, tables, digests)
    else {
        return Err(usage());
    };
    if rest.len() < 2 {
        return Err(usage());
    }
    let out = rest.remove(0);
    // The tables are those of the packs' own dump.
    let header = read_header(
        &mut std::io::BufReader::new(
            std::fs::File::open(&rest[0])
                .map_err(|error| format!("{}: {error}", rest[0].display()))?,
        ),
        u64::MAX,
    )
    .map_err(|error| format!("{}: {error}", rest[0].display()))?;
    let (project, date) = (&header.manifest.project, &header.manifest.snapshot);
    let list = std::fs::read_to_string(&digests)
        .map_err(|error| format!("{}: {error}", digests.display()))?;
    let table = |name| {
        let file = DumpCategoryTables::file_name(project, date, name);
        table_digest(&list, &file).map(|sha| (tables.join(&file), file, sha))
    };
    let (page, page_file, page_sha256) = table("page")?;
    let (redirect, redirect_file, redirect_sha256) = table("redirect")?;
    println!("table {page_file} sha256 {page_sha256}");
    println!("table {redirect_file} sha256 {redirect_sha256}");
    let report = add_redirect_titles(
        &rest,
        &RedirectTables {
            page,
            page_sha256,
            redirect,
            redirect_sha256,
        },
        &out,
        &registry,
        &signer,
        OFFICIAL_KEYS,
        &mut |table, pass| eprintln!("reading the {table} table, pass {pass}"),
    )
    .map_err(|error| error.to_string())?;
    for (pack, count) in report.packs.iter().zip(&report.counts) {
        println!(
            "{} {} v{} {} bytes, {} articles, {} names added, records.bin {} -> {} bytes, {}",
            pack.pack_id,
            pack.lineage,
            pack.version,
            pack.bytes,
            pack.articles,
            count.names_added,
            count.record_bytes_before,
            count.record_bytes_after,
            pack.digest
        );
    }
    for subject in &report.unchanged_subjects {
        println!("{subject}: no redirect names, nothing published");
    }
    let dump = &report.dump;
    println!(
        "{} packs; names added {} ({} to a section); redirect pages found {}, longest chain {}",
        report.packs.len(),
        report.counts.iter().map(|c| c.names_added).sum::<u64>(),
        report.section_names,
        dump.names.len(),
        dump.names.iter().map(|n| n.hops).max().unwrap_or(0)
    );
    println!(
        "skipped: {} name an article, {} held by another page, {} not navigation titles",
        report.skipped_shadowing, report.skipped_taken, report.skipped_invalid
    );
    println!(
        "dump: articles matched by page ID {}, by title {}; interwiki redirects {}, from other namespaces {}, stale rows {}",
        dump.matched_by_id,
        dump.matched_by_title,
        dump.interwiki,
        dump.other_namespace,
        dump.stale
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
