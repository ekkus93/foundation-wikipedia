//! Desktop/host-only, bounded HTTPS adapter for Wikimedia Action API reads.
//!
//! Uses the system curl executable with certificate verification enabled,
//! no redirect following, fixed deadlines, and a streaming response cap.
//! Android needs its own platform HTTP transport. A successful response
//! authenticates the TLS peer, NOT offline media completeness or pack trust.

use std::io::Read;
use std::process::{Child, Command, Stdio};

use url::Url;

use crate::media_download::{media_url_allowed, MediaFileTransport};
use crate::online_fetch::MediaWikiTransport;
use crate::online_requests::WikipediaRequests;

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// Largest image download: a GIF rendering, packed as a still (PACK-005).
const MAX_MEDIA_RESPONSE_BYTES: usize = crate::media_download::MAX_GIF_RENDERING_BYTES;
const MAX_DIAGNOSTIC_BYTES: usize = 64 * 1024;

/// A failed exec with ETXTBSY starts no child and is safe to retry. Keep
/// retries bounded; permission errors and missing executables fail immediately.
fn retry_executable_busy<T>(mut spawn: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut retries = 0;
    loop {
        match spawn() {
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy && retries < 3 => {
                retries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20 * retries));
            }
            result => return result,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CurlTransportError {
    InvalidRequest,
    InvalidLimit,
    SpawnFailed,
    IoFailure,
    ResponseTooLarge,
    DiagnosticTooLarge,
    HttpStatus(u16),
    ProcessFailed,
    /// curl got no HTTP reply at all (status `000` and a failed exit):
    /// refused, reset or timed out. Retried, as a busy reply is.
    Unreachable,
    /// Wikimedia's thumbnailer has stopped trying to render this file
    /// because it keeps failing: a 429 that throttles the file, not the
    /// client. Asking again soon gets the same answer, so it is a refusal.
    FailingImage,
    /// The caller's cancel check turned true (for example Work offline was
    /// switched on): the request was stopped or its late result dropped.
    Cancelled,
}

/// Answers "should this request stop now?". Checked before the request,
/// while it runs and after it ends; a true answer kills the curl process
/// and discards any body already read.
#[derive(Clone)]
pub struct CancelCheck(std::sync::Arc<dyn Fn() -> bool + Send + Sync>);

impl CancelCheck {
    pub fn new(check: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(check))
    }

    pub fn is_cancelled(&self) -> bool {
        (self.0)()
    }
}

impl std::fmt::Debug for CancelCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CancelCheck")
    }
}

/// How often a running request looks at its cancel check.
const CANCEL_POLL: std::time::Duration = std::time::Duration::from_millis(25);

/// Thumbor's whole reply body when it throttles one failing file.
const FAILING_IMAGE_REPLY: &[u8] = b"Too many thumbnail requests for failing image";

/// Host-only transport; no Android curl executable is assumed.
/// The curl binary and system trust store are deployment prerequisites.
#[derive(Clone, Debug)]
pub struct CurlTransport {
    executable: std::path::PathBuf,
    /// Waits before retrying a request Wikimedia answered with 429 (too
    /// many requests) or a server error (500, 502, 503, 504); one retry per
    /// entry (PACK-004). A rendering that keeps failing is then throttled
    /// by the thumbnailer, which is a refusal (`FailingImage`).
    retry_delays: Vec<std::time::Duration>,
    cancel: Option<CancelCheck>,
}

/// Back off politely when Wikimedia asks a bulk build to slow down.
const RETRY_DELAYS_SECONDS: [u64; 4] = [5, 15, 45, 120];

impl Default for CurlTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl CurlTransport {
    pub fn new() -> Self {
        Self {
            executable: "curl".into(),
            retry_delays: RETRY_DELAYS_SECONDS
                .iter()
                .map(|s| std::time::Duration::from_secs(*s))
                .collect(),
            cancel: None,
        }
    }

