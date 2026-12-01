//! RAG-001 current-article retrieval for chat context (spec §16).
//!
//! Ranks the blocks of one validated article revision with BM25 over block
//! text plus structural signals (heading match, the reader's current section,
//! and user-selected text), then fills a conservative context-token budget
//! with whole, exact blocks. Evidence is never truncated, because citations
//! must match supplied excerpts exactly (`validate_claimed_citations`).
//!
//! It answers conservatively: a request pinned to another revision gets
//! `RevisionMismatch`, and a query whose only matches are non-content terms
//! (present in every block of a non-trivial article, or one- or two-letter
//! alphabetic tokens) gets `NoEvidence` rather than arbitrary passages.
//! These are heuristics: an unrelated question that shares a content word
//! with the article still retrieves blocks. A lexical signal cannot prove a question answerable;
//! the answer-support validator still decides what a model may claim.

use std::collections::{BTreeMap, BTreeSet};

use crate::{evidence_word_cost, tokenize, tokenize_query, ArticleLexicalIndex, EvidenceHit};

/// BM25 parameters (Robertson/Spärck Jones defaults).
const K1: f64 = 1.2;
const B: f64 = 0.75;
/// A query term found in a block's heading path counts this much extra.
const HEADING_WEIGHT: f64 = 1.5;
/// Selection terms widen the query at reduced weight.
const SELECTION_TERM_WEIGHT: f64 = 0.5;
/// Matching blocks in the reader's current section are ranked up.
const CURRENT_SECTION_BOOST: f64 = 1.25;
/// Below this many blocks, "present in every block" says nothing.
const MIN_BLOCKS_FOR_UBIQUITY: usize = 3;
pub const MAX_RETRIEVED_BLOCKS: usize = 100;
pub const MAX_SELECTION_BYTES: usize = 8192;

/// What the caller knows about the reader when asking.
/// English question and function words of three or more letters. They rank
/// passages but never make a question answerable or a passage evidence:
/// "Who won the 1998 World Cup?" must not match an article through "who"
/// and "the". Other languages rely on the ubiquity rule below.
const QUESTION_WORDS: [&str; 46] = [
    "the", "and", "for", "are", "was", "were", "what", "which", "who", "whom", "whose", "when",
    "where", "why", "how", "does", "did", "doe", "with", "from", "that", "this", "these", "those",
    "has", "have", "had", "not", "but", "its", "into", "about", "than", "then", "there", "their",
    "they", "them", "can", "could", "would", "should", "will", "you", "your", "any",
];

