//! `wiki-pack resolve-project-tags`: the articles WikiProjects have tagged
//! for each subject, from a public dump's tables, with counts, overlaps and
//! a page-ID manifest. Nothing is fetched.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;

use serde_json::json;
use wiki_pack_builder::dump_categories::{DumpCategoryTables, TopicProgress};
use wiki_pack_builder::dump_projects::{project_tagged_articles, ProjectTagged};

pub const USAGE: &str = "       wiki-pack resolve-project-tags [--json] [--manifest <new-file.tsv>] <tables-dir> <project> <YYYYMMDD> <subject>...";

pub fn run(args: &[OsString]) -> Result<String, String> {
    let fields: Vec<&str> = args
        .iter()
        .map(|value| value.to_str())
        .collect::<Option<_>>()
        .ok_or("arguments must be UTF-8")?;
    let mut json_output = false;
    let mut manifest = None;
    let mut rest = Vec::new();
    let mut fields = fields.into_iter();
    while let Some(field) = fields.next() {
        match field {
            "--json" => json_output = true,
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
    let [dir, project, date, subjects @ ..] = rest.as_slice() else {
        return Err(format!(
            "resolve-project-tags needs a tables directory, project, date and subjects\n{USAGE}"
        ));
    };
    if subjects.is_empty() {
        return Err(format!(
            "name at least one subject, e.g. mathematics\n{USAGE}"
        ));
    }
    let tables = DumpCategoryTables::in_dir(Path::new(dir), project, date);
    let mut progress = |step| {
        let TopicProgress::Reading { table, pass } = step;
        eprintln!("Reading {table} (pass {pass})…");
    };
    let subjects: Vec<String> = subjects.iter().map(|s| (*s).to_owned()).collect();
    let found = project_tagged_articles(&tables, &subjects, &mut progress)
        .map_err(|error| error.to_string())?;
    if let Some(path) = manifest {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| format!("{path}: {error}"))?;
        file.write_all(found.manifest().as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|error| format!("{path}: {error}"))?;
    }
    Ok(if json_output {
        report_json(&found).to_string()
    } else {
        report_text(&found)
    })
}

fn report_json(found: &ProjectTagged) -> serde_json::Value {
    json!({
        "subjects": found.subjects.iter().map(|subject| json!({
            "subject": subject.subject,
            "articles": subject.page_ids.len(),
            "talk_pages_by_class": subject.talk_pages_by_class,
        })).collect::<Vec<_>>(),
        "articles": found.union.len(),
        "tagged_by_n_subjects": found.overlap_counts(),
        "followed_moves": found.followed_moves,
        "talk_without_article": found.talk_without_article,
        "not_talk_pages": found.not_talk_pages,
        "table_sha256": found.table_sha256,
    })
}

fn report_text(found: &ProjectTagged) -> String {
    let mut text = String::new();
    for subject in &found.subjects {
        let classes: Vec<String> = subject
            .talk_pages_by_class
            .iter()
            .map(|(class, n)| format!("{class} {n}"))
            .collect();
        text.push_str(&format!(
            "{}: {} articles (talk pages by class: {})\n",
            subject.subject,
            subject.page_ids.len(),
            classes.join(", ")
        ));
    }
    text.push_str(&format!(
        "All subjects together: {} articles\n",
        found.union.len()
    ));
    if found.subjects.len() > 1 {
        let overlap: Vec<String> = found
            .overlap_counts()
            .iter()
            .enumerate()
            .filter(|(_, n)| **n > 0)
            .map(|(k, n)| format!("{n} by {}", k + 1))
            .collect();
        text.push_str(&format!(
            "Tagged by how many subjects: {}\n",
            overlap.join(", ")
        ));
    }
    text.push_str(&format!(
        "{} found by following a moved article; {} tagged talk pages have no article; {} tagged pages are not article talk pages\n",
        found.followed_moves, found.talk_without_article, found.not_talk_pages
    ));
    for (table, digest) in &found.table_sha256 {
        text.push_str(&format!("{table} SHA-256 {digest}\n"));
    }
    text
}