    /// Stop every request of this transport (and its retry waits) as soon
    /// as `cancel` turns true.
    pub fn with_cancel(mut self, cancel: CancelCheck) -> Self {
        self.cancel = Some(cancel);
        self
    }

    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(CancelCheck::is_cancelled)
    }

    fn checked_url(url: &str) -> Result<(), CurlTransportError> {
        let parsed = Url::parse(url).map_err(|_| CurlTransportError::InvalidRequest)?;
        let language = parsed
            .host_str()
            .and_then(|host| host.strip_suffix(".wikipedia.org"))
            .ok_or(CurlTransportError::InvalidRequest)?;
        let requests = WikipediaRequests::new(&format!("{language}wiki"))
            .map_err(|_| CurlTransportError::InvalidRequest)?;
        if !requests.accepts_transport_url(url) {
            return Err(CurlTransportError::InvalidRequest);
        }
        Ok(())
    }
}

/// curl's write-out marker must be unique and canonical. A truncated or
/// ambiguous diagnostic stream cannot authenticate an HTTP 200 response.
fn parse_http_status(diagnostics: &[u8]) -> Result<u16, CurlTransportError> {
    let mut status = None;
    for line in diagnostics.split(|byte| *byte == b'\n') {
        if let Some(raw) = line.strip_prefix(b"FW_HTTP_CODE:") {
            if status.is_some() || raw.len() != 3 || !raw.iter().all(u8::is_ascii_digit) {
                return Err(CurlTransportError::ProcessFailed);
            }
            status = Some(
                u16::from(raw[0] - b'0') * 100
                    + u16::from(raw[1] - b'0') * 10
                    + u16::from(raw[2] - b'0'),
            );
        }
    }
    status.ok_or(CurlTransportError::ProcessFailed)
}

impl MediaWikiTransport for CurlTransport {
    type Error = CurlTransportError;

    fn get(&mut self, url: &str, max_bytes: usize) -> Result<Vec<u8>, Self::Error> {
        Self::checked_url(url)?;
        self.fetch(url, max_bytes, MAX_RESPONSE_BYTES, "application/json")
    }
}

impl MediaFileTransport for CurlTransport {
    type Error = CurlTransportError;

    fn is_too_large(error: &Self::Error) -> bool {
        matches!(error, CurlTransportError::ResponseTooLarge)
    }

    fn is_refused(error: &Self::Error) -> bool {
        matches!(error, CurlTransportError::FailingImage)
            || matches!(error, CurlTransportError::HttpStatus(status)
                if (400..500).contains(status) && *status != 408 && *status != 429)
    }

    /// Image bytes from Wikimedia's media hosts only (PACK-003).
    fn get_media(
        &mut self,
        url: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Self::Error> {
        // Only image types; nothing that could inject another header.
        let safe_accept = !accept.is_empty()
            && accept.len() <= 128
            && accept.starts_with("image/")
            && accept
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" /,;=.+-".contains(&b));
        if !media_url_allowed(url) || !safe_accept {
            return Err(CurlTransportError::InvalidRequest);
        }
        self.fetch(url, max_bytes, MAX_MEDIA_RESPONSE_BYTES, accept)
    }
}

impl CurlTransport {
    /// `url` must already be checked by the caller. Only GET requests are
    /// made, so retrying one Wikimedia asked to slow down is safe.
    fn fetch(
        &self,
        url: &str,
        max_bytes: usize,
        ceiling: usize,
        accept: &str,
    ) -> Result<Vec<u8>, CurlTransportError> {
        let mut delays = self.retry_delays.iter();
        loop {
            match self.fetch_once(url, max_bytes, ceiling, accept) {
                Err(
                    CurlTransportError::HttpStatus(429 | 500 | 502 | 503 | 504)
                    | CurlTransportError::Unreachable,
                ) if delays.len() > 0 => {
                    let wait = *delays.next().expect("checked");
                    let until = std::time::Instant::now() + wait;
                    while std::time::Instant::now() < until {
                        if self.cancelled() {
                            return Err(CurlTransportError::Cancelled);
                        }
                        std::thread::sleep(CANCEL_POLL.min(wait));
                    }
                }
                other => return other,
            }
        }
    }