/// Everyday English words that say nothing about an article's subject. Like
/// question words they still rank passages, but on their own they never make
/// a question answerable, unless they name the article or one of its
/// sections ("light" in "Speed of light"). Found by the RAG-003 evaluation:
/// "How do I change a flat bicycle tyre?" got passages from Tide through
/// "change". Sorted for binary search.
const EVERYDAY_WORDS: [&str; 209] = [
    "able",
    "also",
    "always",
    "another",
    "anyone",
    "anything",
    "anyway",
    "around",
    "ask",
    "asked",
    "away",
    "back",
    "bad",
    "because",
    "become",
    "been",
    "before",
    "being",
    "best",
    "better",
    "big",
    "bit",
    "both",
    "bring",
    "buy",
    "came",
    "change",
    "changed",
    "changes",
    "come",
    "comes",
    "coming",
    "day",
    "days",
    "different",
    "doing",
    "done",
    "each",
    "easy",
    "else",
    "enough",
    "even",
    "ever",
    "every",
    "everyone",
    "everything",
    "far",
    "feel",
    "few",
    "find",
    "fine",
    "first",
    "get",
    "gets",
    "getting",
    "give",
    "given",
    "gives",
    "giving",
    "going",
    "gone",
    "good",
    "got",
    "great",
    "guess",
    "happen",
    "happened",
    "happens",
    "help",
    "home",
    "idea",
    "instead",
    "just",
    "keep",
    "kept",
    "kind",
    "know",
    "known",
    "knows",
    "last",
    "later",
    "least",
    "less",
    "let",
    "lets",
    "like",
    "likely",
    "little",
    "live",
    "long",
    "lot",
    "lots",
    "made",
    "make",
    "makes",
    "making",
    "many",
    "maybe",
    "mean",
    "means",
    "might",
    "more",
    "most",
    "much",
    "must",
    "need",
    "needs",
    "never",
    "new",
    "next",
    "nice",
    "now",
    "off",
    "often",
    "okay",
    "once",
    "only",
    "other",
    "others",
    "our",
    "out",
    "over",
    "own",
    "people",
    "per",
    "place",
    "please",
    "pretty",
    "put",
    "quite",
    "rather",
    "real",
    "really",
    "right",
    "said",
    "same",
    "say",
    "says",
    "see",
    "seem",
    "seems",
    "seen",
    "should",
    "show",
    "shown",
    "since",
    "some",
    "someone",
    "something",
    "sometimes",
    "soon",
    "sort",
    "still",
    "such",
    "sure",
    "take",
    "taken",
    "takes",
    "taking",
    "tell",
    "tells",
    "thing",
    "things",
    "think",
    "though",
    "thought",
    "through",
    "time",
    "times",
    "today",
    "together",
    "told",
    "too",
    "took",
    "tried",
    "tries",
    "try",
    "trying",
    "turn",
    "turns",
    "under",
    "until",
    "upon",
    "use",
    "used",
    "uses",
    "using",
    "very",
    "want",
    "wants",
    "way",
    "ways",
    "week",
    "weeks",
    "well",
    "went",
    "while",
    "whole",
    "why",
    "will",
    "win",
    "wins",
    "won",
    "world",
    "worth",
    "year",
    "years",
    "yes",
    "yet",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetrievalRequest {
    pub query: String,
    /// Revision the conversation is pinned to; must equal the index's.
    pub expected_revision: u64,
    /// Block the reader is currently viewing, if known.
    pub current_block_id: Option<String>,
    /// Text the user selected in the article, if any.
    pub selected_text: Option<String>,
    pub limit: usize,
    /// Upper bound on the estimated tokens of all returned evidence.
    pub max_context_tokens: usize,
}

/// Which structural signals contributed to a block's rank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RankSignals {
    pub selection: bool,
    pub heading: bool,
    pub current_section: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetrievedBlock {
    /// Exact supplied evidence; `score` is the rank score in milli-units.
    pub hit: EvidenceHit,
    pub signals: RankSignals,
    pub estimated_tokens: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Retrieval {
    Evidence {
        blocks: Vec<RetrievedBlock>,
        used_tokens: usize,
        /// At least one ranked block was left out to respect the budget.
        budget_limited: bool,
    },
    /// Nothing discriminating matched: report unanswerable, do not guess.
    NoEvidence,
    /// The conversation is pinned to a different revision of the article.
    RevisionMismatch { expected: u64, actual: u64 },
    /// Empty or oversized query or selection, or a zero limit or budget.
    InvalidRequest,
}

/// Conservative context-token estimate for one evidence block, including
/// its heading path: the larger of ~4/3 tokens per word (CJK scalars count
/// as words) and one token per 4 UTF-8 bytes. Not a model tokenizer.
pub fn estimate_tokens(hit: &EvidenceHit) -> usize {
    let text = hit.heading_path.join(" / ") + "\n" + &hit.excerpt;
    let by_words = (evidence_word_cost(&text) * 4).div_ceil(3);
    let by_bytes = text.len().div_ceil(4);
    by_words.max(by_bytes).max(1)
}

fn normalize_for_match(text: &str) -> String {
    tokenize(text).join(" ")
}

impl ArticleLexicalIndex {
    /// Rank and budget this revision's blocks for a chat question.
    pub fn retrieve(&self, request: &RetrievalRequest) -> Retrieval {
        if request.expected_revision != self.revision_id {
            return Retrieval::RevisionMismatch {
                expected: request.expected_revision,
                actual: self.revision_id,
            };
        }
        let selection = request
            .selected_text
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        if request.query.len() > crate::MAX_LEXICAL_QUERY_BYTES
            || selection.is_some_and(|text| text.len() > MAX_SELECTION_BYTES)
            || request.limit == 0
            || request.max_context_tokens == 0
        {
            return Retrieval::InvalidRequest;
        }
        let mut weights: BTreeMap<String, f64> = BTreeMap::new();
        for term in tokenize_query(&request.query).into_iter().take(32) {
            weights.insert(term, 1.0);
        }
        if let Some(text) = selection {
            for term in tokenize_query(text).into_iter().take(64) {
                weights.entry(term).or_insert(SELECTION_TERM_WEIGHT);
            }
        }
        if weights.is_empty() {
            return Retrieval::InvalidRequest;
        }

        let docs: Vec<Vec<String>> = self.entries.iter().map(|e| tokenize(&e.excerpt)).collect();
        let n = docs.len();
        if n == 0 {
            return Retrieval::NoEvidence;
        }
        let avg_len = docs.iter().map(Vec::len).sum::<usize>() as f64 / n as f64;
        let mut df: BTreeMap<&str, usize> = BTreeMap::new();
        for doc in &docs {
            for term in doc.iter().collect::<BTreeSet<_>>() {
                if weights.contains_key(term.as_str()) {
                    *df.entry(term.as_str()).or_default() += 1;
                }
            }
        }
        let idf = |term: &str| {
            let d = *df.get(term).unwrap_or(&0) as f64;
            (1.0 + (n as f64 - d + 0.5) / (d + 0.5)).ln()
        };
        // A match only counts towards answerability if the term is
        // content-bearing: not a one- or two-letter alphabetic token such as
        // "is" or "of" (CJK tokens are exempt from the length rule). A term
        // present in every block of a non-trivial article (like "the") is
        // discounted only when the question also has a content term that is
        // NOT everywhere; otherwise the question is about the article's
        // pervasive subject ("gravity" in Gravity) and those matches count.
        // Short and discounted terms still contribute to ranking.
        let topical: BTreeSet<String> = tokenize(&self.title)
            .into_iter()
            .chain(
                self.entries
                    .iter()
                    .flat_map(|entry| entry.heading_path.iter())
                    .flat_map(|heading| tokenize(heading)),
            )
            .collect();
        let content_bearing = |term: &str| {
            (term.chars().count() >= 3 || term.chars().any(crate::is_cjk))
                && !QUESTION_WORDS.contains(&term)
                && (EVERYDAY_WORDS.binary_search(&term).is_err() || topical.contains(term))
        };
        let ubiquitous =
            |term: &str| n >= MIN_BLOCKS_FOR_UBIQUITY && df.get(term).copied().unwrap_or(0) >= n;
        let has_specific_content_term = weights
            .keys()
            .any(|term| content_bearing(term) && !ubiquitous(term));
        let informative =
            |term: &str| content_bearing(term) && (!ubiquitous(term) || !has_specific_content_term);

        let current_section = request.current_block_id.as_deref().and_then(|id| {
            self.entries
                .iter()
                .find(|entry| entry.block_id == id)
                .map(|entry| entry.heading_path.clone())
        });
        let selection_norm = selection.map(normalize_for_match).filter(|s| !s.is_empty());

        let mut ranked = Vec::new();
        let mut any_informative = false;
        for (entry, doc) in self.entries.iter().zip(&docs) {
            let mut tf: BTreeMap<&str, usize> = BTreeMap::new();
            for term in doc {
                if weights.contains_key(term.as_str()) {
                    *tf.entry(term.as_str()).or_default() += 1;
                }
            }
            let heading_terms: BTreeSet<String> = entry
                .heading_path
                .iter()
                .flat_map(|heading| tokenize(heading))
                .collect();
            let mut signals = RankSignals::default();
            let mut score = 0.0;
            let mut matched_informative = false;
            for (term, weight) in &weights {
                let f = *tf.get(term.as_str()).unwrap_or(&0) as f64;
                let mut term_score = 0.0;
                if f > 0.0 {
                    let norm = K1 * (1.0 - B + B * doc.len() as f64 / avg_len.max(1.0));
                    term_score += idf(term) * f * (K1 + 1.0) / (f + norm);
                }
                if heading_terms.contains(term) {
                    term_score += HEADING_WEIGHT * idf(term);
                    signals.heading = true;
                }
                if term_score > 0.0 && informative(term) {
                    matched_informative = true;
                }
                score += weight * term_score;
            }
            if let Some(norm) = &selection_norm {
                if normalize_for_match(&entry.excerpt).contains(norm.as_str()) {
                    signals.selection = true;
                    matched_informative = true;
                }
            }
            // A block that matched only function words ("the", "who") is
            // not evidence for this question, however the others rank.
            if (score <= 0.0 || !matched_informative) && !signals.selection {
                continue;
            }
            any_informative |= matched_informative;
            if current_section.as_ref() == Some(&entry.heading_path) {
                signals.current_section = true;
                score *= CURRENT_SECTION_BOOST;
            }
            let mut hit = entry.clone();
            hit.score = (score * 1000.0).round() as usize;
            ranked.push((signals, hit));
        }
        if !any_informative {
            return Retrieval::NoEvidence;
        }
        // Blocks containing the user's selection come first, then by score,
        // then by block ID for determinism.
        ranked.sort_by(|(sa, a), (sb, b)| {
            sb.selection
                .cmp(&sa.selection)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| a.block_id.cmp(&b.block_id))
        });

        let limit = request.limit.min(MAX_RETRIEVED_BLOCKS);
        let mut blocks = Vec::new();
        let mut used_tokens = 0;
        let mut budget_limited = false;
        for (signals, hit) in ranked {
            if blocks.len() == limit {
                break;
            }
            let cost = estimate_tokens(&hit);
            if used_tokens + cost > request.max_context_tokens {
                budget_limited = true;
                continue;
            }
            used_tokens += cost;
            blocks.push(RetrievedBlock {
                hit,
                signals,
                estimated_tokens: cost,
            });
        }
        // Evidence that exists but does not fit whole is reported as
        // budget-limited with no blocks; it is never truncated.
        Retrieval::Evidence {
            blocks,
            used_tokens,
            budget_limited,
        }
    }
}

/// Reciprocal-rank fusion constant (ADR 0010 evaluated k = 60).
const FUSION_K: f64 = 60.0;

/// Fuse a lexical and a semantic ranking of block IDs (reciprocal-rank
/// fusion, k = 60): each list adds 1 / (k + rank) to a block's score, best
/// first, ties by block ID. Blocks in only one list are kept, so a passage
/// that shares no word with the question can still rank (ADR 0010).
pub fn fuse_rankings(lexical: &[String], semantic: &[String]) -> Vec<String> {
    let mut scores: BTreeMap<&str, f64> = BTreeMap::new();
    for ranking in [lexical, semantic] {
        for (rank, id) in ranking.iter().enumerate() {
            *scores.entry(id.as_str()).or_default() += 1.0 / (FUSION_K + rank as f64 + 1.0);
        }
    }
    let mut fused: Vec<(&str, f64)> = scores.into_iter().collect();
    fused.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    fused.into_iter().map(|(id, _)| id.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_words_are_sorted_unique_lowercase_and_not_short() {
        assert!(EVERYDAY_WORDS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(EVERYDAY_WORDS
            .iter()
            .all(|word| word.len() >= 3 && word.chars().all(|c| c.is_ascii_lowercase())));
    }

    #[test]
    fn fusion_rewards_agreement_and_keeps_blocks_from_either_list() {
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            fuse_rankings(&ids(&["a", "b"]), &ids(&["b", "c"])),
            ids(&["b", "a", "c"])
        );
        assert_eq!(fuse_rankings(&ids(&["a"]), &[]), ids(&["a"]));
        // Equal scores: by block ID.
        assert_eq!(fuse_rankings(&ids(&["y"]), &ids(&["x"])), ids(&["x", "y"]));
    }
}
