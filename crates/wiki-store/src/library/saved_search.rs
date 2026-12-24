//! REM-022.2: the reader's saved articles in a search. One a pack holds is
//! ranked as the pack has it. One no pack holds is ranked among the title
//! matches by the same criteria as they are (`library/title_search.rs`),
//! from its saved row alone: a search reads no saved article.

use std::collections::HashSet;

use wiki_model::ArticleKey;

use super::{Library, LibraryError};
use crate::saved_articles::SavedArticle;
use crate::search_index::{segment_text, SearchHit, TermMatch};

/// What a saved article's record takes beside its text, and then for each
/// body word, in compressed bytes. Fitted to the record frames of 155,145
/// pack articles
/// (`docs/REM_022_2_SAVED_ARTICLE_PLACEMENT_2026-12-24.md`).
const RECORD_OVERHEAD_BYTES: u64 = 1_000;
const RECORD_BYTES_PER_WORD: u64 = 9;

/// Roughly how many words a saved article's body holds. The saved store does
/// not record the count, and reading the article to find it would make every
/// search of a saved title read it.
pub(super) fn saved_body_words(record_bytes: u64) -> u64 {
    record_bytes.saturating_sub(RECORD_OVERHEAD_BYTES) / RECORD_BYTES_PER_WORD
}

/// A query's words as typed, in lower case: what a saved title must contain.
pub(super) fn typed_words(query: &str) -> Vec<String> {
    query
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub(super) fn contains_words(title: &str, words: &[String]) -> bool {
    let title = title.to_lowercase();
    words.iter().all(|word| title.contains(word.as_str()))
}

/// The words of a title, split as the index splits them.
pub(super) fn title_words(title: &str) -> Vec<String> {
    segment_text(title)
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Library {
    /// What both apps list: [`Self::search_bounded`] with every word, or with
    /// any word when no pack has them all, and among it the `saved` articles
    /// whose title contains every word of `query`. One result per page; a
    /// shorter list is the start of a longer one.
    ///
    /// A saved article no pack holds takes the place its title, length and
    /// form give it among the packs' title matches. A page a pack holds is
    /// ranked as the pack has it, so saving it does not move it, unless the
    /// pack's title lacks the query (the page was renamed). A saved article
    /// that neither way is listed comes after everything else, if there is
    /// room: one whose title holds the query only as parts of words, say.
    /// When no pack article has every word, the saved ones that do come
    /// before the articles that have only some.
    pub fn search_with_saved(
        &self,
        query: &str,
        limit: usize,
        saved: &[SavedArticle],
    ) -> Result<Vec<SearchHit>, LibraryError> {
        let words = typed_words(query);
        let mut seen = HashSet::new();
        let saved: Vec<&SavedArticle> = saved
            .iter()
            .filter(|article| contains_words(&article.title, &words))
            .filter(|article| seen.insert(article.key()))
            .collect();
        let (mut hits, from_packs) = self.bounded(query, limit, TermMatch::All, &saved)?;
        let mut listed: HashSet<ArticleKey> = hits.iter().map(|(hit, _)| hit.key.clone()).collect();
        if !from_packs {
            for hit in self.bounded(query, limit, TermMatch::Any, &[])?.0 {
                if hits.len() < limit && listed.insert(hit.0.key.clone()) {
                    hits.push(hit);
                }
            }
        }
        let mut hits: Vec<SearchHit> = hits.into_iter().map(|(hit, _)| hit).collect();
        for article in saved {
            if hits.len() < limit && listed.insert(article.key()) {
                hits.push(SearchHit {
                    key: article.key(),
                    revision_id: article.revision_id,
                    title: article.title.clone(),
                });
            }
        }
        Ok(hits)
    }
}
