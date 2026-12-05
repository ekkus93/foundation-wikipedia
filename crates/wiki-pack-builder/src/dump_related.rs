//! PACK-002: a bounded "related articles" option from public dump data.
//!
//! Following every link of a topic's articles would take in years,
//! countries and other hubs, and quickly exceed a pack. Instead the articles
//! the topic links to are ranked by how many of the topic's articles link to
//! them. Those linked from at least `min_links` of them are added, most
//! linked first, up to `max_pages`.
//!
//! Hubs (an identifier like ISBN that citation templates link everywhere)
//! are linked from many topic articles too, so each candidate's links from
//! articles across the whole wiki are counted as well:
//! - among candidates linked equally often from the topic, the one with
//!   fewer links wiki-wide (more specific to the topic) comes first;
//! - `max_wiki_links`, when set, leaves out candidates linked more often
//!   than that wiki-wide.
//!
//! Remaining ties go to the lower page ID, so the same tables and rule
//! always add the same pages.
//!
//! The links come from the same dump generation's `pagelinks` table (read
//! twice), resolved through `linktarget`, `page` and `redirect`.
//! Disambiguation pages (`page_props`) are never added. Memory follows the
//! topic's own links, not the wiki.
//!
//! Navigation boxes: `pagelinks` records a template's links as links of every
//! article that transcludes it, so a periodic-table box makes each element
//! "linked" from every other element. With `skip_template_links`, a link
//! from a topic article is left out when the article transcludes a template
//! (`templatelinks`) and that template's own page links to the same target
//! (`pagelinks` rows from namespace 10). `pagelinks` cannot tell a link that
//! is both in the article text and in a transcluded template from a
//! template-only one, so such a link is left out too.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::dump_categories::{
    field, read, DumpCategoryTables, DumpTopicError, TopicProgress, LINKTARGET, PAGE, PAGE_PROPS,
    REDIRECT, TABLE_NAMES,
};
use crate::dump_sql::{SqlDumpError, SqlTable, SqlValue};

const NS_ARTICLE: i64 = 0;
const NS_TEMPLATE: i64 = 10;
/// Most (template, article) pairs the topic's articles may have while
/// looking for template links.
const MAX_TOPIC_TEMPLATES: usize = 1_000_000;
/// Most links from the topic's articles kept while counting.
const MAX_TOPIC_LINKS: usize = 5_000_000;
/// Most articles a topic may have when looking for related ones.
pub const MAX_RELATED_SOURCES: usize = 100_000;
/// Most related articles one rule may add (one pack's article cap).
pub const MAX_RELATED_PAGES: usize = 500;

pub const PAGELINKS: SqlTable = SqlTable {
    name: "pagelinks",
    columns: &["pl_from", "pl_from_namespace", "pl_target_id"],
};

pub const TEMPLATELINKS: SqlTable = SqlTable {
    name: "templatelinks",
    columns: &["tl_from", "tl_from_namespace", "tl_target_id"],
};

fn is_false(value: &bool) -> bool {
    !*value
}

/// The rule: add articles linked from at least `min_links` of the topic's
/// articles, most linked first, at most `max_pages` of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedLinks {
    pub min_links: usize,
    pub max_pages: usize,
    /// Leave out articles linked from more than this many articles across
    /// the wiki (hubs such as identifiers and countries).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_wiki_links: Option<u64>,
    /// Leave out links that come from templates the article transcludes
    /// (navigation boxes); needs the `templatelinks` table.
    #[serde(default, skip_serializing_if = "is_false")]
    pub skip_template_links: bool,
}

impl RelatedLinks {
    /// `min_links` 1 to 500, `max_pages` 1 to [`MAX_RELATED_PAGES`] and a
    /// `max_wiki_links` of at least 1 when set.
    pub fn valid(&self) -> bool {
        (1..=500).contains(&self.min_links)
            && (1..=MAX_RELATED_PAGES).contains(&self.max_pages)
            && self.max_wiki_links != Some(0)
    }
}

/// One added article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedPage {
    pub page_id: u64,
    /// Title with spaces.
    pub title: String,
    /// How many of the topic's articles link to it.
    pub links: usize,
    /// Links to it from articles across the wiki (a link to one of its
    /// redirects counts too).
    pub wiki_links: u64,
}

