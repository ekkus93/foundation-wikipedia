//! `wiki-pack add-mostly-tagged`: add the untagged articles of a subject's
//! categories when most of a category's articles are tagged by the subject's
//! WikiProjects, and list what was left out for review.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::Write;
use std::path::Path;

use serde_json::json;
use wiki_pack_builder::dump_categories::{DumpCategoryTables, TopicProgress};
use wiki_pack_builder::dump_projects::{mostly_tagged_category_members, ShareRule};

pub const USAGE: &str = "       wiki-pack add-mostly-tagged [--json] [--share <percent>] [--min-tagged <n>] [--manifest <new-file.tsv>] <tagged.tsv> <categories.txt> <tables-dir> <project> <YYYYMMDD>";

/// Largest manifest or category list read.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024;

pub(crate) fn read_small(path: &str) -> Result<String, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| format!("{path}: {error}"))?
        .len();
    if size > MAX_INPUT_BYTES {
        return Err(format!("{path} is larger than 256 MiB"));
    }
    std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))
}

/// A `page_id<TAB>title` manifest, as `resolve-project-tags` writes it.
pub(crate) fn read_manifest(path: &str) -> Result<BTreeMap<u64, String>, String> {
    let mut pages = BTreeMap::new();
    for (number, line) in read_small(path)?.lines().enumerate() {
        let (id, title) = line
            .split_once('\t')
            .and_then(|(id, title)| Some((id.parse::<u64>().ok()?, title)))
            .filter(|(id, title)| *id > 0 && !title.is_empty())
            .ok_or_else(|| format!("{path} line {}: not page_id<TAB>title", number + 1))?;
        if pages.insert(id, title.to_owned()).is_some() {
            return Err(format!("{path} line {}: page {id} twice", number + 1));
        }
    }
    Ok(pages)
}

fn number(value: Option<&str>, what: &str) -> Result<u64, String> {
    value
        .and_then(|v| v.parse::<u64>().ok())
        .ok_or_else(|| format!("{what} needs a whole number\n{USAGE}"))
}

pub fn run(args: &[OsString]) -> Result<String, String> {
    let fields: Vec<&str> = args
        .iter()
        .map(|value| value.to_str())
        .collect::<Option<_>>()
        .ok_or("arguments must be UTF-8")?;
    let mut json_output = false;
    let mut manifest = None;
    let mut rule = ShareRule {
        min_share_percent: 50,
        min_tagged: 3,
    };
    let mut rest = Vec::new();
    let mut fields = fields.into_iter();
    while let Some(field) = fields.next() {
        match field {
            "--json" => json_output = true,
            "--share" => {
                rule.min_share_percent = u8::try_from(number(fields.next(), "--share")?)
                    .map_err(|_| format!("--share is a percentage\n{USAGE}"))?
            }
            "--min-tagged" => {
                rule.min_tagged = number(fields.next(), "--min-tagged")? as usize;
            }
            "--manifest" => {
                manifest = Some(
                    fields
                        .next()
                        .ok_or(format!("--manifest needs a file\n{USAGE}"))?,
                )
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}\n{USAGE}"))
            }
            other => rest.push(other),
        }
    }
    let [tagged_path, categories_path, dir, project, date] = rest.as_slice() else {
        return Err(format!(
            "add-mostly-tagged needs a tagged manifest, a category list, a tables directory, project and date\n{USAGE}"
        ));
    };
    let tagged = read_manifest(tagged_path)?;
    let categories: Vec<String> = read_small(categories_path)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if categories.is_empty() {
        return Err(format!("{categories_path} names no category"));
    }
    let tables = DumpCategoryTables::in_dir(Path::new(dir), project, date);
    let mut progress = |step| {
        let TopicProgress::Reading { table, pass } = step;
        eprintln!("Reading {table} (pass {pass})…");
    };
    let ids: BTreeSet<u64> = tagged.keys().copied().collect();
    let found = mostly_tagged_category_members(&tables, &categories, &ids, rule, &mut progress)
        .map_err(|error| error.to_string())?;
    let mut combined = tagged.clone();
    for (id, (title, _)) in &found.added {
        combined.insert(*id, title.clone());
    }
    if let Some(path) = manifest {
        let mut text = String::new();
        for (id, title) in &combined {
            text.push_str(&format!("{id}\t{title}\n"));
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| format!("{path}: {error}"))?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|error| format!("{path}: {error}"))?;
    }
    let mostly = found.categories.iter().filter(|c| c.mostly_tagged).count();
    if json_output {
        return Ok(json!({
            "rule": {"min_share_percent": rule.min_share_percent, "min_tagged": rule.min_tagged},
            "tagged": tagged.len(),
            "categories": found.categories.len(),
            "mostly_tagged_categories": mostly,
            "missing_categories": found.missing_categories,
            "added": found.added.iter().map(|(id, (title, category))| json!({
                "page_id": id, "title": title, "category": category,
            })).collect::<Vec<_>>(),
            "left_out": found.left_out.iter().map(|(id, title)| json!({
                "page_id": id, "title": title,
            })).collect::<Vec<_>>(),
            "articles": combined.len(),
            "category_shares": found.categories.iter().map(|c| json!({
                "name": c.name, "articles": c.articles, "tagged": c.tagged,
                "mostly_tagged": c.mostly_tagged,
            })).collect::<Vec<_>>(),
            "table_sha256": found.table_sha256,
        })
        .to_string());
    }
    let mut text = format!(
        "{} tagged articles; {} of {} categories are at least {}% tagged (with {} or more tagged); {} categories not in the dump.\n\
         Added {} untagged articles from those categories; left out {} untagged articles of the others.\n\
         {} articles in all.\n",
        tagged.len(),
        mostly,
        found.categories.len(),
        rule.min_share_percent,
        rule.min_tagged,
        found.missing_categories,
        found.added.len(),
        found.left_out.len(),
        combined.len(),
    );
    for (table, digest) in &found.table_sha256 {
        text.push_str(&format!("{table} SHA-256 {digest}\n"));
    }
    Ok(text)
}
