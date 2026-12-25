//! With Work offline on, no AI server operation opens a connection; with it
//! off they all do. The switch is one per process, so this file is its own
//! test binary and its tests take turns.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wiki_ai::local_endpoint::LocalEndpoint;
use wiki_ai::local_http::LocalOpenAiProvider;
use wiki_ai::local_selection::{discover_local_models, LocalProtocol, SelectionError};
use wiki_ai::ollama::LocalOllamaProvider;
use wiki_ai::{
    CancellationToken, GenerateRequest, LlmProvider, Message, MessageRole, ProviderError,
    StreamEvent,
};
use wiki_core::work_offline;
use wiki_local_model::catalog::PromptFormat;
use wiki_local_model::runtime::{OnDeviceModel, RuntimeSettings, ANSWER_TIME_LIMIT};

fn switch() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work_offline::global().set_offline(false);
    turn
}

/// A loopback server that counts connections and answers each with `serve`.
struct Server {
    endpoint: LocalEndpoint,
    base: String,
    connections: Arc<AtomicUsize>,
}

fn server(serve: impl Fn(TcpStream) + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = connections.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::SeqCst);
            serve(socket);
        }
    });
    Server {
        endpoint: LocalEndpoint::parse(&base).unwrap(),
        base,
        connections,
    }
}

impl Server {
    /// Connections accepted, once any that was opened has been noticed.
    fn connections(&self) -> usize {
        std::thread::sleep(Duration::from_millis(150));
        self.connections.load(Ordering::SeqCst)
    }
}

fn read_request(socket: &mut TcpStream) {
    let mut buffer = [0; 4096];
    let _ = socket.read(&mut buffer);
}

fn close(mut socket: TcpStream) {
    read_request(&mut socket);
}

fn request() -> GenerateRequest {
    GenerateRequest {
        model: "m".into(),
        messages: vec![Message {
            role: MessageRole::User,
            content: "question".into(),
        }],
        max_output_tokens: 8,
    }
}

fn stream(provider: &dyn LlmProvider) -> Result<(), ProviderError> {
    provider.stream(&request(), &CancellationToken::default(), &mut |_| Ok(()))
}

#[test]
fn model_lists_tests_and_chat_are_refused_without_a_connection() {
    let _turn = switch();
    let server = server(close);
    work_offline::global().set_offline(true);
    for protocol in [LocalProtocol::Ollama, LocalProtocol::OpenAiCompatible] {
        assert_eq!(
            discover_local_models(protocol, &server.base).err(),
            Some(SelectionError::Provider(ProviderError::WorkingOffline)),
            "{protocol:?} model list on loopback"
        );
    }
    let ollama = LocalOllamaProvider::new(server.endpoint.clone());
    let openai = LocalOpenAiProvider::new(server.endpoint.clone());
    for provider in [&ollama as &dyn LlmProvider, &openai] {
        assert_eq!(provider.list_models(), Err(ProviderError::WorkingOffline));
        assert_eq!(
            provider.test_connection(),
            Err(ProviderError::WorkingOffline)
        );
        assert_eq!(stream(provider), Err(ProviderError::WorkingOffline));
    }
    assert_eq!(server.connections(), 0, "nothing may reach the server");

    // Off again, with no restart: every operation reaches the server.
    work_offline::global().set_offline(false);
    for provider in [&ollama as &dyn LlmProvider, &openai] {
        let before = server.connections();
        assert_ne!(provider.list_models(), Err(ProviderError::WorkingOffline));
        assert_ne!(stream(provider), Err(ProviderError::WorkingOffline));
        assert_eq!(server.connections(), before + 2);
    }
}

#[test]
fn a_streaming_answer_is_stopped_when_the_switch_is_turned_on() {
    let _turn = switch();
    // Sends one piece of the answer and then says nothing more.
    let server = server(|mut socket| {
        read_request(&mut socket);
        let data = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Partial\"}}]}\n\n";
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{data}\r\n",
            data.len()
        )
        .unwrap();
        std::thread::sleep(Duration::from_secs(20));
    });
    let provider = LocalOpenAiProvider::new(server.endpoint.clone());
    let mut received = String::new();
    let started = Instant::now();
    let result = provider.stream(&request(), &CancellationToken::default(), &mut |event| {
        if let StreamEvent::TextDelta(text) = event {
            received.push_str(&text);
            work_offline::global().set_offline(true);
        }
        Ok(())
    });
    assert_eq!(result, Err(ProviderError::WorkingOffline));
    assert_eq!(received, "Partial");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn the_on_device_model_answers_with_work_offline_on() {
    let _turn = switch();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/test-stories260K.gguf");
    let model = OnDeviceModel::open(
        &path,
        "m",
        RuntimeSettings {
            context_tokens: 256,
            prompt_format: PromptFormat::ChatMlNoThinking,
            threads: 2,
            time_limit: ANSWER_TIME_LIMIT,
        },
    )
    .expect("run `python3 scripts/fetch_test_chat_model.py`");
    work_offline::global().set_offline(true);
    let mut events = 0;
    let result = model.stream(&request(), &CancellationToken::default(), &mut |_| {
        events += 1;
        Ok(())
    });
    assert!(
        !matches!(result, Err(ProviderError::WorkingOffline)),
        "{result:?}"
    );
    assert!(events > 0, "{result:?}");
}
