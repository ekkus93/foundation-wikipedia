//! REM-022.4: the redirect titles that lead to a set of articles, read from a
//! public dump's `page` and `redirect` tables.
//!
//! Works backwards from the articles, so memory follows the articles and
//! their redirects, never the wiki's eleven million redirects: the articles'
//! titles are found (by page ID, else by title key), then each pass of
//! `redirect` finds what points at them and each pass of `page` names those
//! pages, until a pass finds nothing new. Redirect chains are followed up to
//! the resolver's depth limit; a page is taken once, so a cycle ends. Only
//! redirects from namespace 0 to namespace 0 of the same wiki count.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use wiki_model::wikipedia_title_key;

use crate::dump_categories::{field, read, DumpTopicError, PAGE, REDIRECT};
use crate::dump_sql::SqlValue;
use crate::selection::MAX_REDIRECT_DEPTH;

/// The two tables, each with the SHA-256 its bytes must have.
#[derive(Clone, Debug)]
pub struct RedirectTables {
    pub page: PathBuf,
    pub page_sha256: String,
    pub redirect: PathBuf,
    pub redirect_sha256: String,
}

/// One redirect title and the article it finally leads to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RedirectName {
    /// The title key, with spaces.
    pub name: String,
    pub page_id: u64,
    /// The redirect, or one later in its chain, names a section.
    pub section: bool,
    /// Redirects followed to the article; 1 for a direct one.
    pub hops: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RedirectNames {
    /// Sorted by name, one entry per redirect page.
    pub names: Vec<RedirectName>,
    /// Articles found in the dump by page ID.
    pub matched_by_id: u64,
    /// Articles not in the dump under their page ID, matched by title.
    pub matched_by_title: u64,
    /// `redirect` rows naming a target on another wiki.
    pub interwiki: u64,
    /// Redirects to these articles from pages outside namespace 0.
    pub other_namespace: u64,
    /// `redirect` rows left behind by pages that are no longer redirects.
    pub stale: u64,
}

#[derive(Debug)]
pub enum RedirectNamesError {
    Table(DumpTopicError),
    /// A table's bytes are not the ones expected (file name).
    Digest(String),
    /// A chain longer than the depth limit.
    TooDeep,
}

impl std::fmt::Display for RedirectNamesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Table(error) => write!(f, "{error}"),
            Self::Digest(path) => write!(f, "{path} does not have the expected SHA-256"),
            Self::TooDeep => f.write_str("the dump's redirect chains are too deep"),
        }
    }
}

impl std::error::Error for RedirectNamesError {}

impl From<DumpTopicError> for RedirectNamesError {
    fn from(error: DumpTopicError) -> Self {
        Self::Table(error)
    }
}

fn title_key(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok().map(wikipedia_title_key)
}

struct Reader<'a> {
    tables: &'a RedirectTables,
    progress: &'a mut dyn FnMut(&'static str, usize),
    digests: BTreeMap<&'static str, String>,
    pages: usize,
    redirects: usize,
}

impl Reader<'_> {
    fn pass(
        &mut self,
        page: bool,
        row: impl FnMut(&[SqlValue]) -> Result<(), crate::dump_sql::SqlDumpError>,
    ) -> Result<(), RedirectNamesError> {
        let (table, path, expected, pass) = if page {
            self.pages += 1;
            (
                &PAGE,
                &self.tables.page,
                &self.tables.page_sha256,
                self.pages,
            )
        } else {
            self.redirects += 1;
            (
                &REDIRECT,
                &self.tables.redirect,
                &self.tables.redirect_sha256,
                self.redirects,
            )
        };
        (self.progress)(table.name, pass);
        read(path, table, pass, &mut |_| {}, &mut self.digests, row)?;
        if self.digests.get(table.name) != Some(expected) {
            return Err(RedirectNamesError::Digest(path.display().to_string()));
        }
        Ok(())
    }
}

/// Every redirect title leading to one of `articles` (page ID → title).
/// `progress` hears each table pass as it starts.
pub fn redirect_names(
    tables: &RedirectTables,
    articles: &BTreeMap<u64, String>,
    progress: &mut dyn FnMut(&'static str, usize),
) -> Result<RedirectNames, RedirectNamesError> {
    let mut reader = Reader {
        tables,
        progress,
        digests: BTreeMap::new(),
        pages: 0,
        redirects: 0,
    };
    let mut found = RedirectNames::default();

    // The title each article has in the dump, by page ID.
    let mut frontier: HashMap<String, (u64, bool)> = HashMap::new();
    let mut matched: HashSet<u64> = HashSet::new();
    reader.pass(true, |row| {
        let Some(id) = row[0].as_u64().filter(|id| articles.contains_key(id)) else {
            return Ok(());
        };
        if row[1].as_i64() != Some(0) || row[3].as_i64() != Some(0) {
            return Ok(());
        }
        if let Some(title) = title_key(field(row[2].as_bytes(), "page_title")?) {
            frontier.insert(title, (id, false));
            matched.insert(id);
        }
        Ok(())
    })?;
    found.matched_by_id = matched.len() as u64;
    // The rest by their own title; an ID match wins a shared title.
    for (id, title) in articles {
        if !matched.contains(id) {
            found.matched_by_title += 1;
            frontier
                .entry(wikipedia_title_key(title))
                .or_insert((*id, false));
        }
    }

    let mut seen: HashSet<u64> = HashSet::new();
    let mut hops = 0;
    while !frontier.is_empty() {
        hops += 1;
        // Redirect pages pointing at the frontier.
        let mut from: HashMap<u64, (u64, bool)> = HashMap::new();
        let mut interwiki = 0;
        reader.pass(false, |row| {
            if row[1].as_i64() != Some(0) {
                return Ok(());
            }
            let Some(title) = title_key(field(row[2].as_bytes(), "rd_title")?) else {
                return Ok(());
            };
            let Some(&(page, section)) = frontier.get(&title) else {
                return Ok(());
            };
            if row[3].as_bytes().is_some_and(|wiki| !wiki.is_empty()) {
                interwiki += 1;
                return Ok(());
            }
            let id = field(row[0].as_u64(), "rd_from")?;
            if !seen.contains(&id) {
                let fragment = row[4].as_bytes().is_some_and(|name| !name.is_empty());
                from.insert(id, (page, section || fragment));
            }
            Ok(())
        })?;
        found.interwiki += interwiki;
        if from.is_empty() {
            break;
        }
        if hops > MAX_REDIRECT_DEPTH {
            return Err(RedirectNamesError::TooDeep);
        }
        seen.extend(from.keys().copied());
        // Their titles, which the next pass looks for in turn.
        let mut next: HashMap<String, (u64, bool)> = HashMap::new();
        let mut named: BTreeSet<u64> = BTreeSet::new();
        let (mut other, mut stale) = (0, 0);
        reader.pass(true, |row| {
            let Some(id) = row[0].as_u64() else {
                return Ok(());
            };
            let Some(&(page, section)) = from.get(&id) else {
                return Ok(());
            };
            named.insert(id);
            if row[1].as_i64() != Some(0) {
                other += 1;
            } else if row[3].as_i64() != Some(1) {
                stale += 1;
            } else if let Some(name) = title_key(field(row[2].as_bytes(), "page_title")?) {
                found.names.push(RedirectName {
                    name: name.clone(),
                    page_id: page,
                    section,
                    hops,
                });
                next.insert(name, (page, section));
            }
            Ok(())
        })?;
        found.other_namespace += other;
        // A row whose page is gone is stale too.
        found.stale += stale + (from.len() - named.len()) as u64;
        frontier = next;
    }
    found.names.sort();
    Ok(found)
}
