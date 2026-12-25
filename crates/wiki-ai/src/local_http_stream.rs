//! Bounded, cancellation-aware streaming chat over explicit local HTTP.
//!
//! HTTPS is intentionally unsupported until TLS identity/pinning is implemented.
//! No DNS, proxies, redirects, authentication headers or cloud fallback.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;

use std::time::{Duration, Instant};
use wiki_core::work_offline::{self, Permit, Use};

use serde_json::json;

use crate::local_endpoint::LocalEndpoint;
use crate::openai_stream::OpenAiStreamDecoder;
use crate::{CancellationToken, GenerateRequest, MessageRole, ProviderError, StreamEvent};

const MAX_REQUEST_BYTES: usize = 256 * 1024;
const MAX_HEADERS: usize = 16 * 1024;
const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_LINE: usize = 4096;
const READ_TIMEOUT: Duration = Duration::from_millis(250);
// CPU-only local models can take minutes to read a prompt and answer; the
// user can cancel at any time, and the progress estimate shows how long.
const MAX_DURATION: Duration = Duration::from_secs(600);

pub fn stream_chat(
    endpoint: &LocalEndpoint,
    request: &GenerateRequest,
    cancellation: &CancellationToken,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    request.validate()?;
    stream_body(endpoint, openai_chat_body(request), cancellation, on_event)
}

/// Ollama's OpenAI-compatible chat endpoint with model "thinking" turned
/// off. Reasoning models (Qwen 3.5, DeepSeek R1…) otherwise stream hidden
/// reasoning that can use the whole output budget before any answer, so a
/// short cited answer arrives late or is cut off. Ollama accepts
/// `reasoning_effort: "none"` for models without thinking too.
pub fn stream_ollama_chat(
    endpoint: &LocalEndpoint,
    request: &GenerateRequest,
    cancellation: &CancellationToken,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    request.validate()?;
    stream_body(endpoint, ollama_chat_body(request), cancellation, on_event)
}

fn stream_body(
    endpoint: &LocalEndpoint,
    body: String,
    cancellation: &CancellationToken,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    if cancellation.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    let authority = endpoint
        .base_url()
        .strip_prefix("http://")
        .ok_or(ProviderError::Unsupported)?
        .split('/')
        .next()
        .ok_or(ProviderError::InvalidRequest)?;
    if body.len() > MAX_REQUEST_BYTES {
        return Err(ProviderError::InvalidRequest);
    }
    let permit = work_offline::global()
        .begin(Use::AiServer)
        .map_err(|_| ProviderError::WorkingOffline)?;
    let result = post_stream(endpoint, authority, &body, permit, cancellation, on_event);
    // Whatever the stopped request reported, the switch is why.
    permit.check().map_err(|_| ProviderError::WorkingOffline)?;
    result
}

fn post_stream(
    endpoint: &LocalEndpoint,
    authority: &str,
    body: &str,
    permit: Permit,
    cancellation: &CancellationToken,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    let deadline = Instant::now() + MAX_DURATION;
    let socket = TcpStream::connect_timeout(&endpoint.connect_addr(), Duration::from_secs(3))
        .map_err(map_io)?;
    socket
        .set_read_timeout(Some(READ_TIMEOUT))
        .map_err(map_io)?;
    socket
        .set_write_timeout(Some(Duration::from_secs(3)))
        .map_err(map_io)?;
    let mut socket = permit.guard(socket);
    let header = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(header.as_bytes()).map_err(map_io)?;
    socket.write_all(body.as_bytes()).map_err(map_io)?;
    let mut reader = BufReader::new(socket);
    read_event_stream(
        &mut reader,
        &mut OpenAiStreamDecoder::new(),
        cancellation,
        deadline,
        on_event,
    )
}

/// OpenAI Chat Completions streaming request body (local or hosted).
pub(crate) fn openai_chat_body(request: &GenerateRequest) -> String {
    openai_chat_json(request).to_string()
}

