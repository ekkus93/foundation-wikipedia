//! REM-022.4: give published article packs their redirect titles.
//!
//! The series packs built from the dump hold one title an article, so a link
//! or typed title that is a redirect name finds nothing offline.
//! [`add_redirect_titles`] republishes each pack as its subject's next
//! version with the redirect names of its articles, read from the dump's
//! tables, added to the title table of `records.bin`. Every other object,
//! the article records, lineage, image volumes and counts of articles and
//! images are those of the input, and the same inputs give the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wiki_model::{valid_navigation_title, wikipedia_title_key, PageRecord};
use wiki_pack_format::signature::TrustedKey;
use wiki_pack_format::v2::container::{read_header, read_objects, Header};
use wiki_pack_format::v2::manifest::{PackKind, ARTICLE_SHARD, RECORD_TABLE};
use wiki_pack_format::v2::records::{RecordTable, TitleEntry};
use wiki_pack_format::v2::signature::{verify, Trust};
use wiki_store::record_codec::decode_record_at;

use super::{
    io_at, publish, ConvertError, ConvertOptions, OutputPack, Registry, MAX_V1_PACK_BYTES,
};
use crate::dump_redirect_names::{redirect_names, RedirectNames, RedirectTables};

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

/// One input article pack, read and checked.
struct Input {
    path: PathBuf,
    pack_id: String,
    /// Project and snapshot: the dump the tables must be from.
    dump: (String, String),
    subject: String,
    lineage: String,
    version: u64,
    digest: String,
    table: RecordTable,
    shard_bytes: u64,
    record_bytes: u64,
    /// The new record table, once the names are known.
    records: Vec<u8>,
    added: u64,
}

fn open(path: &Path) -> Result<(BufReader<File>, Header), ConvertError> {
    let mut input =
        BufReader::with_capacity(1 << 20, File::open(path).map_err(io_at("opening", path))?);
    let header = read_header(&mut input, MAX_V1_PACK_BYTES)?;
    Ok((input, header))
}

fn objects(
    input: &mut BufReader<File>,
    header: &Header,
) -> Result<BTreeMap<String, Vec<u8>>, ConvertError> {
    let mut objects = BTreeMap::new();
    read_objects(input, header, |object, _, reader| {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        objects.insert(object.path.clone(), bytes);
        Ok(())
    })?;
    Ok(objects)
}

/// Read one input, refusing anything but an official article pack of
/// `publisher` whose titles are all its articles' own titles and aliases.
fn read_input(path: &Path, publisher: &str, keyring: &[TrustedKey]) -> Result<Input, ConvertError> {
    let bad = |why: &str| ConvertError::Input(format!("{}: {why}", path.display()));
    let (mut input, header) = open(path)?;
    match verify(&header, keyring) {
        Ok(Trust::Official {
            publisher: signed, ..
        }) if signed == publisher => {}
        _ => return Err(bad("not an official pack of this publisher")),
    }
    let manifest = &header.manifest;
    if manifest.kind != PackKind::Articles {
        return Err(bad("not an article pack"));
    }
    let subject = manifest
        .lineage
        .split('/')
        .nth(1)
        .filter(|_| manifest.lineage.split('/').count() == 3)
        .ok_or_else(|| bad("not a series lineage"))?
        .to_owned();
    let mut objects = objects(&mut input, &header)?;
    let shard = objects
        .remove(ARTICLE_SHARD)
        .ok_or_else(|| bad("no article shard"))?;
    let records = objects
        .remove(RECORD_TABLE)
        .ok_or_else(|| bad("no record table"))?;
    let table = RecordTable::decode(&records, shard.len() as u64)
        .map_err(|error| bad(&error.to_string()))?;
    let mut known: BTreeSet<(String, u64)> = BTreeSet::new();
    for record in &table.records {
        let start = record.frame_offset as usize;
        let frame = &shard[start..start + record.frame_bytes as usize];
        let PageRecord::Article(article) = decode_record_at(frame, 0)
            .map_err(|error| bad(&format!("{error:?}")))?
            .record
        else {
            return Err(bad("a record is not an article"));
        };
        for name in std::iter::once(&article.title).chain(&article.aliases) {
            known.insert((wikipedia_title_key(name), record.page_id));
        }
    }
    if table
        .titles
        .iter()
        .any(|title| !known.contains(&(title.normalized.clone(), title.page_id)))
    {
        return Err(bad("already has redirect names"));
    }
    Ok(Input {
        path: path.to_owned(),
        pack_id: manifest.pack_id.clone(),
        dump: (manifest.project.clone(), manifest.snapshot.clone()),
        subject,
        lineage: manifest.lineage.clone(),
        version: manifest.version,
        digest: header.digest_hex(),
        shard_bytes: shard.len() as u64,
        record_bytes: records.len() as u64,
        table,
        records,
        added: 0,
    })
}

