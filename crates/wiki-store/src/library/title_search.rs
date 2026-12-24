//! REM-022.1/.2: the title matches of a search, ordered so that the article
//! a query names comes first at any library size.
//!
//! bm25 divides by the whole article's length, so ranking the articles whose
//! title holds a word by it put the main article, usually the longest, last,
//! and the result limit cut it off. Titles are ordered here instead:
//!
//! - first the titles that are the query ([`TitleMatch::Exact`],
//!   [`TitleMatch::Redirect`], [`TitleMatch::SameWords`]), each class by
//!   fewest title words, then the longer article;
//! - then every other title match together, by [`weight`]: the article's
//!   length and redirect names, what its title is to the query, and how many
//!   words the title has.
//!
//! Saved articles no pack holds are ranked here too, by the same criteria
//! (see `library/saved_search.rs`).
//!
//! The candidates do not depend on the result limit, so a shorter list is the
//! start of a longer one. From the packs they are the articles a spelling of the query
//! names, and the articles whose title holds every word: all of them up to
//! [`TITLE_CANDIDATES`], beyond that the best by what is known before their
//! rows are read (see [`Library::title_hits`]).

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use wiki_model::{wikipedia_title_key, ArticleKey};

use super::saved_search::{contains_words, saved_body_words, title_words, typed_words};
use super::{lock, Library, LibraryError};
use crate::saved_articles::SavedArticle;
use crate::search_index::{join_phrases, SearchHit, TermMatch};

/// Title matches whose article row is read and ranked, however many there
/// are. A constant, so a search's row reads are bounded and what is ranked
/// does not depend on the result limit.
pub(super) const TITLE_CANDIDATES: usize = 100;

/// Body words past this many add nothing to a title's [`weight`]: the longest
/// articles are lists and broad surveys, and their length says little.
const BODY_WORDS_COUNTED: u64 = 8_191;

/// The weight of "query (…)" against a title that only holds the query.
const DISAMBIGUATED_WEIGHT: f64 = 8.0;

/// The weight of a title beginning with the query.
const PREFIX_WEIGHT: f64 = 2.0;

/// What a title is to a query, best first. Case, underscores and repeated
/// spaces are ignored. A search keeps the first three classes apart, in this
/// order; the others it ranks together, this being one of the things it
/// weighs.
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

