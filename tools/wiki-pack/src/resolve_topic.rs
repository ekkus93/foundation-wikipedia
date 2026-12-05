//! `wiki-pack resolve-dump-topic` (PACK-002): resolve category roots against
//! a public dump's category tables and show what would be selected — counts,
//! categories reached and warnings — before any article or image is fetched.

use std::ffi::OsString;
use std::path::Path;

use serde_json::json;
use wiki_pack_builder::dump_categories::{
    resolve_dump_topic, DumpCategoryTables, DumpTopic, TopicProgress, TABLE_NAMES,
};
use wiki_pack_builder::dump_related::RelatedLinks;
use wiki_pack_builder::pack_build::PackDefinition;
use wiki_pack_builder::selection::Rules;

pub const USAGE: &str = "       wiki-pack resolve-dump-topic [--json] [--depth <n>] [--limit <pages>] [--include <page-id>]... [--exclude <page-id>]... [--related <min-links> <max-pages> [--hub-limit <wiki-links>] [--skip-template-links]] <tables-dir> <project> <YYYYMMDD> <Category:Root>...";

/// Categories listed in the text report, largest first.
const LISTED_CATEGORIES: usize = 20;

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
    let mut related: Option<RelatedLinks> = None;
    let mut hub_limit = None;
    let mut skip_template_links = false;
    let mut rules = Rules {
        roots: Vec::new(),
        include: Vec::new(),
        exclude: Vec::new(),
        depth_limit: 2,
        page_limit: 50_000,
    };
    let mut positional = Vec::new();
    let mut rest = fields.into_iter();
    while let Some(field) = rest.next() {
        match field {
            "--json" => json_output = true,
            "--depth" => rules.depth_limit = number(rest.next(), "--depth")? as usize,
            "--limit" => rules.page_limit = number(rest.next(), "--limit")? as usize,
            "--include" => rules.include.push(number(rest.next(), "--include")?),
            "--exclude" => rules.exclude.push(number(rest.next(), "--exclude")?),
            "--related" => {
                related = Some(RelatedLinks {
                    min_links: number(rest.next(), "--related")? as usize,
                    max_pages: number(rest.next(), "--related")? as usize,
                    max_wiki_links: None,
                    skip_template_links: false,
                })
            }
            "--hub-limit" => hub_limit = Some(number(rest.next(), "--hub-limit")?),
            "--skip-template-links" => skip_template_links = true,
            option if option.starts_with("--") => {
                return Err(format!("unknown option {option}\n{USAGE}"))
            }
            value => positional.push(value),
        }
    }
    let [dir, project, date, roots @ ..] = positional.as_slice() else {
        return Err(format!(
            "expected tables directory, project, date and roots\n{USAGE}"
        ));
    };
    if roots.is_empty() {
        return Err(format!("name at least one category root\n{USAGE}"));
    }
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("the date must be YYYYMMDD\n{USAGE}"));
    }
    if let Some(rule) = &mut related {
        rule.max_wiki_links = hub_limit;
        rule.skip_template_links = skip_template_links;
    } else if hub_limit.is_some() {
        return Err(format!("--hub-limit needs --related\n{USAGE}"));
    } else if skip_template_links {
        return Err(format!("--skip-template-links needs --related\n{USAGE}"));
    }
    rules.roots = roots.iter().map(|root| (*root).to_owned()).collect();
    let tables = DumpCategoryTables::in_dir(Path::new(dir), project, date);
    let mut progress = |step| {
        let TopicProgress::Reading { table, pass } = step;
        eprintln!("Reading {table} (pass {pass})…");
    };
    let mut topic =
        resolve_dump_topic(&tables, &rules, &mut progress).map_err(|error| error.to_string())?;
    if let Some(rule) = &related {
        let pagelinks = DumpCategoryTables::pagelinks_in(Path::new(dir), project, date);
        let templatelinks = DumpCategoryTables::templatelinks_in(Path::new(dir), project, date);
        topic = topic
            .with_related(
                &tables,
                &pagelinks,
                &templatelinks,
                &rules.exclude,
                rule,
                &mut progress,
            )
            .map_err(|error| error.to_string())?;
    }
    report(&topic, &rules, project, date, json_output)
}

pub const DEFINITION_USAGE: &str =
    "       wiki-pack resolve-definition [--json | --manifest] <definition.json> <tables-dir>";

/// `wiki-pack resolve-definition` (PACK-005): resolve a pack definition's
/// categories against its pinned tables. `--manifest` prints only the
/// page-ID manifest (`page_id<TAB>title` lines), the reproducible result a
/// definition is kept with.
pub fn run_definition(args: &[OsString]) -> Result<String, String> {
    let fields: Vec<&str> = args
        .iter()
        .map(|value| value.to_str())
        .collect::<Option<_>>()
        .ok_or("arguments must be UTF-8")?;
    let (mode, definition, dir) = match fields.as_slice() {
        [definition, dir] => ("", definition, dir),
        [mode @ ("--json" | "--manifest"), definition, dir] => (*mode, definition, dir),
        _ => {
            return Err(format!(
                "expected a definition and a tables directory\n{DEFINITION_USAGE}"
            ))
        }
    };
    let definition = PackDefinition::read(Path::new(definition))?;
    let topic = definition
        .categories
        .as_ref()
        .ok_or("this definition does not choose articles by category")?;
    let rules = topic.rules();
    let resolved = topic
        .resolve(
            &rules,
            Path::new(dir),
            &definition.project,
            &definition.source.generation,
            &mut |step| {
                let TopicProgress::Reading { table, pass } = step;
                eprintln!("Reading {table} (pass {pass})…");
            },
        )
        .map_err(|error| error.to_string())?;
    if mode == "--manifest" {
        return Ok(resolved.manifest().trim_end().to_owned());
    }
    let date = definition.source.generation.replace('-', "");
    report(
        &resolved,
        &rules,
        &definition.project,
        &date,
        mode == "--json",
    )
}

