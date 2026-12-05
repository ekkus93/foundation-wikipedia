//! PACK-002: resolve a topic (category roots, depth, page limit) against the
//! category graph of a public Wikimedia dump, with no paid Enterprise access.
//!
//! Five tables of one dump generation are read (`page`, `linktarget`,
//! `categorylinks`, `redirect`, `page_props`). Only the categories the topic
//! can reach are kept: `categorylinks` is read once per depth level, so
//! memory follows the topic, not the wiki. Hidden categories (the
//! `hiddencat` page property, used for maintenance and tracking) are
//! administrative and never expanded. Articles that are redirects resolve to
//! their target, and disambiguation pages are flagged. The traversal itself,
//! its limits and its warnings are [`resolve_with_redirects`], shared with
//! every other source, so the same tables and rules always give the same
//! page IDs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::dump_sql::{read_gz_table, SqlDumpError, SqlTable, SqlValue};
use crate::selection::{resolve_with_redirects, Category, ResolveError, Rules};

const NS_ARTICLE: i64 = 0;
const NS_CATEGORY: i64 = 14;
/// Most category memberships kept while collecting the reachable graph.
const MAX_MEMBERSHIPS: usize = 2_000_000;
/// Most categories kept while collecting the reachable graph.
const MAX_CATEGORIES: usize = 100_000;

pub const PAGE: SqlTable = SqlTable {
    name: "page",
    columns: &[
        "page_id",
        "page_namespace",
        "page_title",
        "page_is_redirect",
        "page_is_new",
        "page_random",
        "page_touched",
        "page_links_updated",
        "page_latest",
        "page_len",
        "page_content_model",
        "page_lang",
    ],
};
pub const LINKTARGET: SqlTable = SqlTable {
    name: "linktarget",
    columns: &["lt_id", "lt_namespace", "lt_title"],
};
pub const CATEGORYLINKS: SqlTable = SqlTable {
    name: "categorylinks",
    columns: &[
        "cl_from",
        "cl_sortkey",
        "cl_timestamp",
        "cl_sortkey_prefix",
        "cl_type",
        "cl_collation_id",
        "cl_target_id",
    ],
};
pub const REDIRECT: SqlTable = SqlTable {
    name: "redirect",
    columns: &[
        "rd_from",
        "rd_namespace",
        "rd_title",
        "rd_interwiki",
        "rd_fragment",
    ],
};
pub const PAGE_PROPS: SqlTable = SqlTable {
    name: "page_props",
    columns: &["pp_page", "pp_propname", "pp_value", "pp_sortkey"],
};

/// The table names, in the order [`DumpCategoryTables`] lists them.
pub const TABLE_NAMES: [&str; 5] = [
    "page",
    "linktarget",
    "categorylinks",
    "redirect",
    "page_props",
];

/// The five `.sql.gz` files of one dump generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpCategoryTables {
    pub page: PathBuf,
    pub linktarget: PathBuf,
    pub categorylinks: PathBuf,
    pub redirect: PathBuf,
    pub page_props: PathBuf,
}

impl DumpCategoryTables {
    /// The dump's own file names, `<project>-<YYYYMMDD>-<table>.sql.gz`.
    pub fn file_name(project: &str, date: &str, table: &str) -> String {
        format!("{project}-{date}-{table}.sql.gz")
    }

    /// The `pagelinks` table beside them, for a related-articles rule.
    pub fn pagelinks_in(dir: &Path, project: &str, date: &str) -> PathBuf {
        dir.join(Self::file_name(project, date, "pagelinks"))
    }

    /// The `templatelinks` table, for a rule that skips template links.
    pub fn templatelinks_in(dir: &Path, project: &str, date: &str) -> PathBuf {
        dir.join(Self::file_name(project, date, "templatelinks"))
    }

    /// The tables in `dir` under the dump's own file names.
    pub fn in_dir(dir: &Path, project: &str, date: &str) -> Self {
        let path = |table| dir.join(Self::file_name(project, date, table));
        Self {
            page: path("page"),
            linktarget: path("linktarget"),
            categorylinks: path("categorylinks"),
            redirect: path("redirect"),
            page_props: path("page_props"),
        }
    }
}