fn openai_chat_json(request: &GenerateRequest) -> serde_json::Value {
    let messages: Vec<_> = request
        .messages
        .iter()
        .map(|m| {
            json!({
                "role": match m.role {
                    MessageRole::System => "system",
                    MessageRole::User => "user",
                    MessageRole::Assistant => "assistant",
                },
                "content": m.content,
            })
        })
        .collect();
    json!({
        "model": request.model,
        "messages": messages,
        "max_tokens": request.max_output_tokens,
        "stream": true,
        "stream_options": { "include_usage": true },
    })
}

/// [`openai_chat_body`] plus Ollama's switch that turns model thinking off.
pub(crate) fn ollama_chat_body(request: &GenerateRequest) -> String {
    let mut body = openai_chat_json(request);
    body["reasoning_effort"] = json!("none");
    body.to_string()
}

/// Incremental decoder for one provider's streamed response body.
pub(crate) trait ChatStreamDecoder {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<StreamEvent>, ProviderError>;
    /// Called once at a clean end of body. A decoder whose protocol signals
    /// completion only at EOF returns its terminal event here.
    fn finish_stream(&mut self) -> Result<Option<StreamEvent>, ProviderError>;
}

impl ChatStreamDecoder for OpenAiStreamDecoder {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<StreamEvent>, ProviderError> {
        OpenAiStreamDecoder::push(self, bytes)
    }
    fn finish_stream(&mut self) -> Result<Option<StreamEvent>, ProviderError> {
        self.finish().map(|()| None)
    }
}

impl ChatStreamDecoder for crate::hosted_codec::AnthropicStreamDecoder {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<StreamEvent>, ProviderError> {
        crate::hosted_codec::AnthropicStreamDecoder::push(self, bytes)
    }
    fn finish_stream(&mut self) -> Result<Option<StreamEvent>, ProviderError> {
        self.finish().map(|()| None)
    }
}

/// Read a bounded HTTP/1.1 `200 text/event-stream` response after the
/// request was written: headers, then a chunked, length-delimited or
/// close-delimited body fed through `decoder`. Exactly one terminal event
/// is delivered, and only after the body and decoder both end cleanly.
/// Shared by the local (plain TCP) and hosted (TLS) transports.
pub(crate) fn read_event_stream<R: Read>(
    reader: &mut R,
    decoder: &mut dyn ChatStreamDecoder,
    cancellation: &CancellationToken,
    deadline: Instant,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    let mode = read_headers(reader, cancellation, deadline)?;
    let mut pending_completion = None;
    let mut relay = |event: StreamEvent| {
        if matches!(event, StreamEvent::Completed { .. }) {
            if pending_completion.replace(event).is_some() {
                return Err(ProviderError::InvalidResponse);
            }
            Ok(())
        } else {
            on_event(event)
        }
    };
    let mut total = 0usize;
    match mode {
        BodyMode::Chunked => loop {
            let size_line = read_line(reader, 64, cancellation, deadline)?;
            let size = std::str::from_utf8(&size_line)
                .ok()
                .and_then(|s| usize::from_str_radix(s, 16).ok())
                .ok_or(ProviderError::InvalidResponse)?;
            if size == 0 {
                if !read_line(reader, MAX_LINE, cancellation, deadline)?.is_empty() {
                    return Err(ProviderError::InvalidResponse);
                }
                break;
            }
            if size > MAX_BODY - total {
                return Err(ProviderError::InvalidResponse);
            }
            read_body(reader, size, decoder, cancellation, deadline, &mut relay)?;
            total += size;
            if !read_line(reader, 2, cancellation, deadline)?.is_empty() {
                return Err(ProviderError::InvalidResponse);
            }
        },
        BodyMode::Length(size) => {
            read_body(reader, size, decoder, cancellation, deadline, &mut relay)?;
        }
        BodyMode::UntilClose => {
            let mut buffer = [0u8; 8192];
            loop {
                let n = checked_read(reader, &mut buffer, cancellation, deadline)?;
                if n == 0 {
                    break;
                }
                total = total
                    .checked_add(n)
                    .filter(|n| *n <= MAX_BODY)
                    .ok_or(ProviderError::InvalidResponse)?;
                feed(decoder, &buffer[..n], cancellation, &mut relay)?;
            }
        }
    }
    if cancellation.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    if let Some(event) = decoder.finish_stream()? {
        relay(event)?;
    }
    if cancellation.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    on_event(pending_completion.ok_or(ProviderError::InvalidResponse)?)?;
    if cancellation.is_cancelled() {
        Err(ProviderError::Cancelled)
    } else {
        Ok(())
    }
}

