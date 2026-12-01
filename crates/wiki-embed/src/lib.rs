//! On-device passage embeddings for hybrid article-chat retrieval (ADR 0010).
//!
//! The apps bundle one model, all-MiniLM-L6-v2 as GGUF (F16, 384 dimensions,
//! Apache-2.0), and run it with llama.cpp through the safe `llama-cpp-2`
//! binding. An article's passages are embedded once, in the background, into
//! [`ArticleVectors`]: derived data, cached and rebuilt at will, never part
//! of a pack. A question is embedded when it is asked and compared with the
//! passages to give a semantic ranking, which chat fuses with the lexical one.

use std::fs::File;
use std::io::Read;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::OnceLock;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use sha2::{Digest, Sha256};
use wiki_search::{ArticleLexicalIndex, EvidenceHit};

/// SHA-256 of the bundled model file (Ollama library `all-minilm`, the GGUF
/// conversion of sentence-transformers/all-MiniLM-L6-v2).
pub const MODEL_SHA256: &str = "797b70c4edf85907fe0a49eb85811256f65fa0f7bf52166b147fd16be2be4662";
/// Width of every vector.
pub const DIMENSIONS: usize = 384;
/// The model's longest input; longer passages are cut, as Ollama does.
pub const MAX_TOKENS: usize = 512;
/// Most passages packed into one model call.
const MAX_SEQUENCES: usize = 64;
/// Largest model file accepted (the bundled one is about 46 MB).
const MAX_MODEL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbedError {
    /// The model file is missing, unreadable or not the bundled model.
    Model(String),
    /// llama.cpp refused to set up or run.
    Runtime(String),
    /// Cached vectors are damaged or belong to other passages.
    Cache(String),
}

impl std::fmt::Display for EmbedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Model(why) => write!(f, "embedding model: {why}"),
            Self::Runtime(why) => write!(f, "embedding runtime: {why}"),
            Self::Cache(why) => write!(f, "embedding cache: {why}"),
        }
    }
}

impl std::error::Error for EmbedError {}

/// The process's one llama.cpp backend, shared with the on-device chat
/// model (`wiki-local-model`): llama.cpp may be initialised only once.
pub fn llama_backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut backend = LlamaBackend::init().map_err(|e| e.to_string())?;
            backend.void_logs();
            Ok(backend)
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn backend() -> Result<&'static LlamaBackend, EmbedError> {
    llama_backend().map_err(EmbedError::Runtime)
}

fn file_sha256(path: &Path) -> Result<String, EmbedError> {
    let file = File::open(path).map_err(|e| EmbedError::Model(e.to_string()))?;
    let mut reader = file.take(MAX_MODEL_BYTES + 1);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut total = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| EmbedError::Model(e.to_string()))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    if total > MAX_MODEL_BYTES {
        return Err(EmbedError::Model("file too large".into()));
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// The text a passage is embedded as: its heading path, then its excerpt
/// (the same text RAG-004 evaluated).
pub fn passage_text(hit: &EvidenceHit) -> String {
    if hit.heading_path.is_empty() {
        hit.excerpt.clone()
    } else {
        format!("{}\n{}", hit.heading_path.join(" / "), hit.excerpt)
    }
}

/// Group inputs of the given token lengths into model calls of at most
/// `max_tokens` tokens and `max_sequences` inputs, in order.
pub fn pack(
    lengths: &[usize],
    max_tokens: usize,
    max_sequences: usize,
) -> Vec<std::ops::Range<usize>> {
    let mut groups = Vec::new();
    let mut start = 0;
    while start < lengths.len() {
        let mut end = start;
        let mut used = 0;
        while end < lengths.len()
            && end - start < max_sequences
            && (end == start || used + lengths[end] <= max_tokens)
        {
            used += lengths[end];
            end += 1;
        }
        groups.push(start..end);
        start = end;
    }
    groups
}

fn normalized(vector: &[f32]) -> Vec<f32> {
    let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        vector.iter().map(|x| x / norm).collect()
    } else {
        vector.to_vec()
    }
}