#[derive(Debug)]
pub enum DumpTopicError {
    Open(PathBuf, std::io::Error),
    Sql(&'static str, SqlDumpError),
    /// A root category neither exists nor has members.
    MissingRoot(String),
    /// A title used by the topic is not UTF-8.
    BadTitle(u64),
    /// The topic reaches more of the graph than one build can hold.
    TooLarge(&'static str),
    Resolve(ResolveError),
    /// The tables changed between two reads of the same file.
    ChangedDuringRead(&'static str),
    /// A request the resolver refuses before reading (what is wrong).
    Invalid(&'static str),
}

impl fmt::Display for DumpTopicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Sql(table, error) => write!(f, "{table} table: {error}"),
            Self::MissingRoot(root) => {
                write!(f, "{root} does not exist in this dump and has no members")
            }
            Self::BadTitle(id) => write!(f, "page {id} has a title that is not UTF-8"),
            Self::TooLarge(what) => write!(f, "the topic reaches too many {what}"),
            Self::Invalid(what) => write!(f, "invalid {what}"),
            Self::Resolve(error) => f.write_str(match error {
                ResolveError::TooManyPages => {
                    "the categories select more articles than the page limit allows; \
                     follow fewer subcategory levels, choose narrower categories or leave some out"
                }
                ResolveError::TooManyCategories => {
                    "the categories reach too many subcategories; follow fewer levels"
                }
                ResolveError::TooManyCandidates => {
                    "the categories list too many pages to consider; follow fewer levels"
                }
                ResolveError::BadLimit => "the depth or page limit is out of range",
                ResolveError::Missing(_) => "a category the topic reaches is missing from the dump",
                ResolveError::InvalidCategory(_) => "a category name in the dump is not valid",
                ResolveError::InvalidPage | ResolveError::InvalidSnapshot => {
                    "a page ID in the definition or the dump is not valid"
                }
                ResolveError::RedirectCycle(_)
                | ResolveError::RedirectTooDeep
                | ResolveError::TooManyRedirects => "the dump's redirects could not be followed",
            }),
            Self::ChangedDuringRead(table) => {
                write!(f, "the {table} table changed while it was being read")
            }
        }
    }
}

impl std::error::Error for DumpTopicError {}

/// One category the topic reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReachedCategory {
    /// `Category:Title`, with spaces.
    pub name: String,
    /// Steps from the nearest root (0 for a root).
    pub depth: usize,
    /// Article members (namespace 0, redirects included).
    pub articles: usize,
    pub subcategories: usize,
    /// Hidden (maintenance/tracking) categories are never expanded.
    pub hidden: bool,
    /// Left out by the definition: not expanded, its articles not taken.
    pub left_out: bool,
    /// PUI-003: why this category may be off the topic, if it looks so.
    pub possible_leak: Option<&'static str>,
}

/// Words in a category name that usually mean people, media, places or
/// organisations connected with a subject rather than the subject itself.
const LEAK_WORDS: [&str; 24] = [
    "people",
    "births",
    "deaths",
    "winners",
    "recipients",
    "players",
    "companies",
    "organizations",
    "organisations",
    "television",
    "films",
    "albums",
    "songs",
    "video games",
    "books",
    "magazines",
    "museums",
    "by country",
    "by nationality",
    "in fiction",
    "lists",
    "templates",
    "navigational boxes",
    "stubs",
];

/// PUI-003: a heuristic for categories that drift off a topic. It never
/// changes the selection; it only points the reviewer at likely leaks.
pub fn possible_leak(name: &str, depth: usize) -> Option<&'static str> {
    if depth == 0 {
        return None;
    }
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower
        .trim_start_matches("category:")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    // Physicists, Mathematicians, Computer scientists: biographies.
    if words
        .iter()
        .any(|w| w.len() > 5 && (w.ends_with("ists") || w.ends_with("ians")))
    {
        return Some("about people (biographies) rather than the subject");
    }
    if LEAK_WORDS.iter().any(|word| {
        lower
            .split(|c: char| !c.is_alphanumeric())
            .collect::<Vec<_>>()
            .windows(word.split(' ').count())
            .any(|w| w.join(" ") == *word)
    }) {
        return Some("about people, media, places or organisations rather than the subject");
    }
    if depth >= 2 {
        return Some("two or more levels below a chosen category");
    }
    None
}

/// The resolved topic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpTopic {
    /// The roots as `Category:Title` names, in the order given.
    pub roots: Vec<String>,
    /// Selected article page IDs, ascending.
    pub page_ids: Vec<u64>,
    /// Title (with spaces) of every selected page.
    pub titles: BTreeMap<u64, String>,
    /// Deterministic, bounded warnings from the resolver.
    pub warnings: Vec<String>,
    /// Every category read, by name.
    pub categories: Vec<ReachedCategory>,
    /// Selected disambiguation pages.
    pub disambiguations: Vec<u64>,
    /// Member redirects that resolved to an article.
    pub redirects_resolved: usize,
    /// Member redirects dropped because their target is missing, outside
    /// the article namespace or itself a redirect.
    pub redirects_dropped: Vec<String>,
    /// SHA-256 of each table read, in [`TABLE_NAMES`] order.
    pub table_sha256: [String; 5],
    /// Articles added by a related-articles rule, most linked first
    /// (already in `page_ids` and `titles`).
    pub related: Vec<crate::dump_related::RelatedPage>,
    /// SHA-256 of the `pagelinks` table, when a related rule read it.
    pub pagelinks_sha256: Option<String>,
    /// Links from the selected articles left out because a template they
    /// transclude links to the same target (`skip_template_links`).
    pub template_links_left_out: usize,
    /// SHA-256 of the `templatelinks` table, when a related rule read it.
    pub templatelinks_sha256: Option<String>,
}