/// The articles a rule adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelatedPages {
    /// Most linked from the topic first, then fewest links wiki-wide, then
    /// by page ID.
    pub pages: Vec<RelatedPage>,
    /// Articles that met `min_links` (and `max_wiki_links`), before
    /// `max_pages` was applied.
    pub qualified: usize,
    /// Articles that met `min_links` but were left out by `max_wiki_links`.
    pub hubs_left_out: usize,
    /// SHA-256 of the `pagelinks` file.
    pub pagelinks_sha256: String,
    /// With `skip_template_links`: links from the topic's articles left out
    /// because a template they transclude links to the same target.
    pub template_links_left_out: usize,
    /// SHA-256 of the `templatelinks` file, when it was read.
    pub templatelinks_sha256: Option<String>,
}

/// Find the articles `rule` adds to `selected` (the topic's article page
/// IDs). `known_sha256` are the digests of the five category tables from
/// the topic's own resolve, in [`TABLE_NAMES`] order: a table that changed
/// since is refused. Pages in `selected` or `excluded` are never added.
/// `templatelinks` is read only when the rule skips template links.
#[allow(clippy::too_many_arguments)]
pub fn related_by_links(
    tables: &DumpCategoryTables,
    pagelinks: &Path,
    templatelinks: &Path,
    known_sha256: &[String; 5],
    selected: &BTreeSet<u64>,
    excluded: &BTreeSet<u64>,
    rule: &RelatedLinks,
    progress: &mut dyn FnMut(TopicProgress),
) -> Result<RelatedPages, DumpTopicError> {
    if !rule.valid() {
        return Err(DumpTopicError::TooLarge(
            "related articles: min_links must be 1 to 500, max_pages 1 to 500 and max_wiki_links at least 1",
        ));
    }
    if selected.len() > MAX_RELATED_SOURCES {
        return Err(DumpTopicError::TooLarge(
            "articles to look for related ones",
        ));
    }
    let mut digests: BTreeMap<&'static str, String> = TABLE_NAMES
        .iter()
        .zip(known_sha256)
        .filter(|(_, digest)| !digest.is_empty())
        .map(|(name, digest)| (*name, digest.clone()))
        .collect();
    let sources: HashSet<u32> = selected
        .iter()
        .filter_map(|id| u32::try_from(*id).ok())
        .collect();

    // pagelinks: which link targets each topic article links to.
    let mut targets: HashMap<u64, Vec<u32>> = HashMap::new();
    let mut kept = 0usize;
    read(pagelinks, &PAGELINKS, 1, progress, &mut digests, |row| {
        let from = field(
            row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
            "pl_from",
        )?;
        if field(row[1].as_i64(), "pl_from_namespace")? != NS_ARTICLE || !sources.contains(&from) {
            return Ok(());
        }
        targets
            .entry(field(row[2].as_u64(), "pl_target_id")?)
            .or_default()
            .push(from);
        kept += 1;
        if kept > MAX_TOPIC_LINKS {
            return Err(SqlDumpError::Row("too many links".into()));
        }
        Ok(())
    })
    .map_err(|error| match error {
        DumpTopicError::Sql(_, SqlDumpError::Row(why)) if why == "too many links" => {
            DumpTopicError::TooLarge("links from the topic's articles")
        }
        other => other,
    })?;
    let pagelinks_sha256 = digests
        .get(PAGELINKS.name)
        .cloned()
        .expect("a read table has a digest");

    // templatelinks: which templates each topic article transcludes.
    let mut transcluders: HashMap<u64, HashSet<u32>> = HashMap::new();
    if rule.skip_template_links {
        let mut kept = 0usize;
        read(
            templatelinks,
            &TEMPLATELINKS,
            1,
            progress,
            &mut digests,
            |row| {
                let from = field(
                    row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                    "tl_from",
                )?;
                if field(row[1].as_i64(), "tl_from_namespace")? != NS_ARTICLE
                    || !sources.contains(&from)
                {
                    return Ok(());
                }
                transcluders
                    .entry(field(row[2].as_u64(), "tl_target_id")?)
                    .or_default()
                    .insert(from);
                kept += 1;
                if kept > MAX_TOPIC_TEMPLATES {
                    return Err(SqlDumpError::Row("too many templates".into()));
                }
                Ok(())
            },
        )
        .map_err(|error| match error {
            DumpTopicError::Sql(_, SqlDumpError::Row(why)) if why == "too many templates" => {
                DumpTopicError::TooLarge("templates used by the topic's articles")
            }
            other => other,
        })?;
    }
    let templatelinks_sha256 = digests.get(TEMPLATELINKS.name).cloned();

    // linktarget: the article titles those targets name, and the templates'.
    let mut by_title: HashMap<Box<[u8]>, u64> = HashMap::new();
    let mut template_title: HashMap<Box<[u8]>, u64> = HashMap::new();
    read(
        &tables.linktarget,
        &LINKTARGET,
        2,
        progress,
        &mut digests,
        |row| {
            let id = field(row[0].as_u64(), "lt_id")?;
            let namespace = field(row[1].as_i64(), "lt_namespace")?;
            if namespace == NS_ARTICLE && targets.contains_key(&id) {
                by_title.insert(field(row[2].as_bytes(), "lt_title")?.into(), id);
            } else if namespace == NS_TEMPLATE && transcluders.contains_key(&id) {
                template_title.insert(field(row[2].as_bytes(), "lt_title")?.into(), id);
            }
            Ok(())
        },
    )?;

    // page: each title's page ID, and whether it is a redirect.
    let mut pages: HashMap<Box<[u8]>, (u32, bool)> = HashMap::new();
    let mut titles: HashMap<u32, Box<[u8]>> = HashMap::new();
    let mut template_page: HashMap<u32, u64> = HashMap::new();
    read(&tables.page, &PAGE, 3, progress, &mut digests, |row| {
        if row[1].as_i64() == Some(NS_TEMPLATE) && !template_title.is_empty() {
            let title = field(row[2].as_bytes(), "page_title")?;
            if let Some(target) = template_title.get(title) {
                let id = field(
                    row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                    "page_id",
                )?;
                template_page.insert(id, *target);
            }
            return Ok(());
        }
        if row[1].as_i64() != Some(NS_ARTICLE) {
            return Ok(());
        }
        let title = field(row[2].as_bytes(), "page_title")?;
        if by_title.contains_key(title) {
            let id = field(
                row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                "page_id",
            )?;
            let redirect = field(row[3].as_i64(), "page_is_redirect")? != 0;
            pages.insert(title.into(), (id, redirect));
            titles.insert(id, title.into());
        }
        Ok(())
    })?;

    // pagelinks: what those templates link to; a topic article that
    // transcludes one does not count that link.
    let mut template_links_left_out = 0usize;
    if !template_page.is_empty() {
        let mut from_templates: Vec<(u64, u64)> = Vec::new();
        read(pagelinks, &PAGELINKS, 3, progress, &mut digests, |row| {
            if field(row[1].as_i64(), "pl_from_namespace")? != NS_TEMPLATE {
                return Ok(());
            }
            let from = field(
                row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                "pl_from",
            )?;
            if let Some(template) = template_page.get(&from) {
                let target = field(row[2].as_u64(), "pl_target_id")?;
                if targets.contains_key(&target) {
                    from_templates.push((*template, target));
                }
            }
            Ok(())
        })?;
        for (template, target) in from_templates {
            if let Some(from) = targets.get_mut(&target) {
                let before = from.len();
                from.retain(|source| !transcluders[&template].contains(source));
                template_links_left_out += before - from.len();
            }
        }
    }

    // redirect: where each linked redirect leads (articles only).
    let redirect_ids: HashSet<u32> = pages
        .values()
        .filter(|(_, redirect)| *redirect)
        .map(|(id, _)| *id)
        .collect();
    let mut redirect_to: HashMap<u32, Box<[u8]>> = HashMap::new();
    if !redirect_ids.is_empty() {
        read(
            &tables.redirect,
            &REDIRECT,
            2,
            progress,
            &mut digests,
            |row| {
                let from = field(
                    row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                    "rd_from",
                )?;
                if redirect_ids.contains(&from)
                    && row[1].as_i64() == Some(NS_ARTICLE)
                    && (row[3] == SqlValue::Null || row[3].as_bytes() == Some(b""))
                {
                    redirect_to.insert(from, field(row[2].as_bytes(), "rd_title")?.into());
                }
                Ok(())
            },
        )?;
    }
    // page again: the redirect targets (kept only when not redirects).
    let wanted: HashSet<&[u8]> = redirect_to
        .values()
        .map(AsRef::as_ref)
        .filter(|title| !pages.contains_key(*title))
        .collect();
    let mut targets_of_redirects: HashMap<Box<[u8]>, (u32, bool)> = HashMap::new();
    if !wanted.is_empty() {
        read(&tables.page, &PAGE, 4, progress, &mut digests, |row| {
            if row[1].as_i64() != Some(NS_ARTICLE) {
                return Ok(());
            }
            let title = field(row[2].as_bytes(), "page_title")?;
            if wanted.contains(title) {
                let id = field(
                    row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                    "page_id",
                )?;
                let redirect = field(row[3].as_i64(), "page_is_redirect")? != 0;
                targets_of_redirects.insert(title.into(), (id, redirect));
            }
            Ok(())
        })?;
    }
    for (title, (id, _)) in &targets_of_redirects {
        titles.insert(*id, title.clone());
    }

    // Each linked article, with the distinct topic articles linking to it
    // (directly or through a redirect).
    let mut linked_from: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let mut article_of_target: HashMap<u64, u32> = HashMap::new();
    for (title, target) in &by_title {
        let Some(&(id, redirect)) = pages.get(title) else {
            continue; // a red link
        };
        let article = if redirect {
            match redirect_to
                .get(&id)
                .and_then(|to| pages.get(to).or_else(|| targets_of_redirects.get(to)))
            {
                Some(&(to, false)) => to,
                _ => continue, // broken, double or leaves the article namespace
            }
        } else {
            id
        };
        // Counted wiki-wide even when every link from the topic came from a
        // template, so a left-out link does not make a page look specific.
        article_of_target.insert(*target, article);
        let from = &targets[target];
        if !from.is_empty() {
            linked_from
                .entry(article)
                .or_default()
                .extend(from.iter().copied());
        }
    }
    linked_from.retain(|id, from| {
        let id = u64::from(*id);
        from.len() >= rule.min_links && !selected.contains(&id) && !excluded.contains(&id)
    });

    // page_props: disambiguation pages are never added.
    let mut disambiguation: HashSet<u32> = HashSet::new();
    if !linked_from.is_empty() {
        read(
            &tables.page_props,
            &PAGE_PROPS,
            2,
            progress,
            &mut digests,
            |row| {
                let Some(id) = row[0].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                    return Err(SqlDumpError::Row("bad pp_page value".into()));
                };
                if linked_from.contains_key(&id)
                    && field(row[1].as_bytes(), "pp_propname")? == b"disambiguation"
                {
                    disambiguation.insert(id);
                }
                Ok(())
            },
        )?;
    }
    linked_from.retain(|id, _| !disambiguation.contains(id));

    // pagelinks again: each candidate's links from articles wiki-wide.
    article_of_target.retain(|_, article| linked_from.contains_key(article));
    let mut wiki_links: HashMap<u32, u64> = HashMap::new();
    if !article_of_target.is_empty() {
        read(pagelinks, &PAGELINKS, 2, progress, &mut digests, |row| {
            if field(row[1].as_i64(), "pl_from_namespace")? != NS_ARTICLE {
                return Ok(());
            }
            let target = field(row[2].as_u64(), "pl_target_id")?;
            if let Some(article) = article_of_target.get(&target) {
                *wiki_links.entry(*article).or_default() += 1;
            }
            Ok(())
        })?;
    }

    let mut ranked: Vec<(u32, usize, u64)> = linked_from
        .iter()
        .map(|(id, from)| (*id, from.len(), wiki_links.get(id).copied().unwrap_or(0)))
        .collect();
    let before = ranked.len();
    if let Some(most) = rule.max_wiki_links {
        ranked.retain(|(_, _, wiki)| *wiki <= most);
    }
    let hubs_left_out = before - ranked.len();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)).then(a.0.cmp(&b.0)));
    let qualified = ranked.len();
    let mut added = Vec::new();
    for (id, links, wiki_links) in ranked.into_iter().take(rule.max_pages) {
        let title = std::str::from_utf8(&titles[&id])
            .map_err(|_| DumpTopicError::BadTitle(u64::from(id)))?
            .replace('_', " ");
        added.push(RelatedPage {
            page_id: u64::from(id),
            title,
            links,
            wiki_links,
        });
    }
    Ok(RelatedPages {
        pages: added,
        qualified,
        hubs_left_out,
        pagelinks_sha256,
        template_links_left_out,
        templatelinks_sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dump_categories::fixtures::{gz, link, page};

    /// Topic articles 1, 2, 3. Links:
    ///   Moon (10) from 1, 2, 3      -> 3 links
    ///   Sun (11) from 1, 2 and, through the redirect Sol (12), from 3 -> 3
    ///   Earth (13) from 1, 2 -> 2
    ///   Mars (14) from 1 -> 1
    ///   Mercury (15, disambiguation) from 1, 2, 3 -> never added
    ///   Red link Vulcan (lt 7, no page) from 1, 2, 3 -> nothing
    ///   Broken redirect Nowhere (16) from 1, 2 -> nothing
    ///   Talk page link (ns 1 source 50) to Mars -> not counted
    ///   2 links to 3 (a topic article) -> never added
    ///   Wiki-wide: Moon 5 links (two from outside the topic), Sun 3, Earth 2
    ///   Template Nav (page 100, namespace 10; linktarget 30) is transcluded
    ///   by articles 1 and 2 and links to Earth, Mars and Sun (not Moon).
    ///   Pagelinks counts Nav's links as links of 1 and 2 already.
    fn fixture(dir: &Path) -> (DumpCategoryTables, std::path::PathBuf) {
        let tables = DumpCategoryTables::in_dir(dir, "testwiki", "20261101");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(1, 0, "Tide", false),
                page(2, 0, "Gravity", false),
                page(3, 0, "Orbit", false),
                page(10, 0, "Moon", false),
                page(11, 0, "Sun", false),
                page(12, 0, "Sol", true),
                page(13, 0, "Earth", false),
                page(14, 0, "Mars", false),
                page(15, 0, "Mercury", false),
                page(16, 0, "Nowhere", true),
                page(50, 1, "Tide", false),
                page(100, 10, "Nav", false),
                page(101, 10, "Unused", false),
                page(200, 14, "Tides", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &[
                "(1,0,'Moon')".into(),
                "(2,0,'Sun')".into(),
                "(3,0,'Sol')".into(),
                "(4,0,'Earth')".into(),
                "(5,0,'Mars')".into(),
                "(6,0,'Mercury')".into(),
                "(7,0,'Vulcan')".into(),
                "(8,0,'Nowhere')".into(),
                "(9,0,'Orbit')".into(),
                "(10,14,'Moon')".into(),
                "(20,14,'Tides')".into(),
                "(30,10,'Nav')".into(),
                "(31,10,'Unused')".into(),
            ],
        );
        gz(
            &tables.redirect,
            &REDIRECT,
            &["(12,0,'Sun','','')".into(), "(16,0,'Missing','','')".into()],
        );
        gz(
            &tables.page_props,
            &PAGE_PROPS,
            &["(15,'disambiguation','',NULL)".into()],
        );
        // Category:Tides holds the topic's three articles.
        gz(
            &tables.categorylinks,
            &crate::dump_categories::CATEGORYLINKS,
            &[
                link(1, "page", 20),
                link(2, "page", 20),
                link(3, "page", 20),
            ],
        );
        let links = dir.join("testwiki-20261101-pagelinks.sql.gz");
        let rows: Vec<String> = [
            (1, 0, 1),
            (2, 0, 1),
            (3, 0, 1),
            (1, 0, 2),
            (2, 0, 2),
            (3, 0, 3),
            (1, 0, 4),
            (2, 0, 4),
            (1, 0, 5),
            (1, 0, 6),
            (2, 0, 6),
            (3, 0, 6),
            (1, 0, 7),
            (2, 0, 7),
            (3, 0, 7),
            (1, 0, 8),
            (2, 0, 8),
            (1, 0, 9),
            (2, 0, 9),
            (50, 1, 5),
            (1, 0, 10),
            (2, 0, 10),
            // The template's own links (they are also in 1 and 2 above).
            (100, 10, 4),
            (100, 10, 5),
            (100, 10, 2),
            // A template nobody in the topic transcludes links to Moon.
            (101, 10, 1),
            // Two articles outside the topic also link to Moon.
            (60, 0, 1),
            (61, 0, 1),
        ]
        .iter()
        .map(|(from, ns, target)| format!("({from},{ns},{target})"))
        .collect();
        gz(&links, &PAGELINKS, &rows);
        // Articles 1 and 2 transclude Nav. Article 60, a talk page and the
        // unrelated template's only user are outside the topic.
        gz(
            &templatelinks(dir),
            &TEMPLATELINKS,
            &[
                "(1,0,30)".into(),
                "(2,0,30)".into(),
                "(60,0,30)".into(),
                "(50,1,30)".into(),
                "(60,0,31)".into(),
            ],
        );
        (tables, links)
    }

    fn templatelinks(dir: &Path) -> std::path::PathBuf {
        dir.join("testwiki-20261101-templatelinks.sql.gz")
    }

    fn run(
        dir: &Path,
        rule: RelatedLinks,
        excluded: &[u64],
    ) -> Result<RelatedPages, DumpTopicError> {
        let (tables, links) = fixture(dir);
        related_by_links(
            &tables,
            &links,
            &templatelinks(dir),
            &Default::default(),
            &BTreeSet::from([1, 2, 3]),
            &excluded.iter().copied().collect(),
            &rule,
            &mut |_| {},
        )
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dump-related-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ids(related: &RelatedPages) -> Vec<(u64, usize)> {
        related.pages.iter().map(|p| (p.page_id, p.links)).collect()
    }

    #[test]
    fn most_linked_articles_are_added_first_through_redirects_without_disambiguations() {
        let dir = dir("ranked");
        let related = run(
            &dir,
            RelatedLinks {
                min_links: 2,
                max_pages: 10,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &[],
        )
        .unwrap();
        // Sun and Moon (3 topic links each; Sun has fewer links wiki-wide,
        // so it is more specific and comes first), then Earth (2). Mars has
        // one link, Mercury is a disambiguation page, Vulcan a red link,
        // Nowhere a broken redirect, Orbit and the category Moon are not
        // added, and the talk page's link is not counted.
        assert_eq!(ids(&related), vec![(11, 3), (10, 3), (13, 2)]);
        assert_eq!(related.pages[0].title, "Sun");
        let wiki: Vec<u64> = related.pages.iter().map(|p| p.wiki_links).collect();
        assert_eq!(wiki, vec![3, 5, 2], "Sun counts its redirect Sol's link");
        assert_eq!(related.qualified, 3);
        assert_eq!(related.hubs_left_out, 0);
        assert_eq!(related.pagelinks_sha256.len(), 64);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_page_cap_the_threshold_and_exclusions_bound_what_is_added() {
        let dir = dir("bounded");
        let capped = run(
            &dir,
            RelatedLinks {
                min_links: 1,
                max_pages: 2,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &[],
        )
        .unwrap();
        assert_eq!(ids(&capped), vec![(11, 3), (10, 3)]);
        assert_eq!(capped.qualified, 4, "Moon, Sun, Earth and Mars qualify");
        let strict = run(
            &dir,
            RelatedLinks {
                min_links: 3,
                max_pages: 10,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &[11],
        )
        .unwrap();
        assert_eq!(ids(&strict), vec![(10, 3)]);
        // Moon, linked from 5 articles wiki-wide, is a hub under a limit of 4.
        let no_hubs = run(
            &dir,
            RelatedLinks {
                min_links: 2,
                max_pages: 10,
                max_wiki_links: Some(4),
                skip_template_links: false,
            },
            &[],
        )
        .unwrap();
        assert_eq!(ids(&no_hubs), vec![(11, 3), (13, 2)]);
        assert_eq!(no_hubs.hubs_left_out, 1);
        assert!(run(
            &dir,
            RelatedLinks {
                min_links: 1,
                max_pages: 10,
                max_wiki_links: Some(0),
                skip_template_links: false,
            },
            &[],
        )
        .is_err());
        assert!(run(
            &dir,
            RelatedLinks {
                min_links: 0,
                max_pages: 10,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &[],
        )
        .is_err());
        assert!(run(
            &dir,
            RelatedLinks {
                min_links: 1,
                max_pages: 501,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &[],
        )
        .is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_same_tables_give_the_same_pages_and_a_changed_table_is_refused() {
        let dir = dir("stable");
        let rule = RelatedLinks {
            min_links: 1,
            max_pages: 10,
            max_wiki_links: None,
            skip_template_links: false,
        };
        let first = run(&dir, rule, &[]).unwrap();
        assert_eq!(run(&dir, rule, &[]).unwrap(), first);
        let (tables, links) = fixture(&dir);
        let mut known: [String; 5] = Default::default();
        known[0] = "00".repeat(32); // page, as if read earlier with other bytes
        let changed = related_by_links(
            &tables,
            &links,
            &templatelinks(&dir),
            &known,
            &BTreeSet::from([1, 2, 3]),
            &BTreeSet::new(),
            &rule,
            &mut |_| {},
        );
        assert!(
            matches!(changed, Err(DumpTopicError::ChangedDuringRead("page"))),
            "{changed:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_changed_pagelinks_layout_is_refused() {
        let dir = dir("layout");
        let (tables, links) = fixture(&dir);
        gz(
            &links,
            &SqlTable {
                name: "pagelinks",
                columns: &["pl_from", "pl_namespace", "pl_title", "pl_from_namespace"],
            },
            &[],
        );
        let result = related_by_links(
            &tables,
            &links,
            &templatelinks(&dir),
            &Default::default(),
            &BTreeSet::from([1]),
            &BTreeSet::new(),
            &RelatedLinks {
                min_links: 1,
                max_pages: 1,
                max_wiki_links: None,
                skip_template_links: false,
            },
            &mut |_| {},
        );
        assert!(
            matches!(result, Err(DumpTopicError::Sql("pagelinks", _))),
            "{result:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn skipping(min_links: usize) -> RelatedLinks {
        RelatedLinks {
            min_links,
            max_pages: 10,
            max_wiki_links: None,
            skip_template_links: true,
        }
    }

    #[test]
    fn links_that_come_from_transcluded_templates_can_be_left_out() {
        let dir = dir("templates");
        let plain = run(
            &dir,
            RelatedLinks {
                skip_template_links: false,
                ..skipping(1)
            },
            &[],
        )
        .unwrap();
        // Without the option the navigation box counts like the text, and
        // templatelinks is not read: no digest, nothing left out.
        assert_eq!(
            ids(&plain),
            vec![(11, 3), (10, 3), (13, 2), (14, 1)],
            "unchanged from before the option"
        );
        assert_eq!(plain.template_links_left_out, 0);
        assert_eq!(plain.templatelinks_sha256, None);

        let skipped = run(&dir, skipping(1), &[]).unwrap();
        // Nav, transcluded by articles 1 and 2, links to Earth, Mars and Sun:
        //  - Earth (from 1, 2) and Mars (from 1) were only linked through
        //    the box, so they go;
        //  - Sun was linked from 1 and 2 (the box, which we cannot tell from
        //    their text) and, through the redirect Sol, from 3 (not
        //    transcluding Nav): it keeps 1 link;
        //  - Moon is not in the box, and the other template, used only
        //    outside the topic, changes nothing.
        assert_eq!(ids(&skipped), vec![(10, 3), (11, 1)]);
        assert_eq!(skipped.template_links_left_out, 5);
        assert_eq!(
            skipped.templatelinks_sha256.as_ref().map(String::len),
            Some(64)
        );
        // Wiki-wide counts still include the templates' and other links.
        assert_eq!(skipped.pages[1].wiki_links, 3);
        let strict = run(&dir, skipping(2), &[]).unwrap();
        assert_eq!(ids(&strict), vec![(10, 3)]);
        // The same tables give the same result.
        assert_eq!(run(&dir, skipping(1), &[]).unwrap(), skipped);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_the_option_templatelinks_is_not_needed_and_a_changed_layout_is_refused_with_it() {
        let dir = dir("templatelinks-layout");
        let (tables, links) = fixture(&dir);
        let call = |rule: RelatedLinks| {
            related_by_links(
                &tables,
                &links,
                &templatelinks(&dir),
                &Default::default(),
                &BTreeSet::from([1, 2, 3]),
                &BTreeSet::new(),
                &rule,
                &mut |_| {},
            )
        };
        // An old layout (a namespace and title instead of a target ID).
        gz(
            &templatelinks(&dir),
            &SqlTable {
                name: "templatelinks",
                columns: &["tl_from", "tl_namespace", "tl_title", "tl_from_namespace"],
            },
            &[],
        );
        let refused = call(skipping(1));
        assert!(
            matches!(refused, Err(DumpTopicError::Sql("templatelinks", _))),
            "{refused:?}"
        );
        assert!(call(RelatedLinks {
            skip_template_links: false,
            ..skipping(1)
        })
        .is_ok());
        // A missing file is only an error when the option asks for it.
        std::fs::remove_file(templatelinks(&dir)).unwrap();
        assert!(matches!(call(skipping(1)), Err(DumpTopicError::Open(..))));
        assert!(call(RelatedLinks {
            skip_template_links: false,
            ..skipping(1)
        })
        .is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_definition_with_a_related_rule_pins_pagelinks_and_adds_its_pages() {
        use crate::pack_build::{CategoryTopic, TopicResolveError};
        use sha2::{Digest, Sha256};
        let dir = dir("definition");
        let (tables, links) = fixture(&dir);
        let digest = |path: &Path| format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()));
        let mut pinned: BTreeMap<String, String> = TABLE_NAMES
            .iter()
            .zip([
                &tables.page,
                &tables.linktarget,
                &tables.categorylinks,
                &tables.redirect,
                &tables.page_props,
            ])
            .map(|(name, path)| ((*name).to_owned(), digest(path)))
            .collect();
        pinned.insert("pagelinks".into(), digest(&links));
        let topic = CategoryTopic {
            roots: vec!["Category:Tides".into()],
            depth: 0,
            page_limit: 10,
            include_page_ids: Vec::new(),
            exclude_page_ids: vec![13],
            exclude_categories: Vec::new(),
            tables: pinned.clone(),
            related: Some(RelatedLinks {
                min_links: 2,
                max_pages: 10,
                max_wiki_links: None,
                skip_template_links: false,
            }),
        };
        let resolve = |topic: &CategoryTopic| {
            topic.resolve(&topic.rules(), &dir, "testwiki", "2026-11-01", &mut |_| {})
        };
        let resolved = resolve(&topic).unwrap();
        // The category's three articles, then Sun and Moon; Earth is
        // excluded by page ID, so it is never added either.
        assert_eq!(resolved.page_ids, vec![1, 2, 3, 10, 11]);
        assert_eq!(resolved.titles[&11], "Sun");
        assert_eq!(resolved.related.len(), 2);
        assert_eq!(
            resolved.pagelinks_sha256.as_deref(),
            Some(&*pinned["pagelinks"])
        );
        assert!(resolved.manifest().contains("11\tSun\n"));

        // A pagelinks file that is not the pinned one is refused.
        let mut wrong = topic.clone();
        wrong.tables.insert("pagelinks".into(), "ab".repeat(32));
        assert!(matches!(
            resolve(&wrong),
            Err(TopicResolveError::Changed("pagelinks", _))
        ));
        // Skipping template links: templatelinks is pinned and checked too.
        let mut skipping = topic.clone();
        skipping.related = Some(RelatedLinks {
            min_links: 1,
            max_pages: 10,
            max_wiki_links: None,
            skip_template_links: true,
        });
        skipping
            .tables
            .insert("templatelinks".into(), digest(&templatelinks(&dir)));
        let resolved = resolve(&skipping).unwrap();
        assert_eq!(resolved.page_ids, vec![1, 2, 3, 10, 11]);
        assert_eq!(resolved.template_links_left_out, 5);
        assert_eq!(
            resolved.templatelinks_sha256.as_deref(),
            Some(&*skipping.tables["templatelinks"])
        );
        let mut wrong = skipping.clone();
        wrong.tables.insert("templatelinks".into(), "cd".repeat(32));
        assert!(matches!(
            resolve(&wrong),
            Err(TopicResolveError::Changed("templatelinks", _))
        ));
        // Without the rule, pagelinks is not read at all.
        let mut plain = topic.clone();
        plain.related = None;
        plain.tables.remove("pagelinks");
        let plain = resolve(&plain).unwrap();
        assert_eq!(plain.page_ids, vec![1, 2, 3]);
        assert_eq!(plain.pagelinks_sha256, None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