/// Dot product of two unit vectors (their cosine similarity).
pub fn similarity(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The bundled embedding model, loaded once and shared.
pub struct Embedder {
    model: LlamaModel,
    threads: i32,
}

impl Embedder {
    /// Load the model file, refusing any file but the bundled model.
    pub fn load(path: &Path) -> Result<Self, EmbedError> {
        let digest = file_sha256(path)?;
        if digest != MODEL_SHA256 {
            return Err(EmbedError::Model(format!("unexpected model file {digest}")));
        }
        let model = LlamaModel::load_from_file(backend()?, path, &LlamaModelParams::default())
            .map_err(|e| EmbedError::Model(e.to_string()))?;
        if usize::try_from(model.n_embd()).ok() != Some(DIMENSIONS) {
            return Err(EmbedError::Model("not a 384-dimension model".into()));
        }
        // Background work: leave cores for the reader and the system.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        Ok(Self {
            model,
            threads: i32::try_from(threads).unwrap_or(2),
        })
    }

    /// Unit vectors for `texts`, in order. Inputs longer than the model's
    /// limit are cut to their first `MAX_TOKENS` tokens.
    pub fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let tokenized: Vec<_> = texts
            .iter()
            .map(|text| {
                let mut tokens = self.model.vocab().tokenize(text.as_bytes(), true, false);
                tokens.truncate(MAX_TOKENS);
                tokens
            })
            .collect();
        let lengths: Vec<usize> = tokenized.iter().map(Vec::len).collect();
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(MAX_TOKENS as u32))
            .with_n_batch(MAX_TOKENS as u32)
            .with_n_ubatch(MAX_TOKENS as u32)
            .with_n_seq_max(MAX_SEQUENCES as u32)
            .with_n_threads(self.threads)
            .with_n_threads_batch(self.threads)
            .with_embeddings(true);
        let mut context = self
            .model
            .new_context(backend()?, params)
            .map_err(|e| EmbedError::Runtime(e.to_string()))?;
        let mut batch = LlamaBatch::new(MAX_TOKENS, MAX_SEQUENCES as i32);
        let mut vectors = Vec::with_capacity(texts.len());
        for group in pack(&lengths, MAX_TOKENS, MAX_SEQUENCES) {
            batch.clear();
            for (seq, index) in group.clone().enumerate() {
                batch
                    .add_sequence(&tokenized[index], seq as i32, false)
                    .map_err(|e| EmbedError::Runtime(e.to_string()))?;
            }
            context.clear_kv_cache();
            context
                .encode(&mut batch)
                .map_err(|e| EmbedError::Runtime(e.to_string()))?;
            for seq in 0..group.len() {
                let raw = context
                    .embeddings_seq_ith(seq as i32)
                    .map_err(|e| EmbedError::Runtime(e.to_string()))?;
                if raw.len() != DIMENSIONS {
                    return Err(EmbedError::Runtime("unexpected vector width".into()));
                }
                vectors.push(normalized(raw));
            }
        }
        Ok(vectors)
    }
}

const CACHE_MAGIC: &[u8; 8] = b"FLVEC\0\0\x01";

/// Every passage of one article revision as unit vectors.
#[derive(Debug, Clone, PartialEq)]
pub struct ArticleVectors {
    revision_id: u64,
    passages_sha256: [u8; 32],
    block_ids: Vec<String>,
    vectors: Vec<f32>,
}

/// Identity of an index's passages: block IDs and the exact embedded text.
fn passages_digest(index: &ArticleLexicalIndex) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(MODEL_SHA256.as_bytes());
    for hit in index.evidence() {
        for part in [hit.block_id.as_str(), &passage_text(hit)] {
            hasher.update((part.len() as u64).to_le_bytes());
            hasher.update(part.as_bytes());
        }
    }
    hasher.finalize().into()
}

