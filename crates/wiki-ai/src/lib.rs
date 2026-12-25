//! Provider-independent, UI-free LLM contract (partial AI-001).
//!
//! Adapters implement this protocol without choosing a fallback provider.
//! Streaming is callback-based; platform adapters must schedule blocking
//! transports off the UI thread and honor the cancellation token.

pub mod article_destination;
pub mod hosted_codec;
pub mod hosted_http;
pub mod hosted_selection;
pub mod local_endpoint;
pub mod local_http;
pub mod local_http_stream;
pub mod local_selection;
pub mod ollama;
pub mod openai_stream;
pub mod rag;
pub mod sse;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locality {
    OnDevice,
    Localhost,
    LocalNetwork,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub discover_models: bool,
    pub streaming: bool,
    pub cancellable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub context_window: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRole {
    System,
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: MessageRole,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub max_output_tokens: u32,
}

/// Validate a user-visible model identifier at both the discovery and
/// invocation boundaries. Bidi controls and invisible formatting characters
/// can make the selected model look different from the model sent on the wire.
pub(crate) fn valid_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.len() <= 256
        && !id.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{00ad}'
                        | '\u{034f}'
                        | '\u{061c}'
                        | '\u{115f}'..='\u{1160}'
                        | '\u{180e}'
                        | '\u{3164}'
                        | '\u{ffa0}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}'
                        | '\u{fe00}'..='\u{fe0f}'
                        | '\u{feff}'
                        | '\u{e0100}'..='\u{e01ef}'
                )
        })
}