impl DumpTopic {
    /// The page-ID manifest: one `page_id<TAB>title` line per page.
    pub fn manifest(&self) -> String {
        let mut text = String::new();
        for id in &self.page_ids {
            text.push_str(&format!("{id}\t{}\n", self.titles[id]));
        }
        text
    }

    /// SHA-256 of [`Self::manifest`].
    pub fn manifest_sha256(&self) -> String {
        format!("{:x}", Sha256::digest(self.manifest().as_bytes()))
    }

    /// Add the articles a related rule found to the selection.
    pub fn add_related(&mut self, related: crate::dump_related::RelatedPages) {
        for page in &related.pages {
            self.titles.insert(page.page_id, page.title.clone());
            self.page_ids.push(page.page_id);
        }
        self.page_ids.sort_unstable();
        self.page_ids.dedup();
        self.related = related.pages;
        self.pagelinks_sha256 = Some(related.pagelinks_sha256);
        self.template_links_left_out = related.template_links_left_out;
        self.templatelinks_sha256 = related.templatelinks_sha256;
    }

    /// Run `rule` against this topic's articles (see
    /// [`crate::dump_related::related_by_links`]) and add what it finds.
    /// The `pagelinks` file sits beside the other tables under the dump's
    /// own name.
    pub fn with_related(
        mut self,
        tables: &DumpCategoryTables,
        pagelinks: &Path,
        templatelinks: &Path,
        excluded: &[u64],
        rule: &crate::dump_related::RelatedLinks,
        progress: &mut dyn FnMut(TopicProgress),
    ) -> Result<Self, DumpTopicError> {
        let selected: BTreeSet<u64> = self.page_ids.iter().copied().collect();
        let excluded: BTreeSet<u64> = excluded.iter().copied().collect();
        let related = crate::dump_related::related_by_links(
            tables,
            pagelinks,
            templatelinks,
            &self.table_sha256,
            &selected,
            &excluded,
            rule,
            progress,
        )?;
        self.add_related(related);
        Ok(self)
    }
}

/// What a resolve is doing, for progress display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopicProgress {
    Reading { table: &'static str, pass: usize },
}