impl ArticleVectors {
    /// Embed every passage of `index`.
    pub fn build(embedder: &Embedder, index: &ArticleLexicalIndex) -> Result<Self, EmbedError> {
        let texts: Vec<String> = index.evidence().iter().map(passage_text).collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let vectors = embedder.embed(&refs)?;
        Ok(Self {
            revision_id: index.revision_id(),
            passages_sha256: passages_digest(index),
            block_ids: index
                .evidence()
                .iter()
                .map(|hit| hit.block_id.clone())
                .collect(),
            vectors: vectors.into_iter().flatten().collect(),
        })
    }

    pub fn revision_id(&self) -> u64 {
        self.revision_id
    }

    /// Block IDs from most to least similar to `query` (a unit vector from
    /// [`Embedder::embed`]); ties by block ID.
    pub fn ranking(&self, query: &[f32]) -> Vec<String> {
        let mut scored: Vec<(f32, &String)> = self
            .vectors
            .chunks_exact(DIMENSIONS)
            .zip(&self.block_ids)
            .map(|(vector, id)| (similarity(query, vector), id))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        scored.into_iter().map(|(_, id)| id.clone()).collect()
    }

    /// Serialize for the derived-data cache.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(CACHE_MAGIC);
        out.extend_from_slice(&self.revision_id.to_le_bytes());
        out.extend_from_slice(&self.passages_sha256);
        out.extend_from_slice(&(self.block_ids.len() as u32).to_le_bytes());
        for value in &self.vectors {
            out.extend_from_slice(&value.to_le_bytes());
        }
        let digest = Sha256::digest(&out);
        out.extend_from_slice(&digest);
        out
    }

    /// Read cached vectors back, accepting them only if they were made by
    /// this model from exactly `index`'s passages.
    pub fn decode(bytes: &[u8], index: &ArticleLexicalIndex) -> Result<Self, EmbedError> {
        let fail = |why: &str| EmbedError::Cache(why.to_owned());
        let header = CACHE_MAGIC.len() + 8 + 32 + 4;
        if bytes.len() < header + 32 {
            return Err(fail("too short"));
        }
        let (body, digest) = bytes.split_at(bytes.len() - 32);
        if Sha256::digest(body).as_slice() != digest {
            return Err(fail("checksum mismatch"));
        }
        if &body[..8] != CACHE_MAGIC {
            return Err(fail("not a vector cache"));
        }
        let revision_id = u64::from_le_bytes(body[8..16].try_into().map_err(|_| fail("header"))?);
        let passages_sha256: [u8; 32] = body[16..48].try_into().map_err(|_| fail("header"))?;
        let count =
            u32::from_le_bytes(body[48..52].try_into().map_err(|_| fail("header"))?) as usize;
        if revision_id != index.revision_id()
            || passages_sha256 != passages_digest(index)
            || count != index.evidence().len()
        {
            return Err(fail("made for other passages"));
        }
        let floats = &body[header..];
        if floats.len() != count * DIMENSIONS * 4 {
            return Err(fail("wrong length"));
        }
        let vectors = floats
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        Ok(Self {
            revision_id,
            passages_sha256,
            block_ids: index
                .evidence()
                .iter()
                .map(|hit| hit.block_id.clone())
                .collect(),
            vectors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_respects_the_token_and_sequence_limits_and_keeps_order() {
        assert_eq!(pack(&[100, 200, 300, 50], 512, 64), vec![0..2, 2..4]);
        assert_eq!(pack(&[10, 10, 10], 512, 2), vec![0..2, 2..3]);
        // An input at the limit stands alone.
        assert_eq!(pack(&[512, 1], 512, 64), vec![0..1, 1..2]);
        assert!(pack(&[], 512, 64).is_empty());
    }

    #[test]
    fn similarity_of_unit_vectors_is_their_cosine() {
        let a = normalized(&[3.0, 4.0]);
        assert!((similarity(&a, &a) - 1.0).abs() < 1e-6);
        assert!(similarity(&a, &normalized(&[-4.0, 3.0])).abs() < 1e-6);
    }
}
