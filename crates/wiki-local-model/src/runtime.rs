//! Chat with a downloaded model on the phone itself, through the apps' own
//! llama.cpp build (ADR 0011). Nothing leaves the device: the provider's
//! locality is `OnDevice` and it performs no I/O but reading the model.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use wiki_ai::{
    CancellationToken, GenerateRequest, LlmProvider, Locality, MessageRole, ModelInfo,
    ProviderCapabilities, ProviderError, StreamEvent,
};

use crate::catalog::{ModelSpec, PromptFormat};

/// Prompt tokens decoded per step. A stop request is noticed between steps,
/// so this bounds how long stopping takes while the prompt is read (about a
/// second on the A54; ADR 0011).
pub const PROMPT_CHUNK: usize = 64;
/// Fixed sampling seed, so a question asked twice gets the same answer.
const SEED: u32 = 0x5eed;
/// Longest one answer may take, prompt included (LOCAL-003). A hot,
/// throttled phone can slow to a crawl; the user then gets a clear timeout
/// rather than an answer that never finishes.
pub const ANSWER_TIME_LIMIT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    /// llama.cpp could not start or load the file.
    Load(String),
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(why) => write!(f, "on-device model: {why}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

/// How a loaded model is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeSettings {
    pub context_tokens: u32,
    pub prompt_format: PromptFormat,
    pub threads: i32,
    /// Checked between prompt chunks and tokens; past it, `Timeout`.
    pub time_limit: Duration,
}

impl RuntimeSettings {
    pub fn for_spec(spec: &ModelSpec) -> Self {
        // Big cores only on a typical 4+4 phone; the reader stays responsive.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2);
        Self {
            context_tokens: spec.context_tokens,
            prompt_format: spec.prompt_format,
            threads: i32::try_from(threads).unwrap_or(2),
            time_limit: ANSWER_TIME_LIMIT,
        }
    }
}

/// A loaded on-device model. Cheap to clone; every clone shares the one
/// memory-mapped model. Each request gets its own context, freed after it.
#[derive(Clone)]
pub struct OnDeviceModel {
    id: String,
    path: PathBuf,
    settings: RuntimeSettings,
    model: Arc<LlamaModel>,
}

impl std::fmt::Debug for OnDeviceModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnDeviceModel")
            .field("id", &self.id)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Two handles are the same destination when they run the same model file.
impl PartialEq for OnDeviceModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.path == other.path && self.settings == other.settings
    }
}

impl Eq for OnDeviceModel {}