impl GenerateRequest {
    pub fn validate(&self) -> Result<(), ProviderError> {
        if !valid_model_id(&self.model)
            || self.messages.is_empty()
            || self.max_output_tokens == 0
            || self
                .messages
                .iter()
                .any(|msg| msg.content.trim().is_empty())
        {
            return Err(ProviderError::InvalidRequest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    TextDelta(String),
    Completed {
        input_tokens: Option<u32>,
        output_tokens: Option<u32>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderError {
    InvalidRequest,
    DestinationNotAllowed,
    Unsupported,
    Cancelled,
    Timeout,
    Transport,
    InvalidResponse,
    Rejected,
    /// The reply stopped because it reached the output limit (finish reason
    /// `length`, stop reason `max_tokens`), not because the model finished
    /// or refused. No part of it is used as an answer.
    OutputLimit,
    /// Work offline is on: no connection was made, or the one in progress
    /// was stopped (`wiki_core::work_offline`).
    WorkingOffline,
}

/// Cooperative cancellation shared across UI and adapter threads.
/// A transport must check this during streaming and abort in-flight I/O.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// Object-safe provider interface. The caller deliberately selects exactly
/// one provider; this contract does not silently try a cloud endpoint.
pub trait LlmProvider: Send + Sync {
    fn locality(&self) -> Locality;
    fn capabilities(&self) -> ProviderCapabilities;
    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError>;
    fn test_connection(&self) -> Result<(), ProviderError>;

    fn stream(
        &self,

        request: &GenerateRequest,
        cancellation: &CancellationToken,
        on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
    ) -> Result<(), ProviderError>;

    /// The context window, in tokens, this provider gives `model`, when it is
    /// small enough that a request must be fitted to it. `None` (the
    /// default) means large or unknown: requests keep their own byte limits.
    fn context_window(&self, _model: &str) -> Option<u32> {
        None
    }

    /// The exact number of prompt tokens `request` uses, when the provider
    /// can count them (an on-device model with its own tokenizer).
    fn count_prompt_tokens(&self, _request: &GenerateRequest) -> Option<usize> {
        None
    }
}

/// Context window assumed for a local model server (Ollama, llama.cpp,
/// LM Studio): their usual default. A longer prompt would be cut by the
/// server from its start, silently dropping the instructions.
pub const LOCAL_SERVER_CONTEXT_TOKENS: u32 = 4096;

/// A cautious prompt-token estimate where the tokenizer is unknown: about
/// one token per three bytes of text (English averages about four), plus
/// a few tokens of chat formatting per message.
pub fn estimate_prompt_tokens(request: &GenerateRequest) -> usize {
    request
        .messages
        .iter()
        .map(|message| message.content.len().div_ceil(3) + 8)
        .sum::<usize>()
        + 8
}

/// [`LlmProvider::count_prompt_tokens`], else [`estimate_prompt_tokens`].
pub fn prompt_tokens(provider: &dyn LlmProvider, request: &GenerateRequest) -> usize {
    provider
        .count_prompt_tokens(request)
        .unwrap_or_else(|| estimate_prompt_tokens(request))
}

/// Explicit network policy for one user-selected model invocation.
/// No provider is silently substituted when the requested locality is denied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutboundPolicy {
    OnDeviceOnly,
    AllowLocalEndpoints,
    AllowCloud,
}

/// Enforce destination permission before invoking any adapter or sending text.
pub fn stream_selected(
    provider: &dyn LlmProvider,
    request: &GenerateRequest,
    cancellation: &CancellationToken,
    policy: OutboundPolicy,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    let locality = provider.locality();
    let allowed = locality == Locality::OnDevice
        || policy == OutboundPolicy::AllowCloud
        || (policy == OutboundPolicy::AllowLocalEndpoints
            && matches!(locality, Locality::Localhost | Locality::LocalNetwork));
    if !allowed {
        return Err(ProviderError::DestinationNotAllowed);
    }
    request.validate()?;
    if cancellation.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    // Enforce callback rejection even if a nonconforming provider swallows it.
    // Also reject missing or repeated completion and any later text deltas.
    // A transport cannot silently claim success after sending a partial reply.
    let mut callback_error = None;
    let mut stream_completed = false;
    let outcome = provider.stream(request, cancellation, &mut |event| {
        if cancellation.is_cancelled() {
            callback_error = Some(ProviderError::Cancelled);
            return Err(ProviderError::Cancelled);
        }
        if let Some(error) = &callback_error {
            return Err(error.clone());
        }
        if stream_completed {
            callback_error = Some(ProviderError::InvalidResponse);
            return Err(ProviderError::InvalidResponse);
        }
        if matches!(event, StreamEvent::Completed { .. }) {
            stream_completed = true;
        }
        match on_event(event) {
            Ok(()) => Ok(()),
            Err(error) => {
                callback_error = Some(error.clone());
                Err(error)
            }
        }
    });
    if let Some(error) = callback_error {
        return Err(error);
    }
    if cancellation.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    if outcome.is_ok() && !stream_completed {
        return Err(ProviderError::InvalidResponse);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    enum Outcome {
        Success,
        Timeout,
        BadResponse,
    }

    struct FakeProvider(Outcome);

    impl LlmProvider for FakeProvider {
        fn locality(&self) -> Locality {
            Locality::LocalNetwork
        }

        fn capabilities(&self) -> ProviderCapabilities {
            ProviderCapabilities {
                discover_models: true,
                streaming: true,
                cancellable: true,
            }
        }

        fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
            Ok(vec![ModelInfo {
                id: "fixture-model".into(),
                context_window: Some(4096),
            }])
        }

        fn test_connection(&self) -> Result<(), ProviderError> {
            Ok(())
        }

        fn stream(
            &self,
            request: &GenerateRequest,
            cancellation: &CancellationToken,
            on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
        ) -> Result<(), ProviderError> {
            request.validate()?;
            match self.0 {
                Outcome::Timeout => return Err(ProviderError::Timeout),
                Outcome::BadResponse => return Err(ProviderError::InvalidResponse),
                Outcome::Success => {}
            }
            for token in ["Grounded", " answer"] {
                if cancellation.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                on_event(StreamEvent::TextDelta(token.into()))?;
            }
            if cancellation.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            on_event(StreamEvent::Completed {
                input_tokens: Some(12),
                output_tokens: Some(3),
            })
        }
    }

    fn request() -> GenerateRequest {
        GenerateRequest {
            model: "fixture-model".into(),
            messages: vec![Message {
                role: MessageRole::User,
                content: "What is gravity?".into(),
            }],
            max_output_tokens: 48,
        }
    }

    #[test]
    fn streams_typed_events_without_ui_or_provider_specific_protocols() {
        let provider: Box<dyn LlmProvider> = Box::new(FakeProvider(Outcome::Success));
        assert_eq!(provider.locality(), Locality::LocalNetwork);
        assert!(provider.capabilities().streaming);
        assert_eq!(provider.list_models().unwrap()[0].id, "fixture-model");
        assert_eq!(provider.test_connection(), Ok(()));
        let mut events = Vec::new();
        let result = provider.stream(&request(), &CancellationToken::default(), &mut |event| {
            events.push(event);
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("Grounded".into()),
                StreamEvent::TextDelta(" answer".into()),
                StreamEvent::Completed {
                    input_tokens: Some(12),
                    output_tokens: Some(3),
                },
            ]
        );
    }

    #[test]
    fn cancellation_interrupts_further_stream_events() {
        let provider = FakeProvider(Outcome::Success);
        let token = CancellationToken::default();
        let another_thread = token.clone();
        let mut events = Vec::new();
        let result = provider.stream(&request(), &token, &mut |event| {
            events.push(event);
            another_thread.cancel();
            Ok(())
        });
        assert_eq!(result, Err(ProviderError::Cancelled));
        assert_eq!(events, vec![StreamEvent::TextDelta("Grounded".into())]);
    }

    #[test]
    fn typed_timeout_and_bad_response_are_not_swallowed() {
        for (outcome, error) in [
            (Outcome::Timeout, ProviderError::Timeout),
            (Outcome::BadResponse, ProviderError::InvalidResponse),
        ] {
            assert_eq!(
                FakeProvider(outcome).stream(
                    &request(),
                    &CancellationToken::default(),
                    &mut |_| Ok(())
                ),
                Err(error)
            );
        }
    }

    struct NonconformingProvider {
        cancel_after_completion: bool,
    }

    impl LlmProvider for NonconformingProvider {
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
            Ok(vec![])
        }

        fn test_connection(&self) -> Result<(), ProviderError> {
            Ok(())
        }

        fn stream(
            &self,
            _: &GenerateRequest,
            cancellation: &CancellationToken,
            on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
        ) -> Result<(), ProviderError> {
            // Deliberately swallow the callback's first error.
            let _ = on_event(StreamEvent::TextDelta("first".into()));
            let _ = on_event(StreamEvent::Completed {
                input_tokens: None,
                output_tokens: None,
            });
            if self.cancel_after_completion {
                cancellation.cancel();
            }
            Ok(())
        }
    }

    #[test]
    fn provider_cannot_swallow_callback_rejection() {
        let provider = NonconformingProvider {
            cancel_after_completion: false,
        };
        let mut seen = 0;
        let result = stream_selected(
            &provider,
            &request(),
            &CancellationToken::default(),
            OutboundPolicy::OnDeviceOnly,
            &mut |_| {
                seen += 1;
                Err(ProviderError::Rejected)
            },
        );
        assert_eq!(result, Err(ProviderError::Rejected));
        assert_eq!(seen, 1);
    }

    #[test]
    fn cancellation_after_last_event_discards_completed_response() {
        let provider = NonconformingProvider {
            cancel_after_completion: true,
        };
        let token = CancellationToken::default();
        let result = stream_selected(
            &provider,
            &request(),
            &token,
            OutboundPolicy::OnDeviceOnly,
            &mut |_| Ok(()),
        );
        assert_eq!(result, Err(ProviderError::Cancelled));
        assert!(token.is_cancelled());
    }

    struct MalformedStream {
        omit_completed: bool,
        extra_delta: bool,
    }

    impl LlmProvider for MalformedStream {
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
            Ok(vec![])
        }

        fn test_connection(&self) -> Result<(), ProviderError> {
            Ok(())
        }

        fn stream(
            &self,
            _: &GenerateRequest,
            _: &CancellationToken,
            on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
        ) -> Result<(), ProviderError> {
            on_event(StreamEvent::TextDelta("partial".into()))?;
            if !self.omit_completed {
                on_event(StreamEvent::Completed {
                    input_tokens: None,
                    output_tokens: None,
                })?;
            }
            if self.extra_delta {
                // Deliberately nonconforming adapter ignores caller rejection.
                let _ = on_event(StreamEvent::TextDelta("after completion".into()));
            }
            Ok(())
        }
    }

    #[test]
    fn rejects_missing_completion_and_post_completion_deltas() {
        let token = CancellationToken::default();
        let mut events = Vec::new();
        let missing = MalformedStream {
            omit_completed: true,
            extra_delta: false,
        };
        assert_eq!(
            stream_selected(
                &missing,
                &request(),
                &token,
                OutboundPolicy::OnDeviceOnly,
                &mut |event| {
                    events.push(event);
                    Ok(())
                }
            ),
            Err(ProviderError::InvalidResponse)
        );
        assert_eq!(events.len(), 1);

        let after = MalformedStream {
            omit_completed: false,
            extra_delta: true,
        };
        events.clear();
        assert_eq!(
            stream_selected(
                &after,
                &request(),
                &token,
                OutboundPolicy::OnDeviceOnly,
                &mut |event| {
                    events.push(event);
                    Ok(())
                }
            ),
            Err(ProviderError::InvalidResponse)
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn model_ids_reject_invisible_and_directional_spoofing_at_invocation() {
        for id in [
            "qwen\u{202e}3:8b",
            "qwen\u{200b}3:8b",
            "qwen\u{2066}3:8b\u{2069}",
            "qwen\u{2028}3:8b",
            "qwen\u{fe0f}3:8b",
            "qwen\u{e0100}3:8b",
            "qwen\u{115f}3:8b",
            "qwen\u{1160}3:8b",
            "qwen\u{3164}3:8b",
            "qwen\u{ffa0}3:8b",
        ] {
            let mut request = request();
            request.model = id.into();
            assert_eq!(
                request.validate(),
                Err(ProviderError::InvalidRequest),
                "{id:?}"
            );
        }
        for id in ["qwen3:8b", "org/model:Q4_K_M", "modèle-1"] {
            let mut request = request();
            request.model = id.into();
            assert_eq!(request.validate(), Ok(()), "{id:?}");
        }
    }

    #[test]
    fn invalid_prompts_fail_before_any_provider_invocation() {
        let mut input = request();
        input.model = " ".into();
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
        input = request();
        input.model = " leading".into();
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
        input = request();
        input.model = "model\nname".into();
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
        input = request();
        input.model = "x".repeat(257);
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
        input = request();
        input.model = "modèle-1".into();
        assert_eq!(input.validate(), Ok(()));
        input = request();
        input.messages.clear();
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
        input = request();
        input.max_output_tokens = 0;
        assert_eq!(input.validate(), Err(ProviderError::InvalidRequest));
    }
}
