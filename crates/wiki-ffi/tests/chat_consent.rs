//! REM-015.5: what a disclosed article chat request may still send, what a
//! rejected draft leaves behind, and what saved history holds. A loopback
//! fake model server only; no network.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use wiki_ffi::android::{
    discover_local_ai, ArticleChat, ChatAnswer, ChatAnswerPart, ChatError, ChatHistory,
    LocalAiProtocol, LocalAiServer, LocalChatRequest, OfflineLibrary, SavedAnswerPart,
};
use wiki_ffi::reader_state::ReaderState;
use wiki_model::ArticleKey;
use wiki_store::user_state::UserState;

mod support;

const TIDE: u64 = 7002;

fn tide() -> ArticleKey {
    ArticleKey {
        project: "enwiki".into(),
        page_id: 2,
    }
}

fn read_request(socket: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = socket.read(&mut buf).unwrap();
        data.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&data).into_owned();
        if let Some(end) = text.find("\r\n\r\n") {
            let length = text[..end]
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .map_or(0, |value| value.trim().parse::<usize>().unwrap());
            if data.len() >= end + 4 + length || n == 0 {
                return text;
            }
        }
        if n == 0 {
            return text;
        }
    }
}

/// A fake Ollama on loopback that lists its model, then answers every chat
/// request with the next of `replies` and records what it was sent.
fn fake_ollama(replies: Vec<String>) -> (Arc<LocalAiServer>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        assert!(read_request(&mut socket).starts_with("GET /api/tags "));
        let body = r#"{"models":[{"name":"qwen2.5:3b"}]}"#;
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        drop(socket);
        let mut replies = replies.into_iter();
        // The listener stays open, so an unexpected request is recorded.
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            recorded.lock().unwrap().push(read_request(&mut socket));
            // Test replies contain no quotes or backslashes.
            let reply = replies.next().unwrap_or_else(|| "[NO_EVIDENCE]".into());
            let sse = format!(
                "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{reply}\"}},\"finish_reason\":null}}]}}\n\n\
                 data: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n"
            );
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{sse}",
                sse.len()
            )
            .unwrap();
        }
    });
    let server = discover_local_ai(LocalAiProtocol::Ollama, endpoint).unwrap();
    (server, requests)
}

struct Fixture {
    dir: support::TestDir,
    library: Arc<OfflineLibrary>,
}

fn fixture(label: &str) -> Fixture {
    let dir = support::test_dir(label);
    let library = support::library(&dir.0);
    let pack = support::build_pack(&dir.0, "moon-pack");
    support::install(&library, &pack).unwrap();
    Fixture { dir, library }
}

impl Fixture {
    /// The app's history directory, shared with its reader state.
    fn history_dir(&self) -> String {
        self.dir.0.join("history").to_string_lossy().into_owned()
    }

    fn history(&self) -> Arc<ChatHistory> {
        ChatHistory::new(self.history_dir()).unwrap()
    }

    fn database(&self) -> std::path::PathBuf {
        Path::new(&self.history_dir()).join("chat-history.sqlite")
    }

    fn ask(
        &self,
        server: &Arc<LocalAiServer>,
        thread_id: Option<i64>,
        compact_history: bool,
        history: Option<Arc<ChatHistory>>,
    ) -> Arc<ArticleChat> {
        self.library
            .prepare_local_chat(
                LocalChatRequest {
                    project: "enwiki".into(),
                    page_id: 2,
                    question: "What do tides follow?".into(),
                    server: server.clone(),
                    model: "qwen2.5:3b".into(),
                    thread_id,
                    selection: None,
                    compact_history,
                },
                history,
            )
            .unwrap()
    }

    /// A saved thread of three exchanges about Tide.
    fn seed_thread(&self) -> i64 {
        drop(self.history());
        let mut state = UserState::open(&self.database()).unwrap();
        let generation = state.personal_generation().unwrap();
        let thread = state
            .create_chat_thread_for_generation(generation, &tide(), TIDE)
            .unwrap()
            .unwrap();
        for index in 0..3 {
            state
                .append_chat_exchange_for_generation(
                    generation,
                    &tide(),
                    TIDE,
                    thread,
                    &format!("Private question {index}?"),
                    "The tide rises.",
                )
                .unwrap()
                .unwrap();
        }
        thread
    }
}