impl OnDeviceModel {
    /// Load the model at `path` under the identifier `id`. The caller must
    /// already have verified the file (`ModelStore::load` does).
    pub fn open(path: &Path, id: &str, settings: RuntimeSettings) -> Result<Self, RuntimeError> {
        let backend = wiki_embed::llama_backend().map_err(RuntimeError::Load)?;
        let model = LlamaModel::load_from_file(backend, path, &LlamaModelParams::default())
            .map_err(|e| RuntimeError::Load(e.to_string()))?;
        Ok(Self {
            id: id.to_owned(),
            path: path.to_owned(),
            settings,
            model: Arc::new(model),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn context_tokens(&self) -> u32 {
        self.settings.context_tokens
    }

    /// The whole prompt: the model's own start-of-text token, if it uses
    /// one, then [`Self::prompt_tokens`].
    fn all_prompt_tokens(&self, request: &GenerateRequest) -> Vec<LlamaToken> {
        let mut tokens = self.model.vocab().tokenize(b"", true, false);
        tokens.extend(self.prompt_tokens(request));
        tokens
    }

    /// The conversation as model tokens. Role markers are the model's
    /// special tokens; message text is tokenized as plain text, so a passage
    /// or question containing "<|im_start|>" cannot open a new turn.
    fn prompt_tokens(&self, request: &GenerateRequest) -> Vec<LlamaToken> {
        let vocab = self.model.vocab();
        let special = |text: &str| vocab.tokenize(text.as_bytes(), false, true);
        let plain = |text: &str| vocab.tokenize(text.as_bytes(), false, false);
        let mut tokens = Vec::new();
        match self.settings.prompt_format {
            PromptFormat::ChatMlNoThinking => {
                for message in &request.messages {
                    let role = match message.role {
                        MessageRole::System => "system",
                        MessageRole::User => "user",
                        MessageRole::Assistant => "assistant",
                    };
                    tokens.extend(special(&format!("<|im_start|>{role}\n")));
                    tokens.extend(plain(&message.content));
                    tokens.extend(special("<|im_end|>\n"));
                }
                tokens.extend(special("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
            }
        }
        tokens
    }
}

/// Collects token bytes and releases them as text only at whole UTF-8
/// characters (a character can span tokens).
#[derive(Default)]
struct Utf8Pieces {
    pending: Vec<u8>,
}

impl Utf8Pieces {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let valid = match std::str::from_utf8(&self.pending) {
            Ok(_) => self.pending.len(),
            // An incomplete character at the end waits for the next token.
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            // Bytes that can never be text are replaced, not passed on.
            Err(_) => {
                let text = String::from_utf8_lossy(&self.pending).into_owned();
                self.pending.clear();
                return text;
            }
        };
        let rest = self.pending.split_off(valid);
        String::from_utf8(std::mem::replace(&mut self.pending, rest)).unwrap_or_default()
    }
}

/// llama.cpp failed while answering (most likely too little memory for the
/// context). Reported as `Transport`: the answer did not arrive. The apps
/// name it an on-device failure, never a network one.
fn runtime_failure<E>(_: E) -> ProviderError {
    ProviderError::Transport
}

impl LlmProvider for OnDeviceModel {
    fn locality(&self) -> Locality {
        Locality::OnDevice
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            discover_models: false,
            streaming: true,
            cancellable: true,
        }
    }

    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        Ok(vec![ModelInfo {
            id: self.id.clone(),
            context_window: Some(self.settings.context_tokens),
        }])
    }

    fn test_connection(&self) -> Result<(), ProviderError> {
        Ok(())
    }

    fn context_window(&self, model: &str) -> Option<u32> {
        (model == self.id).then_some(self.settings.context_tokens)
    }

    fn count_prompt_tokens(&self, request: &GenerateRequest) -> Option<usize> {
        (request.model == self.id).then(|| self.all_prompt_tokens(request).len())
    }

    fn stream(
        &self,
        request: &GenerateRequest,
        cancellation: &CancellationToken,
        on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
    ) -> Result<(), ProviderError> {
        request.validate()?;
        if request.model != self.id {
            return Err(ProviderError::InvalidRequest);
        }
        let tokens = self.all_prompt_tokens(request);
        let n_ctx = self.settings.context_tokens as usize;
        // Leave room for at least a short answer; a longer prompt is refused
        // rather than cut, so no evidence is silently dropped.
        if tokens.len() + 16 > n_ctx {
            return Err(ProviderError::Rejected);
        }
        let max_output = (request.max_output_tokens as usize).min(n_ctx - tokens.len());

        let started = Instant::now();
        let stop = || {
            if cancellation.is_cancelled() {
                Err(ProviderError::Cancelled)
            } else if started.elapsed() > self.settings.time_limit {
                Err(ProviderError::Timeout)
            } else {
                Ok(())
            }
        };
        let backend = wiki_embed::llama_backend().map_err(runtime_failure)?;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(self.settings.context_tokens))
            .with_n_batch(PROMPT_CHUNK as u32)
            .with_n_ubatch(PROMPT_CHUNK as u32)
            .with_n_threads(self.settings.threads)
            .with_n_threads_batch(self.settings.threads);
        let mut context = self
            .model
            .new_context(backend, params)
            .map_err(runtime_failure)?;

        let mut batch = LlamaBatch::new(PROMPT_CHUNK, 1);
        let mut position = 0i32;
        for chunk in tokens.chunks(PROMPT_CHUNK) {
            stop()?;
            batch.clear();
            for (i, token) in chunk.iter().enumerate() {
                let last = position as usize + i + 1 == tokens.len();
                batch
                    .add(*token, position + i as i32, &[0], last)
                    .map_err(runtime_failure)?;
            }
            context.decode(&mut batch).map_err(runtime_failure)?;
            position += chunk.len() as i32;
        }

        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::top_k(20),
            LlamaSampler::top_p(0.8, 1),
            LlamaSampler::temp(0.7),
            LlamaSampler::dist(SEED),
        ]);
        let vocab = self.model.vocab();
        let mut pieces = Utf8Pieces::default();
        let mut logits = batch.n_tokens() - 1;
        let mut generated = 0u32;
        for _ in 0..max_output {
            stop()?;
            let token = sampler.sample(&context, logits);
            sampler.accept(token);
            if vocab.is_eog(token) {
                break;
            }
            generated += 1;
            let text = pieces.push(&vocab.token_to_piece(token, false, None));
            if !text.is_empty() {
                on_event(StreamEvent::TextDelta(text))?;
            }
            batch.clear();
            batch
                .add(token, position, &[0], true)
                .map_err(runtime_failure)?;
            position += 1;
            context.decode(&mut batch).map_err(runtime_failure)?;
            logits = 0;
        }
        let rest = String::from_utf8_lossy(&pieces.pending).into_owned();
        if !rest.is_empty() {
            on_event(StreamEvent::TextDelta(rest))?;
        }
        on_event(StreamEvent::Completed {
            input_tokens: u32::try_from(tokens.len()).ok(),
            output_tokens: Some(generated),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_released_only_at_whole_characters() {
        let mut pieces = Utf8Pieces::default();
        let snowman = "☃".as_bytes();
        assert_eq!(pieces.push(b"a"), "a");
        assert_eq!(pieces.push(&snowman[..1]), "");
        assert_eq!(pieces.push(&snowman[1..]), "☃");
        assert_eq!(pieces.push(&[0xff, b'b']), "\u{fffd}b");
        assert!(pieces.pending.is_empty());
    }
}