/// The title keys a typed query may be stored under, and for each whether it
/// is only the query in capitals. The `titles` index is case-sensitive beyond
/// the first letter, so the usual spellings are each looked up: as typed,
/// lower case, every word capitalised and upper case.
fn title_keys(query: &str) -> Vec<(String, bool)> {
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
    let mut keys: Vec<(String, bool)> = Vec::new();
    for (form, in_capitals) in [
        (&typed, false),
        (&lower, false),
        (&capitalised, false),
        (&typed.to_uppercase(), true),
    ] {
        let key = wikipedia_title_key(form);
        if !key.is_empty() && keys.iter().all(|(found, _)| *found != key) {
            keys.push((key, in_capitals));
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
pub(super) const PAGE_SQL: &str = "SELECT a.revision_id, a.title, a.pack, d.sz
             FROM articles a JOIN packs p ON p.id = a.pack
             JOIN article_fts_docsize d ON d.id = a.fts_rowid
             WHERE a.project = ?1 AND a.page_id = ?2 AND p.state = 'ready' LIMIT 1";

/// The article a search entry stands for, if its pack is ready.
pub(super) const ENTRY_SQL: &str = "SELECT a.project, a.page_id, a.revision_id, a.title, a.pack
             FROM articles a JOIN packs p ON p.id = a.pack
             WHERE a.fts_rowid = ?1 AND p.state = 'ready'";

/// Every entry whose title matches, with its token counts. No bm25: nothing
/// here grows with the matches but what ranking them already read.
pub(super) const TITLE_ENTRIES_SQL: &str = "SELECT article_fts.rowid, d.sz
             FROM article_fts CROSS JOIN article_fts_docsize d ON d.id = article_fts.rowid
             WHERE article_fts MATCH ?1";

pub(super) const TITLE_KEY_SQL: &str =
    "SELECT t.page_id FROM titles t JOIN packs p ON p.id = t.pack
             WHERE t.project = ?1 AND t.normalized = ?2 AND p.state = 'ready'
             ORDER BY p.version DESC, p.digest ASC LIMIT 1";

/// A page's title as a ready pack has it.
pub(super) const HELD_SQL: &str = "SELECT a.title FROM articles a JOIN packs p ON p.id = a.pack
             WHERE a.project = ?1 AND a.page_id = ?2 AND p.state = 'ready' LIMIT 1";

/// How many names (title, aliases, redirects) a pack holds for a page: one
/// range of the covering `titles_by_pack_page` index.
pub(super) const NAMES_SQL: &str = "SELECT count(*) FROM titles WHERE pack = ?1 AND page_id = ?2";

struct Candidate {
    class: TitleMatch,
    title_tokens: u64,
    body_tokens: u64,
    /// `None` for a saved article, which has its title as its only name.
    pack: Option<i64>,
    /// [`weight`], for the classes ranked by it.
    weight: f64,
    hit: SearchHit,
}

/// How prominent a title match below [`TitleMatch::SameWords`] is taken to
/// be: the article's length (up to [`BODY_WORDS_COUNTED`]), times the square
/// root of its number of names, times what its title is to the query, divided
/// by the title's words. A disambiguation is not counted among those words.
/// Chosen by measurement on the full science library
/// (`docs/REM_022_2_TITLE_CANDIDATES_2026-12-24.md`).
fn weight(class: TitleMatch, title_tokens: u64, body_tokens: u64, query_words: usize) -> f64 {
    let (form, words) = match class {
        TitleMatch::Disambiguated => (DISAMBIGUATED_WEIGHT, query_words as u64),
        TitleMatch::Prefix => (PREFIX_WEIGHT, title_tokens),
        _ => (1.0, title_tokens),
    };
    (body_tokens.min(BODY_WORDS_COUNTED) + 1) as f64 * form / words.max(1) as f64
}

/// A title match before its article row is read: `(title words, body words,
/// search entry)`.
type Entry = (u64, u64, i64);

/// Which title matches are worth reading first: those with as many words as
/// the query, which may hold exactly its words, then by [`weight`] without
/// what needs the title or the names. Compared as fractions, so exactly.
fn entry_order(query_words: usize, a: &Entry, b: &Entry) -> std::cmp::Ordering {
    let counted = |body: u64| u128::from(body.min(BODY_WORDS_COUNTED) + 1);
    let longer = |tokens: u64| tokens != query_words as u64;
    longer(a.0)
        .cmp(&longer(b.0))
        .then_with(|| {
            (counted(b.1) * u128::from(a.0.max(1))).cmp(&(counted(a.1) * u128::from(b.0.max(1))))
        })
        .then_with(|| a.cmp(b))
}

impl Library {
    /// At most `limit` articles named by `query` or holding every word of
    /// `phrases` in their title, best first, one per page. `query_words` is
    /// the number of words the query held before any were left out.
    ///
    /// Every title match's length record is read (the full-text index gives
    /// no other order), but at most [`TITLE_CANDIDATES`] article rows: all
    /// matches when there are no more, otherwise those first by
    /// [`entry_order`]. A title beginning with the query holds its words, so
    /// it is among the matches; nothing is chosen by the alphabet.
    ///
    /// Each of `saved` (see `saved_search`) whose title holds every word is
    /// ranked with them, outside that bound, unless a pack holds the page by
    /// a title containing the query: then the pack's copy is what is ranked,
    /// here or in the body search. Also returns whether any pack's article matched.
    pub(super) fn title_hits(
        &self,
        query: &str,
        query_words: usize,
        phrases: &[Vec<String>],
        limit: usize,
        saved: &[&SavedArticle],
    ) -> Result<(Vec<SearchHit>, bool), LibraryError> {
        let conn = lock(&self.conn);
        let mut candidates: Vec<Candidate> = Vec::new();
        let candidate =
            |hit: SearchHit, pack: Option<i64>, title_tokens: u64, body_tokens: u64| -> Candidate {
                let mut class = title_match(query, &hit.title);
                if class > TitleMatch::SameWords && title_tokens == query_words as u64 {
                    class = TitleMatch::SameWords;
                }
                Candidate {
                    class,
                    title_tokens,
                    body_tokens,
                    pack,
                    weight: 0.0,
                    hit,
                }
            };

        // The article each spelling of the query names, by title or redirect.
        let mut projects = conn.prepare(PROJECTS_SQL)?;
        let projects = projects
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut by_key = conn.prepare(TITLE_KEY_SQL)?;
        let mut page_copy = conn.prepare(PAGE_SQL)?;
        for project in &projects {
            for (key, in_capitals) in title_keys(query) {
                let page: Option<i64> = by_key
                    .query_row(params![project, key], |row| row.get(0))
                    .optional()?;
                let Some(page) = page else { continue };
                let row = page_copy
                    .query_row(params![project, page], |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, i64>(2)?,
                            row.get::<_, Vec<u8>>(3)?,
                        ))
                    })
                    .optional()?;
                let Some((revision, title, pack, record)) = row else {
                    continue;
                };
                let (title_tokens, body_tokens) = token_counts(&record);
                let hit = SearchHit {
                    key: ArticleKey {
                        project: project.clone(),
                        page_id: page as u64,
                    },
                    revision_id: revision as u64,
                    title,
                };
                let mut found = candidate(hit, Some(pack), title_tokens, body_tokens);
                // A redirect in capitals the reader did not type is one more
                // thing those letters mean ("CELL", a processor), no more
                // the query than "cell (…)".
                if !in_capitals && found.class != TitleMatch::Exact {
                    found.class = TitleMatch::Redirect;
                } else if in_capitals {
                    found.class = found.class.min(TitleMatch::Disambiguated);
                }
                candidates.push(found);
            }
        }

        let expression = format!("title : ({})", join_phrases(phrases, TermMatch::All));
        let mut entries: Vec<Entry> = Vec::new();
        let mut stmt = conn.prepare(TITLE_ENTRIES_SQL)?;
        let mut rows = stmt.query(params![expression])?;
        while let Some(row) = rows.next()? {
            let (title_tokens, body_tokens) = token_counts(&row.get::<_, Vec<u8>>(1)?);
            entries.push((title_tokens, body_tokens, row.get(0)?));
        }
        entries.sort_unstable_by(|a, b| entry_order(query_words, a, b));
        let mut entry_article = conn.prepare(ENTRY_SQL)?;
        let mut read = 0;
        for (title_tokens, body_tokens, rowid) in entries {
            if read == TITLE_CANDIDATES {
                break;
            }
            let row = entry_article
                .query_row(params![rowid], |row| {
                    let hit = SearchHit {
                        key: ArticleKey {
                            project: row.get(0)?,
                            page_id: row.get::<_, i64>(1)? as u64,
                        },
                        revision_id: row.get::<_, i64>(2)? as u64,
                        title: row.get(3)?,
                    };
                    Ok((hit, row.get(4)?))
                })
                .optional()?;
            // An entry of a pack still installing has no row to show.
            if let Some((hit, pack)) = row {
                candidates.push(candidate(hit, Some(pack), title_tokens, body_tokens));
                read += 1;
            }
        }

        let from_packs = !candidates.is_empty();
        let typed = typed_words(query);
        let mut held = conn.prepare(HELD_SQL)?;
        for article in saved {
            let title = title_words(&article.title);
            if !phrases.iter().flatten().all(|word| title.contains(word)) {
                continue;
            }
            // A page already a candidate needs no read to know a pack has it.
            let is_candidate = candidates.iter().any(|found| {
                found.pack.is_some()
                    && found.hit.key == article.key()
                    && contains_words(&found.hit.title, &typed)
            });
            if is_candidate {
                continue;
            }
            let pack_title: Option<String> = held
                .query_row(params![article.project, article.page_id as i64], |row| {
                    row.get(0)
                })
                .optional()?;
            if pack_title.is_some_and(|title| contains_words(&title, &typed)) {
                continue;
            }
            let hit = SearchHit {
                key: article.key(),
                revision_id: article.revision_id,
                title: article.title.clone(),
            };
            candidates.push(candidate(
                hit,
                None,
                title.len() as u64,
                saved_body_words(article.record_bytes),
            ));
        }

        let mut names = conn.prepare(NAMES_SQL)?;
        for found in &mut candidates {
            if found.class > TitleMatch::SameWords {
                let names: i64 = match found.pack {
                    Some(pack) => names
                        .query_row(params![pack, found.hit.key.page_id as i64], |row| {
                            row.get(0)
                        })?,
                    None => 1,
                };
                found.weight = weight(
                    found.class,
                    found.title_tokens,
                    found.body_tokens,
                    query_words,
                ) * (names.max(1) as f64).sqrt();
            }
        }

        // The classes below `SameWords` are one group, ordered by weight.
        let group = |class: TitleMatch| class.min(TitleMatch::Disambiguated);
        candidates.sort_by(|a, b| {
            group(a.class)
                .cmp(&group(b.class))
                .then(b.weight.total_cmp(&a.weight))
                .then(a.title_tokens.cmp(&b.title_tokens))
                .then(b.body_tokens.cmp(&a.body_tokens))
                .then_with(|| a.hit.title.cmp(&b.hit.title))
                .then_with(|| {
                    (&a.hit.key.project, a.hit.key.page_id)
                        .cmp(&(&b.hit.key.project, b.hit.key.page_id))
                })
        });
        let mut seen = HashSet::new();
        let hits = candidates
            .into_iter()
            .map(|candidate| candidate.hit)
            .filter(|hit| seen.insert((hit.key.project.clone(), hit.key.page_id)))
            .take(limit)
            .collect();
        Ok((hits, from_packs))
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