    fn fetch_once(
        &self,
        url: &str,
        max_bytes: usize,
        ceiling: usize,
        accept: &str,
    ) -> Result<Vec<u8>, CurlTransportError> {
        if max_bytes == 0 || max_bytes > ceiling {
            return Err(CurlTransportError::InvalidLimit);
        }
        if self.cancelled() {
            return Err(CurlTransportError::Cancelled);
        }

        // -q must be the first curl option to disable user .curlrc settings.
        // Never pass -L/--location, -k/--insecure, or arbitrary headers.
        // Even when Content-Length is absent, stdout is capped while reading.
        let mut child = retry_executable_busy(|| {
            Command::new(&self.executable)
                .args([
                    "-q",
                    "--silent",
                    "--show-error",
                    "--globoff",
                    "--user-agent",
                    "FoundationLibrary/0.1 (+https://github.com/ekkus93/foundation-wikipedia)",
                    "--header",
                    &format!("Accept: {accept}"),
                    "--proto",
                    "=https",
                    "--max-time",
                    "15",
                    "--connect-timeout",
                    "5",
                    "--max-redirs",
                    "0",
                    "--max-filesize",
                    &max_bytes.to_string(),
                    "--output",
                    "-",
                    "--write-out",
                    "%{stderr}\\nFW_HTTP_CODE:%{http_code}\\n",
                    "--",
                    url,
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        })
        .map_err(|error| {
            // Keep the public error stable, but retain a safe OS-level
            // diagnostic for intermittent runner spawn failures.
            eprintln!(
                "wiki-source curl spawn failed: kind={:?}, raw_os_error={:?}",
                error.kind(),
                error.raw_os_error()
            );
            CurlTransportError::SpawnFailed
        })?;

        // Drain both subprocess pipes concurrently without deadlocking. An
        // oversized diagnostic stream is rejected rather than retaining its
        // tail: otherwise an earlier conflicting HTTP marker could disappear.
        let mut stderr = child.stderr.take().ok_or(CurlTransportError::IoFailure)?;
        let mut stdout = child.stdout.take().ok_or(CurlTransportError::IoFailure)?;
        // A watcher kills curl the moment the cancel check turns true, so a
        // blocked read ends at once instead of after curl's own deadline.
        let child = std::sync::Arc::new(std::sync::Mutex::new(child));
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watcher = self.cancel.clone().map(|cancel| {
            let child = child.clone();
            let finished = finished.clone();
            std::thread::spawn(move || {
                while !finished.load(std::sync::atomic::Ordering::SeqCst) {
                    if cancel.is_cancelled() {
                        if let Ok(mut child) = child.lock() {
                            let _ = child.kill();
                        }
                        return;
                    }
                    std::thread::sleep(CANCEL_POLL);
                }
            })
        });
        let stop = |child: &std::sync::Mutex<Child>| {
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        };
        let stderr_reader = std::thread::spawn(move || -> std::io::Result<(Vec<u8>, bool)> {
            let mut diagnostics = Vec::new();
            let mut oversized = false;
            let mut buffer = [0u8; 8192];
            loop {
                let count = stderr.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                if !oversized {
                    if count > MAX_DIAGNOSTIC_BYTES.saturating_sub(diagnostics.len()) {
                        oversized = true;
                    } else {
                        diagnostics.extend_from_slice(&buffer[..count]);
                    }
                }
            }
            Ok((diagnostics, oversized))
        });

        let mut body = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let count = match stdout.read(&mut buffer) {
                Ok(count) => count,
                Err(_) => {
                    stop(&child);
                    finished.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = stderr_reader.join();
                    if let Some(watcher) = watcher {
                        let _ = watcher.join();
                    }
                    return Err(if self.cancelled() {
                        CurlTransportError::Cancelled
                    } else {
                        CurlTransportError::IoFailure
                    });
                }
            };
            if count == 0 {
                break;
            }
            if count > max_bytes.saturating_sub(body.len()) {
                stop(&child);
                finished.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = stderr_reader.join();
                if let Some(watcher) = watcher {
                    let _ = watcher.join();
                }
                return Err(CurlTransportError::ResponseTooLarge);
            }
            body.extend_from_slice(&buffer[..count]);
        }
        drop(stdout);

        let waited = child
            .lock()
            .map_err(|_| CurlTransportError::IoFailure)
            .and_then(|mut child| child.wait().map_err(|_| CurlTransportError::IoFailure));
        finished.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        let status = waited?;
        // A request cancelled meanwhile (even one that just finished) shows
        // and stores nothing.
        if self.cancelled() {
            let _ = stderr_reader.join();
            return Err(CurlTransportError::Cancelled);
        }
        let (stderr_bytes, oversized) = stderr_reader
            .join()
            .map_err(|_| CurlTransportError::IoFailure)?
            .map_err(|_| CurlTransportError::IoFailure)?;
        if oversized {
            return Err(CurlTransportError::DiagnosticTooLarge);
        }
        let http_status = parse_http_status(&stderr_bytes)?;
        if http_status == 429 && body.trim_ascii() == FAILING_IMAGE_REPLY {
            return Err(CurlTransportError::FailingImage);
        }
        if http_status != 200 && http_status != 0 {
            return Err(CurlTransportError::HttpStatus(http_status));
        }
        if !status.success() && http_status == 0 {
            return Err(CurlTransportError::Unreachable);
        }
        // curl stopped at --max-filesize.
        if status.code() == Some(63) {
            return Err(CurlTransportError::ResponseTooLarge);
        }
        if !status.success() || http_status != 200 {
            return Err(CurlTransportError::ProcessFailed);
        }
        Ok(body)
    }
}

#[cfg(all(test, unix))]
mod tests {
    #[test]
    fn only_a_definite_client_error_is_a_refusal() {
        use crate::media_download::MediaFileTransport;
        use CurlTransportError as E;
        for refused in [400, 403, 404, 415, 422] {
            assert!(
                CurlTransport::is_refused(&E::HttpStatus(refused)),
                "{refused}"
            );
        }
        // Timeouts, rate limits, server trouble and no reply may pass.
        for passing in [
            E::HttpStatus(408),
            E::HttpStatus(429),
            E::HttpStatus(500),
            E::HttpStatus(503),
            E::Unreachable,
            E::ProcessFailed,
            E::ResponseTooLarge,
        ] {
            assert!(!CurlTransport::is_refused(&passing), "{passing:?}");
        }
    }

    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_ID: AtomicUsize = AtomicUsize::new(0);