fn cited() -> String {
    format!(
        "Tides follow the Moon. [[cite:{}]]",
        tide().block_id(TIDE, &[], 0)
    )
}

#[test]
fn nothing_is_sent_to_a_model_server_without_consent() {
    let fixture = fixture("consent-local");
    let (server, requests) = fake_ollama(vec![cited()]);
    let chat = fixture.ask(&server, None, false, None);
    assert_eq!(chat.send(false, None), Err(ChatError::ConsentRequired));
    assert!(requests.lock().unwrap().is_empty());
}

/// The earlier exchanges a summary would send are personal data: once they
/// are deleted, or history is turned off, a reviewed request must not send
/// them.
#[test]
fn a_summary_is_not_requested_after_history_was_cleared_disabled_or_deleted() {
    type Change = fn(&Fixture, i64);
    let changes: [(&str, Change); 3] = [
        ("cleared", |fixture, _| {
            fixture.history().clear_all().unwrap();
        }),
        ("disabled", |fixture, _| {
            let state = ReaderState::new(fixture.history_dir()).unwrap();
            state.set_history_enabled(true).unwrap();
            state.set_history_enabled(false).unwrap();
        }),
        ("deleted", |fixture, thread| {
            assert!(fixture
                .history()
                .delete_thread("enwiki".into(), 2, TIDE, thread)
                .unwrap());
        }),
    ];
    for (label, change) in changes {
        let fixture = fixture(&format!("consent-summary-{label}"));
        let thread = fixture.seed_thread();
        let (server, requests) = fake_ollama(vec!["A summary.".into(), cited()]);
        let chat = fixture.ask(&server, Some(thread), true, Some(fixture.history()));
        assert!(chat.summarise_turns() > 0);
        change(&fixture, thread);
        assert_eq!(
            chat.send(true, None),
            Err(ChatError::PreviewChanged),
            "{label}"
        );
        assert_eq!(*requests.lock().unwrap(), Vec::<String>::new(), "{label}");
    }
}

#[test]
fn a_draft_with_a_foreign_citation_is_neither_shown_nor_saved() {
    let fixture = fixture("consent-rejected");
    let foreign = tide().block_id(7001, &[], 0);
    for reply in [
        format!("Tides follow the Moon. [[cite:{foreign}]]"),
        "Tides follow the Moon. [9]".to_owned(),
        "Tides follow the Moon.".to_owned(),
    ] {
        let (server, requests) = fake_ollama(vec![reply.clone()]);
        let chat = fixture.ask(&server, None, false, Some(fixture.history()));
        assert_eq!(
            chat.send(true, None),
            Err(ChatError::Unverifiable),
            "{reply}"
        );
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert_eq!(
            fixture.history().threads("enwiki".into(), 2, TIDE).unwrap(),
            Vec::<i64>::new()
        );
    }
}

#[test]
fn saved_history_holds_the_question_and_answer_that_were_shown() {
    let fixture = fixture("consent-saved");
    let (server, _requests) = fake_ollama(vec![cited()]);
    let reply = fixture
        .ask(&server, None, false, Some(fixture.history()))
        .send(true, None)
        .unwrap();
    let ChatAnswer::Supported { parts } = reply.answer else {
        panic!("expected a supported answer");
    };
    let shown: Vec<SavedAnswerPart> = parts
        .into_iter()
        .map(|part| match part {
            ChatAnswerPart::Text { text } => SavedAnswerPart::Text { text },
            ChatAnswerPart::Citation { passage } => SavedAnswerPart::Citation {
                block_id: passage.block_id.clone(),
                passage: Some(passage),
            },
        })
        .collect();
    let saved = fixture
        .history()
        .exchanges("enwiki".into(), 2, TIDE, reply.thread_id.unwrap())
        .unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].question, "What do tides follow?");
    assert_eq!(saved[0].answer, shown);
}