/// Republish official article packs as their subject's next version with the
/// redirect titles of their articles added to the title table.
///
/// Every input must be a signed official article pack of `signer`'s
/// publisher with no redirect names, a subject's packs must all be given
/// together, and `tables` must have the digests they are given with. A name
/// that is the title of an article in any input is skipped. A subject that
/// gains no name is left at its version. A retry with the same inputs
/// reproduces the same packs at the same version.
pub fn add_redirect_titles(
    packs: &[PathBuf],
    tables: &RedirectTables,
    out_dir: &Path,
    registry_dir: &Path,
    signer: &(String, [u8; 32]),
    keyring: &[TrustedKey],
    progress: &mut dyn FnMut(&'static str, usize),
) -> Result<AddRedirectsReport, ConvertError> {
    fs::create_dir_all(out_dir).map_err(io_at("creating the folder", out_dir))?;
    let mut registry = Registry::load(registry_dir)?;
    let mut inputs = Vec::new();
    for path in packs {
        inputs.push(read_input(path, &signer.0, keyring)?);
    }
    if inputs.iter().any(|input| input.dump != inputs[0].dump) {
        return Err(ConvertError::Input(
            "the packs are not all of one project and snapshot".into(),
        ));
    }
    let mut subjects: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (index, input) in inputs.iter().enumerate() {
        subjects
            .entry(input.subject.clone())
            .or_default()
            .push(index);
    }
    for (subject, group) in &mut subjects {
        group.sort_by(|&a, &b| inputs[a].lineage.cmp(&inputs[b].lineage));
        let lineages: BTreeSet<&str> = group.iter().map(|&i| inputs[i].lineage.as_str()).collect();
        let published = registry.buckets.get(subject).copied().unwrap_or(0) as usize;
        if lineages.len() != group.len() || group.len() != published {
            return Err(ConvertError::Input(format!(
                "{subject}: give all {published} of its article packs, once each"
            )));
        }
    }

    // Every article of every input, and its own title: none is shadowed.
    let mut articles: BTreeMap<u64, String> = BTreeMap::new();
    let mut titles: BTreeSet<String> = BTreeSet::new();
    for record in inputs.iter().flat_map(|input| &input.table.records) {
        articles.insert(record.page_id, record.title.clone());
        titles.insert(wikipedia_title_key(&record.title));
    }
    let mut report = AddRedirectsReport {
        dump: redirect_names(tables, &articles, progress)
            .map_err(|error| ConvertError::Input(error.to_string()))?,
        ..AddRedirectsReport::default()
    };
    // Page → its new names, each with whether it names a section.
    let mut names: BTreeMap<u64, Vec<(&str, bool)>> = BTreeMap::new();
    for found in &report.dump.names {
        if !valid_navigation_title(&found.name) {
            report.skipped_invalid += 1;
        } else if titles.contains(&found.name) {
            report.skipped_shadowing += 1;
        } else {
            names
                .entry(found.page_id)
                .or_default()
                .push((&found.name, found.section));
        }
    }
    // Names the inputs already give a page (aliases) stay as they are.
    let held: BTreeMap<&str, u64> = inputs
        .iter()
        .flat_map(|input| &input.table.titles)
        .map(|title| (title.normalized.as_str(), title.page_id))
        .collect();

    let mut section_names: BTreeSet<&str> = BTreeSet::new();
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    let mut new_tables = Vec::new();
    for input in &inputs {
        let mut table = input.table.clone();
        let mut own: BTreeMap<String, u64> = table
            .titles
            .iter()
            .map(|title| (title.normalized.clone(), title.page_id))
            .collect();
        let before = own.len();
        for record in &input.table.records {
            for &(name, section) in names.get(&record.page_id).into_iter().flatten() {
                match held.get(name) {
                    Some(&page) if page != record.page_id => {
                        taken.insert(name);
                    }
                    Some(_) => {}
                    None => {
                        own.insert(name.to_owned(), record.page_id);
                        if section {
                            section_names.insert(name);
                        }
                    }
                }
            }
        }
        let added = (own.len() - before) as u64;
        table.titles = own
            .into_iter()
            .map(|(normalized, page_id)| TitleEntry {
                normalized,
                page_id,
            })
            .collect();
        new_tables.push((table, added));
    }
    report.section_names = section_names.len() as u64;
    report.skipped_taken = taken.len() as u64;
    drop(held);
    for (input, (table, added)) in inputs.iter_mut().zip(new_tables) {
        input.records = table
            .encode(input.shard_bytes)
            .map_err(|error| ConvertError::Input(format!("{}: {error}", input.pack_id)))?;
        input.table = table;
        input.added = added;
    }

    // One version per subject, decided over all of its packs.
    let mut decided: BTreeMap<&str, (u64, String)> = BTreeMap::new();
    for (subject, group) in &subjects {
        if group.iter().all(|&i| inputs[i].added == 0) {
            report.unchanged_subjects.push(subject.clone());
            continue;
        }
        let mut digest = Sha256::new();
        digest.update(b"foundation-wikipedia/add-redirect-titles\0");
        for input in group.iter().map(|&i| &inputs[i]) {
            for part in [
                input.lineage.as_bytes(),
                input.digest.as_bytes(),
                &input.records,
            ] {
                digest.update((part.len() as u64).to_le_bytes());
                digest.update(part);
            }
        }
        let hash = format!("{:x}", digest.finalize());
        let stored = registry.versions.get(subject).copied().unwrap_or(0);
        let version = if registry.content_hashes.get(subject) == Some(&hash) {
            stored
        } else {
            if group.iter().any(|&i| inputs[i].version != stored) {
                return Err(ConvertError::Input(format!(
                    "{subject}: the packs are not the published version {stored}"
                )));
            }
            stored + 1
        };
        decided.insert(subject, (version, hash));
    }

    let options = ConvertOptions {
        signer: Some(signer.clone()),
        ..ConvertOptions::default()
    };
    for input in &inputs {
        let Some(&(version, _)) = decided.get(input.subject.as_str()) else {
            continue;
        };
        let (mut file, header) = open(&input.path)?;
        if header.digest_hex() != input.digest {
            return Err(ConvertError::Input(format!(
                "{}: changed on disk while adding redirect titles",
                input.path.display()
            )));
        }
        let mut objects = objects(&mut file, &header)?;
        objects.insert(RECORD_TABLE.into(), input.records.clone());
        let mut manifest = header.manifest.clone();
        manifest.version = version;
        manifest.counts.titles = input.table.titles.len() as u64;
        for object in &mut manifest.objects {
            if object.path == RECORD_TABLE {
                object.sha256 = format!("{:x}", Sha256::digest(&input.records));
                object.bytes = input.records.len() as u64;
            }
        }
        report
            .packs
            .push(publish(out_dir, &manifest, &options, |object, writer| {
                writer.write_all(&objects[&object.path])
            })?);
        report.counts.push(RedirectPackCount {
            pack_id: input.pack_id.clone(),
            names_added: input.added,
            record_bytes_before: input.record_bytes,
            record_bytes_after: input.records.len() as u64,
        });
    }
    for (subject, (version, hash)) in decided {
        registry.versions.insert(subject.to_owned(), version);
        registry.content_hashes.insert(subject.to_owned(), hash);
    }
    registry.save(registry_dir)?;
    Ok(report)
}