    fn fake_curl(script: &str) -> (CurlTransport, std::path::PathBuf) {
        let id = TEST_ID.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("foundation-wiki-curl-{}-{id}", std::process::id()));
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        (
            CurlTransport {
                executable: path.clone(),
                retry_delays: vec![std::time::Duration::ZERO; 2],
                cancel: None,
            },
            path,
        )
    }

    #[test]
    fn an_image_may_be_as_large_as_a_gif_rendering_but_an_api_reply_may_not() {
        let (mut client, path) = fake_curl("printf 'GIF89a'; printf 'FW_HTTP_CODE:200\\n' >&2");
        let url = "https://upload.wikimedia.org/wikipedia/commons/f/f9/120-cell.gif";
        // The largest image cap (enwiki *Fluorescence*'s 44.6 MB rendering
        // was refused when this followed the GIF original cap).
        let gif = crate::media_download::MAX_GIF_RENDERING_BYTES;
        assert_eq!(
            client.get_media(url, "image/gif", gif),
            Ok(b"GIF89a".to_vec())
        );
        assert_eq!(
            client.get_media(url, "image/gif", gif + 1),
            Err(CurlTransportError::InvalidLimit)
        );
        let api = WikipediaRequests::new("enwiki")
            .unwrap()
            .search("Physics", 2)
            .unwrap();
        assert_eq!(
            client.get(&api, MAX_RESPONSE_BYTES + 1),
            Err(CurlTransportError::InvalidLimit)
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_dropped_connection_is_retried_but_a_malformed_reply_is_not() {
        // curl exits 56 (receive failure) with status 000 twice, then answers.
        let counter = std::env::temp_dir().join(format!(
            "foundation-wiki-curl-drop-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let script = format!(
            "n=$(cat '{c}' 2>/dev/null || echo 0); echo $((n+1)) > '{c}'\n\
             if [ \"$n\" -lt 2 ]; then printf 'FW_HTTP_CODE:000\\n' >&2; exit 56; fi\n\
             printf 'ok'; printf 'FW_HTTP_CODE:200\\n' >&2",
            c = counter.display()
        );
        let url = "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png";
        let (mut client, path) = fake_curl(&script);
        assert_eq!(client.get_media(url, "image/png", 64), Ok(b"ok".to_vec()));
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "3");
        fs::remove_file(&counter).unwrap();
        fs::remove_file(path).unwrap();

        // Never reachable: given up after the retries, as unreachable.
        let (mut client, path) = fake_curl("printf 'FW_HTTP_CODE:000\\n' >&2; exit 7");
        assert_eq!(
            client.get_media(url, "image/png", 64),
            Err(CurlTransportError::Unreachable)
        );
        fs::remove_file(path).unwrap();

        // curl stopping at --max-filesize (exit 63) says the reply was too
        // large, and is not retried.
        let (mut client, path) = fake_curl("printf 'FW_HTTP_CODE:200\\n' >&2; exit 63");
        assert_eq!(
            client.get_media(url, "image/png", 64),
            Err(CurlTransportError::ResponseTooLarge)
        );
        fs::remove_file(path).unwrap();

        // A failed exit with a real status, or no status marker, is not a
        // network fault and is not retried.
        let (mut client, path) = fake_curl("printf 'FW_HTTP_CODE:200\\n' >&2; exit 23");
        assert_eq!(
            client.get_media(url, "image/png", 64),
            Err(CurlTransportError::ProcessFailed)
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_thumbnail_wikimedia_stopped_trying_to_render_is_refused_at_once() {
        // Thumbor's per-file throttle for a file it keeps failing to render
        // (File:Volcan San Miguel Chaparrastique en El Salvador.webm, every
        // width), sent while the client's own rate limit is far from spent.
        let counter = std::env::temp_dir().join(format!(
            "foundation-wiki-curl-count-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let script = format!(
            "n=$(cat '{c}' 2>/dev/null || echo 0); echo $((n+1)) > '{c}'\n\
             printf 'Too many thumbnail requests for failing image'\n\
             printf 'FW_HTTP_CODE:429\\n' >&2",
            c = counter.display()
        );
        let url =
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/A.webm/500px-A.webm.jpg";
        let (mut client, path) = fake_curl(&script);
        let error = client.get_media(url, "image/jpeg", 64).unwrap_err();
        assert_eq!(error, CurlTransportError::FailingImage);
        assert!(CurlTransport::is_refused(&error));
        // Asking again would only be answered the same way.
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "1");
        for file in [path, counter] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn a_rendering_that_keeps_failing_ends_in_a_refusal() {
        // File:Florence Goldstone September 1.gif: the thumbnailer fails
        // (500), then throttles the file once it has failed enough.
        let counter = std::env::temp_dir().join(format!(
            "foundation-wiki-curl-count-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let script = format!(
            "n=$(cat '{c}' 2>/dev/null || echo 0); echo $((n+1)) > '{c}'\n\
             if [ \"$n\" -lt 1 ]; then printf 'FW_HTTP_CODE:500\\n' >&2; exit 0; fi\n\
             printf 'Too many thumbnail requests for failing image'\n\
             printf 'FW_HTTP_CODE:429\\n' >&2",
            c = counter.display()
        );
        let url = "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/A.gif/330px-A.gif";
        let (mut client, path) = fake_curl(&script);
        let error = client.get_media(url, "image/gif", 64).unwrap_err();
        assert_eq!(error, CurlTransportError::FailingImage);
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "2");
        // Other server errors are retried too; out of retries, reported.
        for status in [500, 502, 504] {
            let (mut failing, other) = fake_curl(&format!("printf 'FW_HTTP_CODE:{status}\\n' >&2"));
            assert_eq!(
                failing.get_media(url, "image/gif", 64),
                Err(CurlTransportError::HttpStatus(status))
            );
            let _ = fs::remove_file(other);
        }
        for file in [path, counter] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn a_busy_or_rate_limited_reply_is_retried_a_few_times() {
        // Answers 429 until a counter file reaches 2, then the body.
        let counter = std::env::temp_dir().join(format!(
            "foundation-wiki-curl-count-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let script = format!(
            "n=$(cat '{c}' 2>/dev/null || echo 0); echo $((n+1)) > '{c}'\n\
             if [ \"$n\" -lt 2 ]; then printf 'FW_HTTP_CODE:429\\n' >&2; exit 0; fi\n\
             printf 'ok'; printf 'FW_HTTP_CODE:200\\n' >&2",
            c = counter.display()
        );
        let url = "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png";
        let (mut client, path) = fake_curl(&script);
        assert_eq!(client.get_media(url, "image/png", 64), Ok(b"ok".to_vec()));
        assert_eq!(fs::read_to_string(&counter).unwrap().trim(), "3");
        // Out of retries: the status is reported, not hidden.
        fs::write(&counter, "-5").unwrap();
        assert_eq!(
            client.get_media(url, "image/png", 64),
            Err(CurlTransportError::HttpStatus(429))
        );
        // Other failures are not retried.
        let (mut missing, other) = fake_curl("printf 'FW_HTTP_CODE:404\\n' >&2");
        assert_eq!(
            missing.get_media(url, "image/png", 64),
            Err(CurlTransportError::HttpStatus(404))
        );
        for file in [path, other, counter] {
            let _ = fs::remove_file(file);
        }
    }

    #[test]
    fn media_requests_accept_only_wikimedia_media_urls() {
        let (mut client, path) = fake_curl("exit 99");
        for url in [
            "https://en.wikipedia.org/w/api.php?action=query&prop=imageinfo",
            "https://evil.example/wikipedia/commons/a/ab/A.png",
            "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png?x=1",
        ] {
            assert_eq!(
                client.get_media(url, "image/png", 1024),
                Err(CurlTransportError::InvalidRequest),
                "{url}"
            );
        }
        // An API URL is no media URL, and a media URL is no API URL.
        assert_eq!(
            client.get(
                "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
                1024
            ),
            Err(CurlTransportError::InvalidRequest)
        );
        let (mut real, real_path) =
            fake_curl("printf '\\211PNG'; printf '\\nFW_HTTP_CODE:200\\n' >&2");
        assert!(real
            .get_media(
                "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
                "image/png",
                1024
            )
            .is_ok());
        // Accept carries only image types, never another header.
        for accept in [
            "",
            "text/html",
            "image/png\r\nX-Evil: 1",
            "image/png\nCookie: a",
        ] {
            assert_eq!(
                real.get_media(
                    "https://upload.wikimedia.org/wikipedia/commons/a/ab/A.png",
                    accept,
                    1024
                ),
                Err(CurlTransportError::InvalidRequest),
                "{accept:?}"
            );
        }
        fs::remove_file(path).unwrap();
        fs::remove_file(real_path).unwrap();
    }

    #[test]
    fn rejects_untrusted_urls_before_spawning_any_process() {
        let (mut client, path) = fake_curl("exit 99");
        for url in [
            "http://en.wikipedia.org/w/api.php",
            "https://evil.example/w/api.php",
            "https://en.wikipedia.org/w/api.php?action=delete",
            "https://en.wikipedia.org:444/w/api.php?action=query",
            "https://en.wikipedia.org/w/api.php?action=query&action=parse",
        ] {
            assert_eq!(
                client.get(url, 1024),
                Err(CurlTransportError::InvalidRequest),
                "{url}"
            );
        }
        let valid = WikipediaRequests::new("enwiki")
            .unwrap()
            .search("Physics", 2)
            .unwrap();
        assert_eq!(client.get(&valid, 0), Err(CurlTransportError::InvalidLimit));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn accepts_exact_canonical_request_and_rejects_redirect_status() {
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        let (mut client, path) =
            fake_curl("printf '{\"query\":{}}'\nprintf 'FW_HTTP_CODE:200\\n' >&2");
        assert_eq!(client.get(&url, 1024).unwrap(), br#"{"query":{}}"#);
        fs::remove_file(path).unwrap();

        let (mut client, path) =
            fake_curl("printf 'redirect body'\nprintf 'FW_HTTP_CODE:302\\n' >&2");
        assert_eq!(
            client.get(&url, 1024),
            Err(CurlTransportError::HttpStatus(302))
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn rejects_oversized_diagnostics_even_with_final_http_status() {
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        // Drain more than an OS pipe without deadlock, but do not trust the
        // tail: an earlier status marker could have been discarded.
        let noise = r#"i=0
while [ "$i" -lt 3000 ]; do
    printf 'verbose diagnostic filler 0123456789abcdefghijklmnopqrstuvwxyz\n' >&2
    i=$((i + 1))
done
"#;
        for code in ["200", "503"] {
            let (mut client, path) = fake_curl(&format!(
                "{noise}\nprintf 'FW_HTTP_CODE:{code}\\n' >&2\nprintf 'ok'"
            ));
            assert_eq!(
                client.get(&url, 128),
                Err(CurlTransportError::DiagnosticTooLarge),
                "{code}"
            );
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn accepts_bounded_diagnostics_but_refuses_ambiguous_http_markers() {
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        let noise = r#"i=0
while [ "$i" -lt 100 ]; do
    printf 'ordinary curl diagnostics\n' >&2
    i=$((i + 1))
done
"#;
        let (mut client, path) = fake_curl(&format!(
            "{noise}\nprintf 'FW_HTTP_CODE:200\\n' >&2\nprintf 'ok'"
        ));
        assert_eq!(client.get(&url, 128).unwrap(), b"ok");
        fs::remove_file(path).unwrap();

        // Only one exact, three-ASCII-digit status marker can authorize a
        // response. Even a later valid 200 cannot override an earlier marker.
        for code in ["+200", "0200", "200x", "2O0", "200 ", ""] {
            let (mut client, path) =
                fake_curl(&format!("printf 'ok'\nprintf 'FW_HTTP_CODE:{code}\\n' >&2"));
            assert_eq!(
                client.get(&url, 128),
                Err(CurlTransportError::ProcessFailed),
                "{code:?}"
            );
            fs::remove_file(path).unwrap();
        }
        for earlier in ["200", "503"] {
            let (mut client, path) = fake_curl(&format!(
                "printf 'ok'\nprintf 'FW_HTTP_CODE:{earlier}\\nFW_HTTP_CODE:200\\n' >&2"
            ));
            assert_eq!(
                client.get(&url, 128),
                Err(CurlTransportError::ProcessFailed),
                "{earlier}"
            );
            fs::remove_file(path).unwrap();
        }
        let (mut client, path) = fake_curl("printf 'ok'");
        assert_eq!(
            client.get(&url, 128),
            Err(CurlTransportError::ProcessFailed)
        );
        fs::remove_file(path).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn retries_executable_busy_only_and_never_retries_permission_denied() {
        let mut attempts = 0;
        let result = retry_executable_busy(|| {
            attempts += 1;
            if attempts <= 2 {
                Err(std::io::Error::from_raw_os_error(26))
            } else {
                Ok(42)
            }
        });
        assert_eq!(result.unwrap(), 42);
        assert_eq!(attempts, 3);

        let mut exhausted = 0;
        let result: std::io::Result<()> = retry_executable_busy(|| {
            exhausted += 1;
            Err(std::io::Error::from_raw_os_error(26))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(26));
        assert_eq!(exhausted, 4);

        let mut denied = 0;
        let result: std::io::Result<()> = retry_executable_busy(|| {
            denied += 1;
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        });
        assert_eq!(
            result.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(denied, 1);
    }

    #[test]
    fn reports_nonexecutable_curl_as_spawn_failure() {
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        // A directory cannot be executed. This exercises the spawn-error
        // boundary without depending on process-resource exhaustion in CI.
        let mut client = CurlTransport {
            executable: "/".into(),
            retry_delays: Vec::new(),
            cancel: None,
        };
        assert_eq!(client.get(&url, 128), Err(CurlTransportError::SpawnFailed));
    }

    #[test]
    fn caps_streamed_body_without_trusting_content_length() {
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .rendered_revision(333)
            .unwrap();
        let (mut client, path) = fake_curl("printf '123456789'\nprintf 'FW_HTTP_CODE:200\\n' >&2");
        assert_eq!(
            client.get(&url, 8),
            Err(CurlTransportError::ResponseTooLarge)
        );
        fs::remove_file(path).unwrap();
    }

    fn flag_check(flag: &std::sync::Arc<std::sync::atomic::AtomicBool>) -> CancelCheck {
        let flag = flag.clone();
        CancelCheck::new(move || flag.load(Ordering::SeqCst))
    }

    #[test]
    fn a_request_started_after_cancellation_never_spawns_curl() {
        let marker = std::env::temp_dir().join(format!(
            "foundation-wiki-curl-never-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let (client, path) = fake_curl(&format!("echo ran > '{}'", marker.display()));
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let mut client = client.with_cancel(flag_check(&flag));
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        assert_eq!(client.get(&url, 128), Err(CurlTransportError::Cancelled));
        assert!(!marker.exists(), "curl must not be started once cancelled");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cancelling_stops_a_request_in_flight_and_drops_its_result() {
        // curl that would answer only after ten seconds (exec: one process, as real curl).
        let (client, path) = fake_curl("exec sleep 10");
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut client = client.with_cancel(flag_check(&flag));
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        let switch = flag.clone();
        let flipper = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            switch.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        assert_eq!(client.get(&url, 128), Err(CurlTransportError::Cancelled));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the request was abandoned, not waited out"
        );
        flipper.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_reply_that_finishes_after_cancellation_is_not_returned() {
        let (client, path) = fake_curl("printf 'ok'; printf 'FW_HTTP_CODE:200\\n' >&2");
        let seen = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = seen.clone();
        // Not cancelled before the request starts, cancelled once it ran.
        let mut client = client.with_cancel(CancelCheck::new(move || {
            counter.fetch_add(1, Ordering::SeqCst) >= 1
        }));
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        assert_eq!(client.get(&url, 128), Err(CurlTransportError::Cancelled));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cancelling_ends_the_wait_before_a_retry() {
        let (mut client, path) = fake_curl("printf 'FW_HTTP_CODE:503\\n' >&2");
        client.retry_delays = vec![std::time::Duration::from_secs(60)];
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut client = client.with_cancel(flag_check(&flag));
        let switch = flag.clone();
        let flipper = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            switch.store(true, Ordering::SeqCst);
        });
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .current_revision(42)
            .unwrap();
        let started = std::time::Instant::now();
        assert_eq!(client.get(&url, 128), Err(CurlTransportError::Cancelled));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        flipper.join().unwrap();
        fs::remove_file(path).unwrap();
    }
}
