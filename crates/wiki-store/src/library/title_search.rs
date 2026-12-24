//! REM-022.1/.2: the title matches of a search, ordered so that the article
//! a query names comes first at any library size.
//!
//! bm25 divides by the whole article's length, so ranking the articles whose
//! title holds a word by it put the main article, usually the longest, last,
//! and the result limit cut it off. Titles are ordered here by what they are
//! to the query ([`TitleMatch`]), then by fewest title words, then by the
//! longer article.

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use wiki_model::{wikipedia_title_key, ArticleKey};

use super::{lock, Library, LibraryError};
use crate::search_index::{join_phrases, SearchHit, TermMatch};

/// Title rows read by one prefix range scan: a constant, however many titles
/// begin with the query.
const PREFIX_SCAN_ROWS: i64 = 400;

/// What a title is to a query, best first. Case, underscores and repeated
/// spaces are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TitleMatch {
    /// The query is the title.
    Exact,
    /// The query is a redirect title leading to the article.
    Redirect,
    /// The title holds the query's words and no other, whatever their
    /// order, accents or punctuation.
    SameWords,
    /// The title is the query followed by a disambiguation in parentheses.
    Disambiguated,
    /// The title begins with the query.
    Prefix,
    /// Any other match.
    Other,
}

fn folded(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words of a folded title or query, in one order.
fn words(text: &str) -> Vec<&str> {
    let mut words: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.sort_unstable();
    words
}

/// What `title` is to `query`, judged from the two strings alone, so never
/// [`TitleMatch::Redirect`]; accents count here, though a search ignores
/// them.
pub fn title_match(query: &str, title: &str) -> TitleMatch {
    let (query, title) = (folded(query), folded(title));
    if query == title {
        return TitleMatch::Exact;
    }
    if words(&query) == words(&title) {
        return TitleMatch::SameWords;
    }
    match title.strip_prefix(&query) {
        Some(rest) if !query.is_empty() && rest.starts_with(" (") => TitleMatch::Disambiguated,
        Some(rest) if !query.is_empty() && rest.starts_with(' ') => TitleMatch::Prefix,
        _ => TitleMatch::Other,
    }
}

/// The title keys a typed query may be stored under. The `titles` index is
/// case-sensitive beyond the first letter, so the usual spellings are each
/// looked up: as typed, lower case, upper case and every word capitalised.
fn title_keys(query: &str) -> Vec<String> {
    let typed = query
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let lower = typed.to_lowercase();
    let capitalised = lower
        .split(' ')
        .map(wikipedia_title_key)
        .collect::<Vec<_>>()
        .join(" ");
    let mut keys = Vec::new();
    for form in [&typed, &lower, &typed.to_uppercase(), &capitalised] {
        let key = wikipedia_title_key(form);
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The token counts `(title, body)` of an `article_fts_docsize` record: one
/// SQLite varint per column.
fn token_counts(record: &[u8]) -> (u64, u64) {
    let mut bytes = record.iter();
    let mut next = || {
        let mut value = 0u64;
        for &byte in bytes.by_ref() {
            value = (value << 7) | u64::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    };
    match (next(), next()) {
        (Some(title), Some(body)) => (title, body),
        _ => (u64::MAX, 0),
    }
}

/// The projects installed: a scan of `packs`, one row per installed pack.
pub(super) const PROJECTS_SQL: &str = "SELECT DISTINCT project FROM packs WHERE state = 'ready'";

/// The winning copy of a page among ready packs.
pub(super) const PAGE_SQL: &str = "SELECT a.revision_id, a.title, a.fts_rowid, d.sz
             FROM articles a JOIN packs p ON p.digest = a.pack
             JOIN article_fts_docsize d ON d.id = a.fts_rowid
             WHERE a.project = ?1 AND a.page_id = ?2 AND p.state = 'ready' LIMIT 1";

/// The article a search entry stands for, if its pack is ready.
pub(super) const ENTRY_SQL: &str = "SELECT a.project, a.page_id, a.revision_id, a.title
             FROM articles a JOIN packs p ON p.digest = a.pack
             WHERE a.fts_rowid = ?1 AND p.state = 'ready'";

/// Every entry whose title matches, with its token counts. No bm25: nothing
/// here grows with the matches but what ranking them already read.
pub(super) const TITLE_ENTRIES_SQL: &str = "SELECT article_fts.rowid, d.sz
             FROM article_fts CROSS JOIN article_fts_docsize d ON d.id = article_fts.rowid
             WHERE article_fts MATCH ?1";

pub(super) const TITLE_KEY_SQL: &str =
    "SELECT t.page_id FROM titles t JOIN packs p ON p.digest = t.pack
             WHERE t.project = ?1 AND t.normalized = ?2 AND p.state = 'ready'
             ORDER BY p.version DESC, t.pack ASC LIMIT 1";

pub(super) const TITLE_RANGE_SQL: &str = "SELECT page_id, normalized FROM titles
             WHERE project = ?1 AND normalized >= ?2 AND normalized < ?3
             ORDER BY normalized LIMIT ?4";

struct Candidate {
    class: TitleMatch,
    title_tokens: u64,
    body_tokens: u64,
    hit: SearchHit,
}

impl Library {
    /// At most `limit` articles named by `query` or holding every word of
    /// `phrases` in their title, best first, one per page. `query_words` is
    /// the number of words the query held before any were left out.
    pub(super) fn title_hits(
        &self,
        query: &str,
        query_words: usize,
        phrases: &[Vec<String>],
        limit: usize,
    ) -> Result<Vec<SearchHit>, LibraryError> {
        let conn = lock(&self.conn);
        let keys = title_keys(query);
        let mut candidates: Vec<Candidate> = Vec::new();
        let classify = |title: &str, title_tokens: u64| {
            let class = title_match(query, title);
            if class > TitleMatch::SameWords && title_tokens == query_words as u64 {
                TitleMatch::SameWords
            } else {
                class
            }
        };

        // Exact and redirect titles, and titles beginning with the query:
        // index searches of `titles`, so no ranking can cut them.
        let mut projects = conn.prepare(PROJECTS_SQL)?;
        let projects = projects
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut by_key = conn.prepare(TITLE_KEY_SQL)?;
        let mut in_range = conn.prepare(TITLE_RANGE_SQL)?;
        let mut page_copy = conn.prepare(PAGE_SQL)?;
        let mut candidate = |project: &str, page: i64| -> Result<Option<Candidate>, LibraryError> {
            let row = page_copy
                .query_row(params![project, page], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(3)?,
                    ))
                })
                .optional()?;
            Ok(row.map(|(revision, title, record)| {
                let (title_tokens, body_tokens) = token_counts(&record);
                Candidate {
                    class: classify(&title, title_tokens),
                    title_tokens,
                    body_tokens,
                    hit: SearchHit {
                        key: ArticleKey {
                            project: project.to_owned(),
                            page_id: page as u64,
                        },
                        revision_id: revision as u64,
                        title,
                    },
                }
            }))
        };
        for project in &projects {
            for key in &keys {
                let page: Option<i64> = by_key
                    .query_row(params![project, key], |row| row.get(0))
                    .optional()?;
                if let Some(page) = page {
                    if let Some(mut found) = candidate(project, page)? {
                        if found.class != TitleMatch::Exact {
                            found.class = TitleMatch::Redirect;
                        }
                        candidates.push(found);
                    }
                }
                // "key " up to "key!", the next character after a space.
                // Byte order puts "key (…)" among the first.
                let rows = in_range.query_map(
                    params![
                        project,
                        format!("{key} "),
                        format!("{key}!"),
                        PREFIX_SCAN_ROWS
                    ],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
                )?;
                let mut taken = 0;
                let mut last = None;
                for row in rows {
                    let (page, name) = row?;
                    // Each pack holding a page lists its title again.
                    if last.replace(page) == Some(page) {
                        continue;
                    }
                    // A redirect beginning with the query is not the
                    // article's title beginning with it.
                    if let Some(found) = candidate(project, page)? {
                        if wikipedia_title_key(&found.hit.title) == name {
                            candidates.push(found);
                            taken += 1;
                            if taken == limit {
                                break;
                            }
                        }
                    }
                }
            }
        }

        // Titles holding every word: fewest title words first, then the
        // longer article (the main one, among equals).
        let expression = format!("title : ({})", join_phrases(phrases, TermMatch::All));
        let mut entries = Vec::new();
        let mut stmt = conn.prepare(TITLE_ENTRIES_SQL)?;
        let mut rows = stmt.query(params![expression])?;
        while let Some(row) = rows.next()? {
            let (title_tokens, body_tokens) = token_counts(&row.get::<_, Vec<u8>>(1)?);
            entries.push((
                title_tokens,
                std::cmp::Reverse(body_tokens),
                row.get::<_, i64>(0)?,
            ));
        }
        entries.sort_unstable();
        let mut entry_article = conn.prepare(ENTRY_SQL)?;
        let mut taken = 0;
        for (title_tokens, std::cmp::Reverse(body_tokens), rowid) in entries {
            if taken == limit {
                break;
            }
            let hit = entry_article
                .query_row(params![rowid], |row| {
                    Ok(SearchHit {
                        key: ArticleKey {
                            project: row.get(0)?,
                            page_id: row.get::<_, i64>(1)? as u64,
                        },
                        revision_id: row.get::<_, i64>(2)? as u64,
                        title: row.get(3)?,
                    })
                })
                .optional()?;
            if let Some(hit) = hit {
                candidates.push(Candidate {
                    class: classify(&hit.title, title_tokens),
                    title_tokens,
                    body_tokens,
                    hit,
                });
                taken += 1;
            }
        }

        candidates.sort_by(|a, b| {
            a.class
                .cmp(&b.class)
                .then(a.title_tokens.cmp(&b.title_tokens))
                .then(b.body_tokens.cmp(&a.body_tokens))
                .then_with(|| a.hit.title.cmp(&b.hit.title))
                .then_with(|| {
                    (&a.hit.key.project, a.hit.key.page_id)
                        .cmp(&(&b.hit.key.project, b.hit.key.page_id))
                })
        });
        let mut seen = HashSet::new();
        Ok(candidates
            .into_iter()
            .map(|candidate| candidate.hit)
            .filter(|hit| seen.insert((hit.key.project.clone(), hit.key.page_id)))
            .take(limit)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_read_one_varint_per_column() {
        assert_eq!(token_counts(&[3, 5]), (3, 5));
        assert_eq!(token_counts(&[2, 0x81, 0x00]), (2, 128));
        assert_eq!(token_counts(&[2, 0x81, 0x80, 0x01]), (2, 16_385));
        assert_eq!(token_counts(&[2]), (u64::MAX, 0));
    }

    #[test]
    fn a_title_is_classed_by_what_it_is_to_the_query() {
        for (title, class) in [
            ("Cell biology", TitleMatch::Exact),
            ("Biology (cell)", TitleMatch::SameWords),
            ("Cell biology (journal)", TitleMatch::Disambiguated),
            ("Cell biology toxicology", TitleMatch::Prefix),
            ("Molecular cell biology", TitleMatch::Other),
        ] {
            assert_eq!(title_match("cell_Biology ", title), class, "{title}");
        }
    }
}