fn read_body<R: Read>(
    reader: &mut R,
    size: usize,
    decoder: &mut dyn ChatStreamDecoder,
    cancellation: &CancellationToken,
    deadline: Instant,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    let mut remaining = size;
    let mut buffer = [0u8; 8192];
    while remaining > 0 {
        let capacity = remaining.min(buffer.len());
        let n = checked_read(reader, &mut buffer[..capacity], cancellation, deadline)?;
        if n == 0 {
            return Err(ProviderError::InvalidResponse);
        }
        feed(decoder, &buffer[..n], cancellation, on_event)?;
        remaining -= n;
    }
    Ok(())
}

fn feed(
    decoder: &mut dyn ChatStreamDecoder,
    bytes: &[u8],
    cancellation: &CancellationToken,
    on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
) -> Result<(), ProviderError> {
    for event in decoder.push(bytes)? {
        if cancellation.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        on_event(event)?;
    }
    Ok(())
}

pub(crate) fn checked_read<R: Read>(
    reader: &mut R,
    buffer: &mut [u8],
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<usize, ProviderError> {
    loop {
        if cancellation.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(ProviderError::Timeout);
        }
        match reader.read(buffer) {
            Ok(n) => return Ok(n),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::Interrupted
                ) =>
            {
                continue
            }
            Err(e) => return Err(map_io(e)),
        }
    }
}

fn read_line<R: Read>(
    reader: &mut R,
    limit: usize,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<Vec<u8>, ProviderError> {
    let mut line = Vec::new();
    loop {
        let mut byte = [0u8];
        if checked_read(reader, &mut byte, cancellation, deadline)? == 0 {
            return Err(ProviderError::InvalidResponse);
        }
        line.push(byte[0]);
        if line.len() > limit {
            return Err(ProviderError::InvalidResponse);
        }
        if line.ends_with(b"\r\n") {
            line.truncate(line.len() - 2);
            return Ok(line);
        }
    }
}

enum BodyMode {
    Chunked,
    Length(usize),
    UntilClose,
}

fn read_headers<R: Read>(
    reader: &mut R,
    cancellation: &CancellationToken,
    deadline: Instant,
) -> Result<BodyMode, ProviderError> {
    let status = read_line(reader, MAX_LINE, cancellation, deadline)?;
    let status = std::str::from_utf8(&status).map_err(|_| ProviderError::InvalidResponse)?;
    let mut words = status.split_ascii_whitespace();
    if !matches!(words.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
        return Err(ProviderError::InvalidResponse);
    }
    if words.next() != Some("200") {
        return Err(ProviderError::Rejected);
    }
    let mut total = status.len() + 2;
    let mut length = None;
    let mut chunked = false;
    let mut event_stream = false;
    loop {
        let line = read_line(reader, MAX_LINE, cancellation, deadline)?;
        total += line.len() + 2;
        if total > MAX_HEADERS {
            return Err(ProviderError::InvalidResponse);
        }
        if line.is_empty() {
            break;
        }
        let line = std::str::from_utf8(&line).map_err(|_| ProviderError::InvalidResponse)?;
        let (name, value) = line.split_once(':').ok_or(ProviderError::InvalidResponse)?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-type") {
            let media_type = value.split(';').next().unwrap_or("").trim();
            if event_stream || !media_type.eq_ignore_ascii_case("text/event-stream") {
                return Err(ProviderError::InvalidResponse);
            }
            event_stream = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ProviderError::InvalidResponse);
            }
            length = Some(
                value
                    .parse::<usize>()
                    .map_err(|_| ProviderError::InvalidResponse)?,
            );
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            if chunked || !value.eq_ignore_ascii_case("chunked") {
                return Err(ProviderError::InvalidResponse);
            }
            chunked = true;
        } else if name.eq_ignore_ascii_case("content-encoding")
            && !value.eq_ignore_ascii_case("identity")
        {
            return Err(ProviderError::InvalidResponse);
        }
    }
    if !event_stream || (chunked && length.is_some()) {
        return Err(ProviderError::InvalidResponse);
    }
    if chunked {
        Ok(BodyMode::Chunked)
    } else if let Some(n) = length {
        if n > MAX_BODY {
            Err(ProviderError::InvalidResponse)
        } else {
            Ok(BodyMode::Length(n))
        }
    } else {
        Ok(BodyMode::UntilClose)
    }
}

