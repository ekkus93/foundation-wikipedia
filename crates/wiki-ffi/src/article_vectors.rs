//! ADR 0010: passage vectors for hybrid article chat.
//!
//! The app gives the library the bundled model file once; when the reader
//! opens an article it asks, off the main thread, for that article's vectors
//! to be prepared. They are kept **in memory only** (the last few articles),
//! so no record of which articles were read is written to disk, whatever the
//! history setting. A question about an article whose vectors are ready is
//! embedded (about 10 ms) and ranked semantically; otherwise chat uses the
//! lexical ranking alone.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use wiki_embed::{ArticleVectors, Embedder};
use wiki_model::{Article, ArticleKey};
use wiki_search::ArticleLexicalIndex;

/// Articles whose vectors are kept (each at most a few hundred KB).
pub(crate) const MAX_CACHED_ARTICLES: usize = 8;

type CacheKey = (ArticleKey, u64);

#[derive(Default)]
pub(crate) struct ArticleEmbeddings {
    embedder: Mutex<Option<Arc<Embedder>>>,
    /// Most recently prepared last.
    cache: Mutex<VecDeque<(CacheKey, Arc<ArticleVectors>)>>,
    /// One article is embedded at a time, to bound CPU and memory.
    work: Mutex<()>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelLoadError {
    InvalidPath,
    /// Missing, unreadable, or not the bundled model.
    Rejected,
}

impl ArticleEmbeddings {
    pub(crate) fn load_model(&self, path: &str) -> Result<(), ModelLoadError> {
        let path = Path::new(path);
        if !path.is_absolute() || path.as_os_str().to_string_lossy().contains('\0') {
            return Err(ModelLoadError::InvalidPath);
        }
        let embedder = Embedder::load(path).map_err(|_| ModelLoadError::Rejected)?;
        *self.embedder.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(embedder));
        Ok(())
    }

    fn embedder(&self) -> Option<Arc<Embedder>> {
        self.embedder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn cached(&self, key: &CacheKey) -> Option<Arc<ArticleVectors>> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(cached, _)| cached == key)
            .map(|(_, vectors)| vectors.clone())
    }

    /// Make `article`'s vectors ready. `Ok(false)` when no model is loaded.
    pub(crate) fn prepare(&self, article: &Article) -> Result<bool, wiki_embed::EmbedError> {
        let Some(embedder) = self.embedder() else {
            return Ok(false);
        };
        let key = (article.key.clone(), article.revision.revision_id);
        let _work = self.work.lock().unwrap_or_else(|e| e.into_inner());
        if self.cached(&key).is_some() {
            return Ok(true);
        }
        let index = ArticleLexicalIndex::build(article)
            .map_err(|e| wiki_embed::EmbedError::Cache(format!("{e:?}")))?;
        let vectors = Arc::new(ArticleVectors::build(&embedder, &index)?);
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|(cached, _)| cached != &key);
        cache.push_back((key, vectors));
        while cache.len() > MAX_CACHED_ARTICLES {
            cache.pop_front();
        }
        Ok(true)
    }

    /// The semantic ranking for `question`, if `article`'s vectors are ready.
    /// Never waits for embedding work, and never fails a question: any
    /// problem means lexical retrieval alone.
    pub(crate) fn ranking(&self, article: &Article, question: &str) -> Option<Vec<String>> {
        let key = (article.key.clone(), article.revision.revision_id);
        let vectors = self.cached(&key)?;
        let embedder = self.embedder()?;
        let query = embedder.embed(&[question]).ok()?.pop()?;
        Some(vectors.ranking(&query))
    }

    #[cfg(test)]
    pub(crate) fn cached_count(&self) -> usize {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiki_model::{Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION};

    fn article(page_id: u64) -> Article {
        Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id,
            },
            revision: Revision {
                revision_id: 100 + page_id,
                timestamp: "2026-11-01T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: format!("Page {page_id}"),
            display_title: format!("Page {page_id}"),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph(format!("Passage of page {page_id}.")),
            }],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: "<p>x</p>".into(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }
    }

    #[test]
    fn only_the_most_recent_articles_are_kept_in_memory() {
        let model = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../models/all-minilm.gguf");
        assert!(
            model.is_file(),
            "run `python3 scripts/fetch_embedding_model.py`"
        );
        let embeddings = ArticleEmbeddings::default();
        assert!(
            !embeddings.prepare(&article(1)).unwrap(),
            "no model loaded yet"
        );
        embeddings
            .load_model(&std::fs::canonicalize(model).unwrap().to_string_lossy())
            .unwrap();
        for page in 1..=(MAX_CACHED_ARTICLES as u64 + 1) {
            assert!(embeddings.prepare(&article(page)).unwrap());
        }
        assert_eq!(embeddings.cached_count(), MAX_CACHED_ARTICLES);
        // The first article was dropped; the last is ready.
        assert!(embeddings.ranking(&article(1), "passage").is_none());
        assert!(embeddings.ranking(&article(9), "passage").is_some());
        // Preparing a ready article again does not add a copy.
        assert!(embeddings.prepare(&article(9)).unwrap());
        assert_eq!(embeddings.cached_count(), MAX_CACHED_ARTICLES);
    }
}