/// The database key of a category or article title: underscores for spaces
/// and a capital first letter. `Category:` is removed when `category`.
pub fn title_key(title: &str, category: bool) -> String {
    let mut title = title.trim();
    if category {
        title = title.strip_prefix("Category:").unwrap_or(title).trim();
    }
    let title = title.replace(' ', "_");
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn category_name(key: &[u8]) -> Option<String> {
    std::str::from_utf8(key)
        .ok()
        .map(|title| format!("Category:{}", title.replace('_', " ")))
}

pub(crate) fn field<T>(value: Option<T>, what: &str) -> Result<T, SqlDumpError> {
    value.ok_or_else(|| SqlDumpError::Row(format!("bad {what} value")))
}

pub(crate) fn read(
    path: &Path,
    table: &'static SqlTable,
    pass: usize,
    progress: &mut dyn FnMut(TopicProgress),
    digests: &mut BTreeMap<&'static str, String>,
    row: impl FnMut(&[SqlValue]) -> Result<(), SqlDumpError>,
) -> Result<(), DumpTopicError> {
    progress(TopicProgress::Reading {
        table: table.name,
        pass,
    });
    let file = File::open(path).map_err(|e| DumpTopicError::Open(path.to_owned(), e))?;
    let summary =
        read_gz_table(file, table, row).map_err(|e| DumpTopicError::Sql(table.name, e))?;
    match digests.get(table.name) {
        Some(earlier) if *earlier != summary.sha256 => {
            Err(DumpTopicError::ChangedDuringRead(table.name))
        }
        _ => {
            digests.insert(table.name, summary.sha256);
            Ok(())
        }
    }
}

/// Resolve `rules` (category roots as `Category:Title` or `Title`, page IDs to
/// include or exclude, depth and page limits) against the dump tables.
pub fn resolve_dump_topic(
    tables: &DumpCategoryTables,
    rules: &Rules,
    progress: &mut dyn FnMut(TopicProgress),
) -> Result<DumpTopic, DumpTopicError> {
    resolve_dump_topic_leaving_out(tables, rules, &[], progress)
}

/// [`resolve_dump_topic`], leaving out the named categories (`Category:Title`
/// or `Title`): they are listed as reached but never expanded, and their
/// articles are not taken (unless another category also lists them).
pub fn resolve_dump_topic_leaving_out(
    tables: &DumpCategoryTables,
    rules: &Rules,
    left_out: &[String],
    progress: &mut dyn FnMut(TopicProgress),
) -> Result<DumpTopic, DumpTopicError> {
    let left_out: HashSet<Vec<u8>> = left_out
        .iter()
        .map(|name| title_key(name, true).into_bytes())
        .collect();
    let mut digests = BTreeMap::new();

    // Pass 1, page: which IDs are articles (and redirects), and the title of
    // every category page.
    let mut articles: HashSet<u32> = HashSet::new();
    let mut redirect_pages: HashSet<u32> = HashSet::new();
    let mut category_pages: HashMap<u32, Box<[u8]>> = HashMap::new();
    let mut category_page_ids: HashMap<Box<[u8]>, u32> = HashMap::new();
    read(&tables.page, &PAGE, 1, progress, &mut digests, |row| {
        let id = field(
            row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
            "page_id",
        )?;
        let namespace = field(row[1].as_i64(), "page_namespace")?;
        let redirect = field(row[3].as_i64(), "page_is_redirect")? != 0;
        if namespace == NS_ARTICLE {
            articles.insert(id);
            if redirect {
                redirect_pages.insert(id);
            }
        } else if namespace == NS_CATEGORY && !redirect {
            let title: Box<[u8]> = field(row[2].as_bytes(), "page_title")?.into();
            category_page_ids.insert(title.clone(), id);
            category_pages.insert(id, title);
        }
        Ok(())
    })?;

    // Pass 2, linktarget: the target ID of each category title.
    let mut targets: HashMap<Box<[u8]>, u64> = HashMap::new();
    read(
        &tables.linktarget,
        &LINKTARGET,
        1,
        progress,
        &mut digests,
        |row| {
            if field(row[1].as_i64(), "lt_namespace")? == NS_CATEGORY {
                targets.insert(
                    field(row[2].as_bytes(), "lt_title")?.into(),
                    field(row[0].as_u64(), "lt_id")?,
                );
            }
            Ok(())
        },
    )?;

    // Pass 3, page_props: hidden categories and disambiguation articles.
    let mut hidden: HashSet<u32> = HashSet::new();
    let mut disambiguation: HashSet<u32> = HashSet::new();
    read(
        &tables.page_props,
        &PAGE_PROPS,
        1,
        progress,
        &mut digests,
        |row| {
            let Some(id) = row[0].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                return Err(SqlDumpError::Row("bad pp_page value".into()));
            };
            match field(row[1].as_bytes(), "pp_propname")? {
                b"hiddencat" if category_pages.contains_key(&id) => {
                    hidden.insert(id);
                }
                b"disambiguation" if articles.contains(&id) => {
                    disambiguation.insert(id);
                }
                _ => {}
            }
            Ok(())
        },
    )?;

    // Category keys known to the dump: a page, a link target, or both.
    let known = |key: &[u8]| category_page_ids.contains_key(key) || targets.contains_key(key);
    let is_hidden = |key: &[u8]| {
        category_page_ids
            .get(key)
            .is_some_and(|id| hidden.contains(id))
    };

    // Passes 4.., categorylinks: one per depth level, members of the frontier.
    let mut graph: BTreeMap<String, Category> = BTreeMap::new();
    let mut reached: BTreeMap<String, ReachedCategory> = BTreeMap::new();
    let mut frontier: BTreeMap<Vec<u8>, String> = BTreeMap::new();
    let mut roots = Vec::new();
    for root in &rules.roots {
        let key = title_key(root, true);
        if key.is_empty() || !known(key.as_bytes()) {
            return Err(DumpTopicError::MissingRoot(root.clone()));
        }
        let name = category_name(key.as_bytes()).expect("a str key is UTF-8");
        roots.push(name.clone());
        frontier.insert(key.into_bytes(), name);
    }
    let mut memberships = 0usize;
    let mut depth = 0usize;
    while !frontier.is_empty() {
        for (key, name) in &frontier {
            let hidden = is_hidden(key);
            let leave = left_out.contains(key);
            graph.insert(
                name.clone(),
                Category {
                    administrative: hidden || leave,
                    ..Category::default()
                },
            );
            reached.insert(
                name.clone(),
                ReachedCategory {
                    name: name.clone(),
                    depth,
                    articles: 0,
                    subcategories: 0,
                    hidden,
                    left_out: leave,
                    possible_leak: possible_leak(name, depth),
                },
            );
        }
        if graph.len() > MAX_CATEGORIES {
            return Err(DumpTopicError::TooLarge("categories"));
        }
        // Hidden categories are not expanded, so their members are not read.
        let wanted: HashMap<u64, &String> = frontier
            .iter()
            .filter(|(key, _)| !is_hidden(key) && !left_out.contains(key.as_slice()))
            .filter_map(|(key, name)| targets.get(key.as_slice()).map(|id| (*id, name)))
            .collect();
        let mut next: BTreeMap<Vec<u8>, String> = BTreeMap::new();
        let mut bad_title = None;
        if !wanted.is_empty() {
            read(
                &tables.categorylinks,
                &CATEGORYLINKS,
                depth + 1,
                progress,
                &mut digests,
                |row| {
                    let target = field(row[6].as_u64(), "cl_target_id")?;
                    let Some(name) = wanted.get(&target) else {
                        return Ok(());
                    };
                    let from = field(
                        row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                        "cl_from",
                    )?;
                    let node = graph
                        .get_mut(*name)
                        .expect("frontier nodes are in the graph");
                    let summary = reached.get_mut(*name).expect("frontier nodes are reached");
                    match field(row[4].as_bytes(), "cl_type")? {
                        b"page" if articles.contains(&from) => {
                            node.articles.push(u64::from(from));
                            summary.articles += 1;
                        }
                        b"subcat" => {
                            let Some(key) = category_pages.get(&from) else {
                                return Ok(());
                            };
                            let Some(child) = category_name(key) else {
                                bad_title = Some(u64::from(from));
                                return Ok(());
                            };
                            node.children.push(child.clone());
                            summary.subcategories += 1;
                            if depth < rules.depth_limit
                                && !reached.contains_key(&child)
                                && !frontier.contains_key(key.as_ref())
                            {
                                next.insert(key.to_vec(), child);
                            }
                        }
                        _ => return Ok(()),
                    }
                    memberships += 1;
                    if memberships > MAX_MEMBERSHIPS {
                        return Err(SqlDumpError::Row("too many category memberships".into()));
                    }
                    Ok(())
                },
            )
            .map_err(|error| match error {
                DumpTopicError::Sql(_, SqlDumpError::Row(why)) if why.starts_with("too many") => {
                    DumpTopicError::TooLarge("category memberships")
                }
                other => other,
            })?;
        }
        if let Some(id) = bad_title {
            return Err(DumpTopicError::BadTitle(id));
        }
        frontier = next;
        depth += 1;
    }
    for node in graph.values_mut() {
        node.articles.sort_unstable();
        node.articles.dedup();
        node.children.sort();
        node.children.dedup();
    }

    // Member redirects: find their targets (redirect), then the targets'
    // page IDs and every candidate's title (page, second pass).
    let mut candidates: BTreeSet<u64> = graph
        .values()
        .flat_map(|node| node.articles.iter().copied())
        .chain(rules.include.iter().copied())
        .collect();
    let member_redirects: HashSet<u32> = candidates
        .iter()
        .filter_map(|id| u32::try_from(*id).ok())
        .filter(|id| redirect_pages.contains(id))
        .collect();
    let mut redirect_targets: HashMap<u32, Vec<u8>> = HashMap::new();
    read(
        &tables.redirect,
        &REDIRECT,
        1,
        progress,
        &mut digests,
        |row| {
            let from = field(
                row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
                "rd_from",
            )?;
            if member_redirects.contains(&from)
                && row[1].as_i64() == Some(NS_ARTICLE)
                && (row[3] == SqlValue::Null || row[3].as_bytes() == Some(b""))
            {
                redirect_targets.insert(from, field(row[2].as_bytes(), "rd_title")?.to_vec());
            }
            Ok(())
        },
    )?;
    let wanted_titles: HashSet<&[u8]> = redirect_targets.values().map(Vec::as_slice).collect();
    let mut target_ids: HashMap<Vec<u8>, (u32, bool)> = HashMap::new();
    let mut titles: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    read(&tables.page, &PAGE, 2, progress, &mut digests, |row| {
        if row[1].as_i64() != Some(NS_ARTICLE) {
            return Ok(());
        }
        let id = field(
            row[0].as_u64().and_then(|v| u32::try_from(v).ok()),
            "page_id",
        )?;
        let title = field(row[2].as_bytes(), "page_title")?;
        if candidates.contains(&u64::from(id)) {
            titles.insert(u64::from(id), title.to_vec());
        }
        if wanted_titles.contains(title) {
            let redirect = field(row[3].as_i64(), "page_is_redirect")? != 0;
            target_ids.insert(title.to_vec(), (id, redirect));
        }
        Ok(())
    })?;

    let mut redirects: BTreeMap<u64, u64> = BTreeMap::new();
    let mut dropped = BTreeSet::new();
    let mut sorted_redirects: Vec<u32> = member_redirects.into_iter().collect();
    sorted_redirects.sort_unstable();
    for from in sorted_redirects {
        match redirect_targets
            .get(&from)
            .and_then(|title| target_ids.get(title))
        {
            Some((to, false)) => {
                redirects.insert(u64::from(from), u64::from(*to));
                candidates.insert(u64::from(*to));
            }
            _ => {
                dropped.insert(u64::from(from));
            }
        }
    }
    // Targets were not candidates during the second page pass when they are
    // only reached through a redirect; take their titles from the lookup.
    for (title, (id, _)) in &target_ids {
        titles
            .entry(u64::from(*id))
            .or_insert_with(|| title.clone());
    }
    // A dropped redirect is removed from every category rather than being
    // packed as an article.
    let redirects_dropped = dropped
        .iter()
        .map(|id| {
            let title = titles
                .get(id)
                .map(|t| String::from_utf8_lossy(t).replace('_', " "));
            format!("{} ({id})", title.unwrap_or_default())
        })
        .collect();
    for node in graph.values_mut() {
        node.articles.retain(|id| !dropped.contains(id));
    }
    let mut rules = rules.clone();
    rules.roots = roots.clone();
    rules.include.retain(|id| !dropped.contains(id));
    let disambiguations: BTreeSet<u64> = candidates
        .iter()
        .copied()
        .filter(|id| u32::try_from(*id).is_ok_and(|id| disambiguation.contains(&id)))
        .collect();
    let mut resolution = resolve_with_redirects(&graph, &rules, &redirects, &disambiguations)
        .map_err(DumpTopicError::Resolve)?;
    // The resolver calls a left-out category administrative; say what it is.
    for warning in &mut resolution.warnings {
        if let Some(name) = warning.strip_prefix("Skipped administrative category: ") {
            if reached.get(name).is_some_and(|c| c.left_out) {
                *warning = format!("Left out category: {name}");
            }
        }
    }

    let mut selected_titles = BTreeMap::new();
    for id in &resolution.page_ids {
        let title = titles
            .get(id)
            .ok_or(DumpTopicError::Resolve(ResolveError::InvalidPage))?;
        let title = std::str::from_utf8(title).map_err(|_| DumpTopicError::BadTitle(*id))?;
        selected_titles.insert(*id, title.replace('_', " "));
    }
    let digest = |name: &str| digests.get(name).cloned().unwrap_or_default();
    Ok(DumpTopic {
        roots,
        disambiguations: resolution
            .page_ids
            .iter()
            .copied()
            .filter(|id| disambiguations.contains(id))
            .collect(),
        page_ids: resolution.page_ids,
        titles: selected_titles,
        warnings: resolution.warnings,
        categories: reached.into_values().collect(),
        redirects_resolved: redirects.len(),
        redirects_dropped,
        table_sha256: TABLE_NAMES.map(digest),
        related: Vec::new(),
        pagelinks_sha256: None,
        template_links_left_out: 0,
        templatelinks_sha256: None,
    })
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use std::io::Write;

    pub(crate) fn gz(path: &Path, table: &SqlTable, rows: &[String]) {
        let mut sql = String::from("-- MySQL dump\n");
        sql.push_str(&format!("DROP TABLE IF EXISTS `{}`;\n", table.name));
        sql.push_str(&format!("CREATE TABLE `{}` (\n", table.name));
        for column in table.columns {
            sql.push_str(&format!("  `{column}` int NOT NULL,\n"));
        }
        sql.push_str(&format!(
            "  PRIMARY KEY (`{}`)\n) ENGINE=InnoDB;\n",
            table.columns[0]
        ));
        if !rows.is_empty() {
            sql.push_str(&format!("INSERT INTO `{}` VALUES\n", table.name));
            sql.push_str(&rows.join(",\n"));
            sql.push_str(";\n");
        }
        sql.push_str("UNLOCK TABLES;\n");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(sql.as_bytes()).unwrap();
        std::fs::write(path, encoder.finish().unwrap()).unwrap();
    }

    pub(crate) fn page(id: u32, ns: i64, title: &str, redirect: bool) -> String {
        format!(
            "({id},{ns},'{title}',{},0,0.5,'20261101000000',NULL,{id}0,100,'wikitext',NULL)",
            u8::from(redirect)
        )
    }

    pub(crate) fn link(from: u32, kind: &str, target: u64) -> String {
        format!("({from},'KEY','2026-01-01 00:00:00','','{kind}',1,{target})")
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{gz, link, page};
    use super::*;

    /// A small wiki:
    /// Physics (lt 1) ← Mechanics (cat page 100, lt 2) ← Physics (cycle)
    ///   Physics members: Force (1), Gravity redirect (2 → Gravitation 3),
    ///   Energy (disambiguation, 4), Template:X (ns 10, 5), Broken redirect (6)
    ///   Mechanics members: Lever (7), Force (1)
    ///   Physics subcats: Mechanics, Physics stubs (hidden, 102, lt 3)
    ///   Physics stubs members: Stubby (8)
    /// Chemistry (lt 4, no category page) member: Atom (9)
    fn fixture(dir: &Path) -> DumpCategoryTables {
        let tables = DumpCategoryTables::in_dir(dir, "testwiki", "20261101");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(1, 0, "Force", false),
                page(2, 0, "Gravity", true),
                page(3, 0, "Gravitation", false),
                page(4, 0, "Energy", false),
                page(5, 10, "X", false),
                page(6, 0, "Broken", true),
                page(7, 0, "Lever", false),
                page(8, 0, "Stubby", false),
                page(9, 0, "Atom", false),
                page(100, 14, "Mechanics", false),
                page(101, 14, "Physics", false),
                page(102, 14, "Physics_stubs", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &[
                "(1,14,'Physics')".into(),
                "(2,14,'Mechanics')".into(),
                "(3,14,'Physics_stubs')".into(),
                "(4,14,'Chemistry')".into(),
                "(5,0,'Physics')".into(),
            ],
        );
        gz(
            &tables.categorylinks,
            &CATEGORYLINKS,
            &[
                link(1, "page", 1),
                link(2, "page", 1),
                link(4, "page", 1),
                link(5, "page", 1),
                link(6, "page", 1),
                link(7, "page", 2),
                link(1, "page", 2),
                link(100, "subcat", 1),
                link(102, "subcat", 1),
                link(101, "subcat", 2),
                link(8, "page", 3),
                link(9, "page", 4),
                link(3, "file", 1),
            ],
        );
        gz(
            &tables.redirect,
            &REDIRECT,
            &[
                "(2,0,'Gravitation','','')".into(),
                "(6,0,'Nowhere','','')".into(),
            ],
        );
        gz(
            &tables.page_props,
            &PAGE_PROPS,
            &[
                "(4,'disambiguation','',NULL)".into(),
                "(102,'hiddencat','',NULL)".into(),
                "(1,'wikibase_item','Q11402',NULL)".into(),
            ],
        );
        tables
    }

    fn rules(roots: &[&str], depth: usize) -> Rules {
        Rules {
            roots: roots.iter().map(|r| (*r).to_owned()).collect(),
            include: Vec::new(),
            exclude: Vec::new(),
            depth_limit: depth,
            page_limit: 1000,
        }
    }

    fn resolve(tables: &DumpCategoryTables, rules: &Rules) -> Result<DumpTopic, DumpTopicError> {
        resolve_dump_topic(tables, rules, &mut |_| {})
    }

    #[test]
    fn a_topic_resolves_through_subcategories_redirects_and_cycles() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let topic = resolve(&tables, &rules(&["Category:Physics"], 2)).unwrap();
        // Force, Gravitation (via the redirect), Energy, Lever; not the
        // template, the broken redirect or the hidden category's member.
        assert_eq!(topic.page_ids, [1, 3, 4, 7]);
        assert_eq!(topic.titles[&3], "Gravitation");
        assert_eq!(topic.disambiguations, [4]);
        assert_eq!(topic.redirects_resolved, 1);
        assert_eq!(topic.redirects_dropped, ["Broken (6)"]);
        assert!(topic
            .warnings
            .contains(&"Skipped administrative category: Category:Physics stubs".to_owned()));
        assert!(topic
            .warnings
            .contains(&"Disambiguation article: 4".to_owned()));
        let names: Vec<_> = topic
            .categories
            .iter()
            .map(|c| (c.name.as_str(), c.depth, c.hidden))
            .collect();
        assert_eq!(
            names,
            [
                ("Category:Mechanics", 1, false),
                ("Category:Physics", 0, false),
                ("Category:Physics stubs", 1, true),
            ]
        );
        assert_eq!(
            topic.manifest(),
            "1\tForce\n3\tGravitation\n4\tEnergy\n7\tLever\n"
        );
        assert!(topic.table_sha256.iter().all(|d| d.len() == 64));
    }

    #[test]
    fn the_same_tables_and_rules_give_the_same_manifest_every_time() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let first = resolve(&tables, &rules(&["Physics", "Chemistry"], 3)).unwrap();
        let reordered = resolve(&tables, &rules(&["chemistry", "Category:Physics"], 3)).unwrap();
        assert_eq!(first, {
            let mut same = reordered.clone();
            same.categories.clone_from(&first.categories);
            same.roots.clone_from(&first.roots);
            same
        });
        assert_eq!(first.manifest_sha256(), reordered.manifest_sha256());
        assert_eq!(first.page_ids, [1, 3, 4, 7, 9]);
    }

    #[test]
    fn depth_zero_reads_only_the_roots() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let topic = resolve(&tables, &rules(&["Physics"], 0)).unwrap();
        assert_eq!(topic.page_ids, [1, 3, 4]);
        assert!(topic
            .warnings
            .contains(&"Depth limit reached: Category:Physics".to_owned()));
        assert_eq!(topic.categories.len(), 1);
    }

    #[test]
    fn includes_excludes_and_limits_apply() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let mut with = rules(&["Physics"], 0);
        with.include = vec![9, 2];
        with.exclude = vec![4];
        let topic = resolve(&tables, &with).unwrap();
        assert_eq!(topic.page_ids, [1, 3, 9]);
        assert_eq!(topic.titles[&9], "Atom");
        let mut small = rules(&["Physics"], 2);
        small.page_limit = 2;
        assert!(matches!(
            resolve(&tables, &small),
            Err(DumpTopicError::Resolve(ResolveError::TooManyPages))
        ));
    }

    #[test]
    fn a_missing_root_or_a_changed_table_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        assert!(matches!(
            resolve(&tables, &rules(&["Category:Nothing here"], 1)),
            Err(DumpTopicError::MissingRoot(_))
        ));
        let mut wrong = PAGE;
        wrong.columns = &["page_id", "page_namespace", "page_title"];
        gz(&tables.page, &wrong, &[]);
        assert!(matches!(
            resolve(&tables, &rules(&["Physics"], 1)),
            Err(DumpTopicError::Sql(
                "page",
                SqlDumpError::SchemaMismatch { .. }
            ))
        ));
    }

    #[test]
    fn a_left_out_category_is_not_expanded_and_its_articles_are_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        // Mechanics alone lists Lever (7); Force (1) is also in Physics.
        let topic = resolve_dump_topic_leaving_out(
            &tables,
            &rules(&["Physics"], 2),
            &["mechanics".into()],
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(topic.page_ids, [1, 3, 4]);
        assert!(topic
            .warnings
            .contains(&"Left out category: Category:Mechanics".to_owned()));
        let mechanics = topic
            .categories
            .iter()
            .find(|c| c.name == "Category:Mechanics")
            .unwrap();
        assert!(mechanics.left_out && mechanics.articles == 0);
        // Leaving out nothing is the plain resolve.
        assert_eq!(
            resolve_dump_topic_leaving_out(&tables, &rules(&["Physics"], 2), &[], &mut |_| {})
                .unwrap(),
            resolve(&tables, &rules(&["Physics"], 2)).unwrap()
        );
    }

    #[test]
    fn likely_topic_leaks_are_pointed_out_without_changing_the_selection() {
        assert_eq!(possible_leak("Category:Physics", 0), None);
        assert_eq!(possible_leak("Category:Mechanics", 1), None);
        assert!(possible_leak("Category:Nobel Prize in Physics winners", 1).is_some());
        assert!(possible_leak("Category:Physicists by nationality", 1).is_some());
        assert!(possible_leak("Category:Mathematics television series", 1).is_some());
        assert!(possible_leak("Category:Calendars", 2).is_some());
        assert!(possible_leak("Category:Physicists", 1).is_some());
        assert!(possible_leak("Category:Mathematicians", 1).is_some());
        assert!(possible_leak("Category:Computer scientists", 1).is_some());
        assert_eq!(possible_leak("Category:Lasers", 1), None);
        // Whole words only: "Peoplehood" is not "people".
        assert_eq!(possible_leak("Category:Peoplehood", 1), None);
        let dir = tempfile::tempdir().unwrap();
        let tables = fixture(dir.path());
        let topic = resolve(&tables, &rules(&["Physics"], 2)).unwrap();
        let stubs = topic
            .categories
            .iter()
            .find(|c| c.name == "Category:Physics stubs")
            .unwrap();
        assert!(stubs.possible_leak.is_some());
    }

    #[test]
    fn root_titles_normalise_like_wikipedia() {
        assert_eq!(
            title_key("Category:computer science", true),
            "Computer_science"
        );
        assert_eq!(title_key("  Physics ", true), "Physics");
        assert_eq!(title_key("élan vital", false), "Élan_vital");
    }
}