pub(crate) fn map_io(error: std::io::Error) -> ProviderError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => ProviderError::Timeout,
        _ => ProviderError::Transport,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn fixture_server(body: Vec<u8>) -> (LocalEndpoint, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            // Consume the entire POST body before closing this fixture
            // connection. Unread request bytes can make the OS send RST,
            // hiding the deliberately truncated response as a transport error.
            let mut request = Vec::new();
            let mut buffer = [0u8; 8192];
            loop {
                let n = socket.read(&mut buffer).unwrap();
                assert!(n > 0, "client closed before sending its request");
                request.extend_from_slice(&buffer[..n]);
                let Some(separator) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&request[..separator]);
                let length: usize = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                if request.len() >= separator + 4 + length {
                    break;
                }
            }
            socket.write_all(&body).unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (
            LocalEndpoint::parse(&format!("http://127.0.0.1:{port}/v1")).unwrap(),
            handle,
        )
    }

    fn request() -> GenerateRequest {
        GenerateRequest {
            model: "fixture".into(),
            messages: vec![crate::Message {
                role: MessageRole::User,
                content: "Why is the sky blue?".into(),
            }],
            max_output_tokens: 100,
        }
    }

    #[test]
    fn ollama_requests_turn_model_thinking_off_and_generic_ones_do_not() {
        let reply = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 81\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        type Stream = fn(
            &LocalEndpoint,
            &GenerateRequest,
            &CancellationToken,
            &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
        ) -> Result<(), ProviderError>;
        for (stream, thinking_off) in [
            (stream_ollama_chat as Stream, true),
            (stream_chat as Stream, false),
        ] {
            let (endpoint, handle) = fixture_server(reply.to_vec());
            let result = stream(
                &endpoint,
                &request(),
                &CancellationToken::default(),
                &mut |_| Ok(()),
            );
            assert_eq!(result, Ok(()));
            let sent = handle.join().unwrap();
            let body: serde_json::Value =
                serde_json::from_str(sent.split("\r\n\r\n").nth(1).unwrap()).unwrap();
            assert_eq!(body["model"], "fixture");
            assert_eq!(body["max_tokens"], 100);
            assert_eq!(
                body.get("reasoning_effort"),
                thinking_off.then(|| json!("none")).as_ref(),
                "{sent}"
            );
        }
    }

    #[test]
    fn streams_chunked_local_answer_with_explicit_completion() {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Blue\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut response = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for piece in sse.as_bytes().chunks(19) {
            response.extend_from_slice(format!("{:X}\r\n", piece.len()).as_bytes());
            response.extend_from_slice(piece);
            response.extend_from_slice(b"\r\n");
        }
        response.extend_from_slice(b"0\r\n\r\n");
        let (endpoint, handle) = fixture_server(response);
        let mut events = Vec::new();
        let result = stream_chat(
            &endpoint,
            &request(),
            &CancellationToken::default(),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("Blue".into()),
                StreamEvent::Completed {
                    input_tokens: None,
                    output_tokens: None
                },
            ]
        );
        let request = handle.join().unwrap();
        assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1\r\n"));
        assert!(request.contains("\r\nHost: 127.0.0.1:"));
    }

    #[test]
    fn cancellation_prevents_further_delivery() {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"one\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"two\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{sse}",
            sse.len()
        );
        let (endpoint, handle) = fixture_server(response.into_bytes());
        let token = CancellationToken::default();
        let cancel = token.clone();
        let mut seen = Vec::new();
        let result = stream_chat(&endpoint, &request(), &token, &mut |event| {
            seen.push(event);
            cancel.cancel();
            Ok(())
        });
        assert_eq!(result, Err(ProviderError::Cancelled));
        assert_eq!(seen, vec![StreamEvent::TextDelta("one".into())]);
        handle.join().unwrap();
    }

    #[test]
    fn rejects_malformed_event_stream_media_type_before_delivery() {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"unsafe\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        for invalid_type in ["text/event-stream-extra", "text/event-stream,text/html"] {
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {invalid_type}\r\nContent-Length: {}\r\n\r\n{sse}",
                sse.len()
            );
            let (endpoint, handle) = fixture_server(response.into_bytes());
            let mut events = Vec::new();
            assert_eq!(
                stream_chat(
                    &endpoint,
                    &request(),
                    &CancellationToken::default(),
                    &mut |event| {
                        events.push(event);
                        Ok(())
                    }
                ),
                Err(ProviderError::InvalidResponse),
                "{invalid_type}"
            );
            assert!(
                events.is_empty(),
                "malformed content type delivered model output"
            );
            handle.join().unwrap();
        }
    }

    #[test]
    fn accepts_event_stream_media_type_with_charset_parameter() {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: Text/Event-Stream; charset=utf-8\r\nContent-Length: {}\r\n\r\n{sse}",
            sse.len()
        );
        let (endpoint, handle) = fixture_server(response.into_bytes());
        let mut events = Vec::new();
        assert_eq!(
            stream_chat(
                &endpoint,
                &request(),
                &CancellationToken::default(),
                &mut |event| {
                    events.push(event);
                    Ok(())
                }
            ),
            Ok(())
        );
        assert_eq!(events[0], StreamEvent::TextDelta("ok".into()));
        assert!(matches!(events[1], StreamEvent::Completed { .. }));
        handle.join().unwrap();
    }

    #[test]
    fn rejects_redirects_without_following_them() {
        let (endpoint, handle) =
            fixture_server(b"HTTP/1.1 302 Found\r\nLocation: http://example.com/\r\n\r\n".to_vec());
        assert_eq!(
            stream_chat(
                &endpoint,
                &request(),
                &CancellationToken::default(),
                &mut |_| Ok(())
            ),
            Err(ProviderError::Rejected)
        );
        handle.join().unwrap();
    }
    #[test]
    fn does_not_emit_completed_for_truncated_chunked_http() {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"text\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:X}\r\n",
            sse.len()
        ).into_bytes();
        response.extend_from_slice(sse.as_bytes());
        response.extend_from_slice(b"\r\n"); // omit the required final zero chunk
        let (endpoint, handle) = fixture_server(response);
        let mut events = Vec::new();
        let result = stream_chat(
            &endpoint,
            &request(),
            &CancellationToken::default(),
            &mut |event| {
                events.push(event);
                Ok(())
            },
        );
        assert_eq!(result, Err(ProviderError::InvalidResponse));
        assert_eq!(events, vec![StreamEvent::TextDelta("text".into())]);
        handle.join().unwrap();
    }
}
