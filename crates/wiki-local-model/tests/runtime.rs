//! The on-device runtime with a real (tiny) model. Needs
//! `models/test-stories260K.gguf`: run `python3 scripts/fetch_test_chat_model.py`
//! first (CI does). The model writes children's stories, not answers; these
//! tests check the runtime (reading the prompt, streaming, stopping, limits).

use std::path::PathBuf;
use std::sync::OnceLock;

use wiki_ai::{
    stream_selected, CancellationToken, GenerateRequest, LlmProvider, Locality, Message,
    MessageRole, OutboundPolicy, ProviderError, StreamEvent,
};
use wiki_local_model::catalog::{ModelSpec, PromptFormat, QWEN35_0_8B};
use wiki_local_model::device::DeviceFacts;
use wiki_local_model::runtime::{OnDeviceModel, RuntimeSettings};
use wiki_local_model::store::{ModelState, ModelStore};
use wiki_local_model::LoadError;

const TEST_SHA256: &str = "270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d";
const TEST_BYTES: u64 = 1_185_376;

fn model_path() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/test-stories260K.gguf");
    assert!(
        path.is_file(),
        "{} is missing: run `python3 scripts/fetch_test_chat_model.py`",
        path.display()
    );
    path
}

const SETTINGS: RuntimeSettings = RuntimeSettings {
    context_tokens: 256,
    prompt_format: PromptFormat::ChatMlNoThinking,
    threads: 2,
    time_limit: wiki_local_model::runtime::ANSWER_TIME_LIMIT,
};

fn model() -> &'static OnDeviceModel {
    static MODEL: OnceLock<OnDeviceModel> = OnceLock::new();
    MODEL.get_or_init(|| OnDeviceModel::open(&model_path(), "stories", SETTINGS).unwrap())
}

fn request(question: &str, max_output_tokens: u32) -> GenerateRequest {
    GenerateRequest {
        model: "stories".into(),
        messages: vec![
            Message {
                role: MessageRole::System,
                content: "Tell a story.".into(),
            },
            Message {
                role: MessageRole::User,
                content: question.into(),
            },
        ],
        max_output_tokens,
    }
}

fn run(
    provider: &dyn LlmProvider,
    request: &GenerateRequest,
    cancellation: &CancellationToken,
) -> (Result<(), ProviderError>, String, Vec<StreamEvent>) {
    let mut text = String::new();
    let mut events = Vec::new();
    let result = provider.stream(request, cancellation, &mut |event| {
        if let StreamEvent::TextDelta(delta) = &event {
            text.push_str(delta);
        }
        events.push(event);
        Ok(())
    });
    (result, text, events)
}

#[test]
fn it_streams_an_answer_on_the_device_and_reports_its_tokens() {
    let model = model();
    assert_eq!(model.locality(), Locality::OnDevice);
    let (result, text, events) = run(
        model,
        &request("Once upon a time", 24),
        &CancellationToken::default(),
    );
    result.unwrap();
    assert!(!text.trim().is_empty());
    let Some(StreamEvent::Completed {
        input_tokens: Some(input),
        output_tokens: Some(output),
    }) = events.last().cloned()
    else {
        panic!("no completion: {events:?}");
    };
    assert!(input > 10);
    assert!((1..=24).contains(&output));
    // Fixed seed: the same question gets the same answer.
    let (_, again, _) = run(
        model,
        &request("Once upon a time", 24),
        &CancellationToken::default(),
    );
    assert_eq!(text, again);
}

#[test]
fn the_on_device_model_needs_no_permission_to_reach_any_network() {
    let mut deltas = 0;
    stream_selected(
        model(),
        &request("A cat", 8),
        &CancellationToken::default(),
        OutboundPolicy::OnDeviceOnly,
        &mut |event| {
            deltas += usize::from(matches!(event, StreamEvent::TextDelta(_)));
            Ok(())
        },
    )
    .unwrap();
    assert!(deltas > 0);
}