fn report(
    topic: &DumpTopic,
    rules: &Rules,
    project: &str,
    date: &str,
    json_output: bool,
) -> Result<String, String> {
    let hidden = topic.categories.iter().filter(|c| c.hidden).count();
    if json_output {
        let tables: serde_json::Map<_, _> = TABLE_NAMES
            .iter()
            .zip(&topic.table_sha256)
            .map(|(name, digest)| {
                (
                    DumpCategoryTables::file_name(project, date, name),
                    json!(digest),
                )
            })
            .collect();
        let value = json!({
            "project": project,
            "date": date,
            "roots": topic.roots,
            "depth_limit": rules.depth_limit,
            "page_limit": rules.page_limit,
            "include": rules.include,
            "exclude": rules.exclude,
            "pages": topic.page_ids.len(),
            "manifest_sha256": topic.manifest_sha256(),
            "categories_reached": topic.categories.len(),
            "hidden_categories_skipped": hidden,
            "disambiguations": topic.disambiguations,
            "redirects_resolved": topic.redirects_resolved,
            "redirects_dropped": topic.redirects_dropped,
            "warnings": topic.warnings,
            "tables": tables,
            "pagelinks_sha256": topic.pagelinks_sha256,
            "templatelinks_sha256": topic.templatelinks_sha256,
            "template_links_left_out": topic.template_links_left_out,
            "related": topic.related.iter().map(|page| json!({
                "page_id": page.page_id,
                "title": page.title,
                "links": page.links,
                "wiki_links": page.wiki_links,
            })).collect::<Vec<_>>(),
            "categories": topic.categories.iter().map(|c| json!({
                "name": c.name,
                "depth": c.depth,
                "articles": c.articles,
                "subcategories": c.subcategories,
                "hidden": c.hidden,
                "left_out": c.left_out,
                "possible_leak": c.possible_leak,
            })).collect::<Vec<_>>(),
            "selection": topic.page_ids.iter().map(|id| json!({
                "page_id": id,
                "title": topic.titles[id],
            })).collect::<Vec<_>>(),
        });
        return serde_json::to_string_pretty(&value).map_err(|e| e.to_string());
    }
    let mut text = format!(
        "{} articles from {} categories (depth {}, limit {}); {} hidden categories skipped.\n\
         {} disambiguation pages, {} redirects resolved, {} broken redirects left out.\n\
         Page-ID manifest SHA-256 {}\n",
        topic.page_ids.len(),
        topic.categories.len(),
        rules.depth_limit,
        rules.page_limit,
        hidden,
        topic.disambiguations.len(),
        topic.redirects_resolved,
        topic.redirects_dropped.len(),
        topic.manifest_sha256(),
    );
    if let Some(digest) = &topic.pagelinks_sha256 {
        text.push_str(&format!(
            "Related articles added ({}, pagelinks SHA-256 {digest}):\n",
            topic.related.len()
        ));
        if let Some(digest) = &topic.templatelinks_sha256 {
            text.push_str(&format!(
                "  {} links from templates the articles transclude left out (templatelinks SHA-256 {digest})\n",
                topic.template_links_left_out
            ));
        }
        for page in &topic.related {
            text.push_str(&format!(
                "  {} — linked from {} selected articles ({} across the wiki)\n",
                page.title, page.links, page.wiki_links
            ));
        }
    }
    let mut largest: Vec<_> = topic.categories.iter().filter(|c| !c.hidden).collect();
    largest.sort_by(|a, b| b.articles.cmp(&a.articles).then(a.name.cmp(&b.name)));
    text.push_str("Largest categories:\n");
    for category in largest.iter().take(LISTED_CATEGORIES) {
        text.push_str(&format!(
            "  {} — {} articles, {} subcategories (depth {})\n",
            category.name, category.articles, category.subcategories, category.depth
        ));
    }
    let mut leaks: Vec<_> = topic
        .categories
        .iter()
        .filter(|c| c.possible_leak.is_some() && !c.hidden && !c.left_out && c.articles > 0)
        .collect();
    leaks.sort_by(|a, b| b.articles.cmp(&a.articles).then(a.name.cmp(&b.name)));
    if !leaks.is_empty() {
        text.push_str(&format!("Possible topic leaks ({}):\n", leaks.len()));
        for category in leaks.iter().take(LISTED_CATEGORIES) {
            text.push_str(&format!(
                "  {} — {} articles (depth {}): {}\n",
                category.name,
                category.articles,
                category.depth,
                category.possible_leak.unwrap_or_default()
            ));
        }
    }
    if !topic.warnings.is_empty() {
        text.push_str(&format!("Warnings ({}):\n", topic.warnings.len()));
        for warning in &topic.warnings {
            // Page IDs in warnings are easier to judge with their titles.
            let titled = warning
                .rsplit_once(": ")
                .and_then(|(_, id)| id.parse::<u64>().ok())
                .and_then(|id| topic.titles.get(&id))
                .map(|title| format!("{warning} ({title})"))
                .unwrap_or_else(|| warning.clone());
            text.push_str(&format!("  {titled}\n"));
        }
    }
    Ok(text.trim_end().to_owned())
}
