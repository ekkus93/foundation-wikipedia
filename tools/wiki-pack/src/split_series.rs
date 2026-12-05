//! `wiki-pack split-series`: turn a subject's page-ID manifest into a series
//! of pack definitions, each from one member of the dump generation, with an
//! index of the series.

use std::ffi::OsString;
use std::path::Path;

use serde_json::json;
use sha2::{Digest, Sha256};
use wiki_pack_builder::public_dump_pack::MAX_DUMP_PACK_ARTICLES;
use wiki_pack_builder::series::{split_series, SeriesSource};

use crate::mostly_tagged::{read_manifest, read_small};

pub const USAGE: &str = "       wiki-pack split-series [--pack-size <n>] [--image-width <330|500|960|1280>] <manifest.tsv> <SHA256SUMS> <project> <language> <YYYY-MM-DD> <id-prefix> <name> <new-dir>";

pub fn run(args: &[OsString]) -> Result<String, String> {
    let fields: Vec<&str> = args
        .iter()
        .map(|value| value.to_str())
        .collect::<Option<_>>()
        .ok_or("arguments must be UTF-8")?;
    let mut pack_size = MAX_DUMP_PACK_ARTICLES;
    let mut image_width = None;
    let mut rest = Vec::new();
    let mut fields = fields.into_iter();
    while let Some(field) = fields.next() {
        match field {
            "--pack-size" => {
                pack_size = fields
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or(format!("--pack-size needs a whole number\n{USAGE}"))?
            }
            "--image-width" => {
                image_width = Some(
                    fields
                        .next()
                        .and_then(|v| v.parse().ok())
                        .ok_or(format!("--image-width needs a whole number\n{USAGE}"))?,
                )
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}"))
            }
            other => rest.push(other),
        }
    }
    let [manifest_path, inventory_path, project, language, generation, prefix, name, out] =
        rest.as_slice()
    else {
        return Err(format!("split-series needs eight arguments\n{USAGE}"));
    };
    let manifest_text = read_small(manifest_path)?;
    let articles = read_manifest(manifest_path)?;
    if articles.is_empty() {
        return Err(format!("{manifest_path} lists no article"));
    }
    let inventory = read_small(inventory_path)?;
    let inventory_sha256 = hex(&Sha256::digest(inventory.as_bytes()));
    let source =
        SeriesSource::from_inventory(&inventory, &inventory_sha256, project, language, generation)
            .map_err(|error| format!("{inventory_path}: {error}"))?;
    let series = split_series(&articles, &source, prefix, name, pack_size, image_width)
        .map_err(|error| error.to_string())?;
    let out = Path::new(out);
    std::fs::create_dir(out).map_err(|error| format!("{}: {error}", out.display()))?;
    let mut index = Vec::new();
    for pack in &series.packs {
        let bytes = serde_json::to_vec_pretty(pack).map_err(|error| error.to_string())?;
        let file = format!("{}.json", pack.pack_id);
        write_new(&out.join(&file), &bytes)?;
        index.push(json!({
            "pack_id": pack.pack_id,
            "name": pack.name,
            "definition": file,
            "definition_sha256": hex(&Sha256::digest(&bytes)),
            "member": pack.source.member,
            "articles": pack.include.len(),
            "first": pack.include.first(),
            "last": pack.include.last(),
        }));
    }
    let summary = json!({
        "name": name,
        "project": project,
        "generation": generation,
        "manifest_sha256": hex(&Sha256::digest(manifest_text.as_bytes())),
        "inventory_sha256": inventory_sha256,
        "articles": articles.len() - series.outside.len(),
        "pack_size": pack_size,
        "image_width": image_width,
        "packs": index,
        "outside_every_member": series.outside.iter().map(|(id, title)| json!({
            "page_id": id, "title": title,
        })).collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_vec_pretty(&summary).map_err(|error| error.to_string())?;
    write_new(&out.join("series.json"), &bytes)?;
    let members = series
        .packs
        .iter()
        .map(|pack| pack.source.member.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    Ok(format!(
        "{} packs of at most {pack_size} from {members} dump members, {} articles; {} articles are in no member and were left out.\nWrote {} definitions and series.json to {}",
        series.packs.len(),
        articles.len() - series.outside.len(),
        series.outside.len(),
        series.packs.len(),
        out.display()
    ))
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push_str(&format!("{byte:02x}"));
    }
    text
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("{}: {error}", path.display()))
}