#[test]
fn a_stop_request_ends_generation_at_once() {
    let cancellation = CancellationToken::default();
    let mut deltas = 0;
    let result = model().stream(&request("A dog", 200), &cancellation, &mut |event| {
        if matches!(event, StreamEvent::TextDelta(_)) {
            deltas += 1;
            cancellation.cancel();
        }
        Ok(())
    });
    assert_eq!(result, Err(ProviderError::Cancelled));
    assert_eq!(deltas, 1);

    let stopped = CancellationToken::default();
    stopped.cancel();
    let (result, text, _) = run(model(), &request("A dog", 8), &stopped);
    assert_eq!(result, Err(ProviderError::Cancelled));
    assert!(text.is_empty());
}

#[test]
fn a_prompt_too_long_for_the_context_is_refused_not_cut() {
    let long = "word ".repeat(400);
    let (result, text, _) = run(model(), &request(&long, 8), &CancellationToken::default());
    assert_eq!(result, Err(ProviderError::Rejected));
    assert!(text.is_empty());
}

#[test]
fn the_model_reports_its_window_and_counts_prompts_with_its_own_tokenizer() {
    use wiki_ai::LlmProvider;
    let model = model();
    assert_eq!(model.context_window("stories"), Some(256));
    assert_eq!(model.context_window("other"), None);
    let short = model.count_prompt_tokens(&request("A dog", 8)).unwrap();
    let long = model
        .count_prompt_tokens(&request(&"word ".repeat(400), 8))
        .unwrap();
    assert!(short > 2 && short < long, "{short} {long}");
    // The count that decides fitting is the count the runtime refuses at.
    assert!(long + 16 > 256);
    let mut other = request("A dog", 8);
    other.model = "other".into();
    assert_eq!(model.count_prompt_tokens(&other), None);
}

#[test]
fn an_answer_that_takes_too_long_ends_with_a_timeout() {
    let slow = OnDeviceModel::open(
        &model_path(),
        "stories",
        RuntimeSettings {
            time_limit: std::time::Duration::ZERO,
            ..SETTINGS
        },
    )
    .unwrap();
    let (result, text, _) = run(&slow, &request("A fox", 32), &CancellationToken::default());
    assert_eq!(result, Err(ProviderError::Timeout));
    assert!(text.is_empty());
}

#[test]
fn only_the_loaded_model_answers() {
    let mut other = request("A bird", 8);
    other.model = "qwen3.5-0.8b-q4_0".into();
    let (result, _, _) = run(model(), &other, &CancellationToken::default());
    assert_eq!(result, Err(ProviderError::InvalidRequest));
}

#[test]
fn the_store_loads_only_a_verified_model_on_a_qualified_phone() {
    let dir = std::env::temp_dir().join(format!("wiki-local-model-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = ModelStore::open(&dir).unwrap();
    let spec = ModelSpec {
        id: "test-stories",
        bytes: TEST_BYTES,
        sha256: TEST_SHA256,
        min_total_ram: 0,
        min_available_ram: 0,
        context_tokens: 256,
        ..QWEN35_0_8B
    };
    let phone = DeviceFacts {
        arm64: true,
        dot_product: true,
        total_ram: 6 << 30,
        available_ram: 2 << 30,
        free_storage: 10 << 30,
        too_hot: false,
    };
    assert_eq!(
        store.load(&spec, &phone).unwrap_err(),
        LoadError::NotInstalled
    );
    std::fs::copy(model_path(), store.partial_path(&spec)).unwrap();
    store
        .install_downloaded(&spec, &|| false, &|_, _| {})
        .unwrap();
    assert_eq!(store.state(&spec), ModelState::Installed);
    let emulator = DeviceFacts {
        arm64: false,
        dot_product: false,
        ..phone
    };
    assert!(matches!(
        store.load(&spec, &emulator),
        Err(LoadError::Unqualified(_))
    ));
    let loaded = store.load(&spec, &phone).unwrap();
    assert_eq!(loaded.id(), "test-stories");
    assert_eq!(loaded.context_tokens(), 256);
    std::fs::remove_dir_all(dir).unwrap();
}
