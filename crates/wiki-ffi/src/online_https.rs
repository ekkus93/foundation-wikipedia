//! MOB-002: the Wikipedia Action API over rustls, for Android, which has no
//! curl. It accepts exactly the URLs the curl transport accepts: canonical,
//! read-only Action API requests to `<language>.wikipedia.org`. It never
//! follows a redirect, verifies certificates with the operating system's
//! verifier, and caps every response.

use std::sync::Arc;

use wiki_model::ArticleKey;
use wiki_source::online_article::OnlineArticleError;
use wiki_source::online_fetch::{
    fetch_page_id, fetch_title, FetchCause, FetchFailure, FetchOutcome, MediaWikiTransport,
};
use wiki_source::online_flow::OnlineFlowError;
use wiki_source::online_requests::WikipediaRequests;
use wiki_source::online_search::{fetch_search, SearchOutcome};
use wiki_source::online_selection::NetworkState;
use wiki_source::online_title::TitleResolutionError;
use wiki_source::reader_document::{online_reader_document, ReaderTheme};

use crate::android::LibraryError;
use crate::pack_download::{
    fetch_api_json, fetch_body, Connector, DownloadError, HttpsUrl, TlsConnector,
};

/// Longest search query accepted.
const MAX_QUERY_BYTES: usize = 1024;
/// Most search results returned.
const MAX_RESULTS: u32 = 50;

pub struct WikipediaHttps {
    connector: Arc<dyn Connector>,
    cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl WikipediaHttps {
    pub fn new(connector: Arc<dyn Connector>) -> Self {
        Self::with_cancel(connector, Arc::new(|| false))
    }

    /// A transport whose requests stop once `cancelled` returns true.
    pub fn with_cancel(
        connector: Arc<dyn Connector>,
        cancelled: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        Self {
            connector,
            cancelled,
        }
    }

    /// Whether `url` is a canonical read-only request this app makes.
    pub fn allowed(url: &str) -> bool {
        let Ok(parsed) = HttpsUrl::parse(url) else {
            return false;
        };
        let Some(language) = parsed.host.strip_suffix(".wikipedia.org") else {
            return false;
        };
        WikipediaRequests::new(&format!("{language}wiki"))
            .is_ok_and(|requests| requests.accepts_transport_url(url))
    }
}

impl MediaWikiTransport for WikipediaHttps {
    type Error = DownloadError;

    fn get(&mut self, url: &str, max_bytes: usize) -> Result<Vec<u8>, Self::Error> {
        if !Self::allowed(url) {
            return Err(DownloadError::NotAllowed);
        }
        let parsed = HttpsUrl::parse(url)?;
        fetch_api_json(&*self.connector, &parsed, max_bytes, &*self.cancelled)
    }
}

/// Image bytes from Wikimedia's media hosts only (UX-004 saves), with the
/// same URL and `Accept` rules as the curl transport.
impl wiki_source::media_download::MediaFileTransport for WikipediaHttps {
    type Error = DownloadError;

    fn get_media(
        &mut self,
        url: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Self::Error> {
        let safe_accept = !accept.is_empty()
            && accept.len() <= 128
            && accept.starts_with("image/")
            && accept
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" /,;=.+-".contains(&b));
        if !wiki_source::media_download::media_url_allowed(url) || !safe_accept {
            return Err(DownloadError::NotAllowed);
        }
        let parsed = HttpsUrl::parse(url)?;
        fetch_body(
            &*self.connector,
            &parsed,
            accept,
            max_bytes,
            &*self.cancelled,
        )
    }
}

/// One live search result: a navigation identity only, never evidence.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnlineSearchHit {
    pub page_id: u64,
    pub title: String,
}

/// One live article revision as a complete reader document.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnlinePage {
    pub project: String,
    pub page_id: u64,
    pub revision_id: u64,
    pub title: String,
    /// Complete sanitised HTML document; images may load only from
    /// Wikimedia's media and math hosts.
    pub document: String,
    /// The document's URL in the reserved reader origin, as for a pack
    /// page, so its article links resolve the same way.
    pub base_url: String,
}

/// MOB-002: read Wikipedia online. Every call makes requests, so the app
/// must not call it in Offline mode. A missing page is `None`.
#[derive(uniffi::Object)]
pub struct WikipediaOnline {
    connector: Arc<dyn Connector>,
}

impl WikipediaOnline {
    pub fn with_connector(connector: Arc<dyn Connector>) -> Self {
        Self { connector }
    }

    fn transport(&self) -> WikipediaHttps {
        WikipediaHttps::new(self.connector.clone())
    }
}

/// Whether a fetch failed only because the page does not exist.
pub(crate) fn is_missing_page<E>(failure: &FetchFailure<E>) -> bool {
    matches!(
        failure.cause,
        FetchCause::Flow(
            OnlineFlowError::Article(OnlineArticleError::MissingPage)
                | OnlineFlowError::Title(TitleResolutionError::MissingPage)
        )
    )
}

fn failure_error<E>(failure: &FetchFailure<E>) -> LibraryError {
    match failure.cause {
        FetchCause::Transport(_) => LibraryError::Network,
        _ => LibraryError::VerificationFailed,
    }
}

fn page(
    outcome: Result<FetchOutcome, FetchFailure<DownloadError>>,
    dark: bool,
) -> Result<Option<OnlinePage>, LibraryError> {
    let article = match outcome {
        Ok(FetchOutcome::Rendered(article) | FetchOutcome::CachedOnline(article)) => article,
        Ok(_) => return Err(LibraryError::VerificationFailed),
        Err(failure) if is_missing_page(&failure) => return Ok(None),
        Err(failure) => return Err(failure_error(&failure)),
    };
    let theme = if dark {
        ReaderTheme::Dark
    } else {
        ReaderTheme::Light
    };
    Ok(Some(OnlinePage {
        project: article.revision.key.project.clone(),
        page_id: article.revision.key.page_id,
        revision_id: article.revision.revision_id,
        title: article.revision.title.clone(),
        document: online_reader_document(&article, theme),
        base_url: format!(
            "{}{}{}",
            wiki_source::reader_document::READER_ORIGIN,
            wiki_source::reader_document::ARTICLE_PATH,
            crate::android::encode_title_path(&article.revision.title)
        ),
    }))
}

#[uniffi::export]
impl WikipediaOnline {
    /// The production client: the operating system's certificate verifier.
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, LibraryError> {
        let connector = TlsConnector::platform().map_err(|_| LibraryError::Network)?;
        Ok(Arc::new(Self::with_connector(Arc::new(connector))))
    }

    /// Search one Wikipedia's articles by text.
    pub fn search(
        &self,
        project: String,
        query: String,
        limit: u32,
    ) -> Result<Vec<OnlineSearchHit>, LibraryError> {
        if query.trim().is_empty() || query.len() > MAX_QUERY_BYTES || limit == 0 {
            return Err(LibraryError::InvalidInput);
        }
        let limit = limit.min(MAX_RESULTS) as usize;
        match fetch_search(
            &mut self.transport(),
            &project,
            &query,
            limit,
            NetworkState::Online,
        ) {
            Ok(SearchOutcome::Results(hits)) => Ok(hits
                .into_iter()
                .map(|hit| OnlineSearchHit {
                    page_id: hit.key.page_id,
                    title: hit.title,
                })
                .collect()),
            Ok(_) => Err(LibraryError::VerificationFailed),
            Err(wiki_source::online_search::SearchFetchError::Transport(_)) => {
                Err(LibraryError::Network)
            }
            Err(wiki_source::online_search::SearchFetchError::Request(_)) => {
                Err(LibraryError::InvalidInput)
            }
            Err(_) => Err(LibraryError::VerificationFailed),
        }
    }

    /// Open the current revision of a page by its stable ID.
    pub fn open_page(
        &self,
        project: String,
        page_id: u64,
        dark: bool,
    ) -> Result<Option<OnlinePage>, LibraryError> {
        ArticleKey {
            project: project.clone(),
            page_id,
        }
        .validate()
        .map_err(|_| LibraryError::InvalidInput)?;
        page(
            fetch_page_id(
                &mut self.transport(),
                &project,
                page_id,
                NetworkState::Online,
            ),
            dark,
        )
    }

    /// Open the current revision of a title, following a redirect.
    pub fn open_title(
        &self,
        project: String,
        title: String,
        dark: bool,
    ) -> Result<Option<OnlinePage>, LibraryError> {
        if title.trim().is_empty() || title.len() > MAX_QUERY_BYTES || title.contains('\0') {
            return Err(LibraryError::InvalidInput);
        }
        page(
            fetch_title(
                &mut self.transport(),
                &project,
                &title,
                NetworkState::Online,
            ),
            dark,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack_download::tests::{fake_server, FakeGithub};

    const SEARCH: &str = r#"{"batchcomplete":true,"query":{"search":[{"ns":0,"title":"Moon","pageid":19331},{"ns":0,"title":"Moonlight","pageid":405}]}}"#;

    fn wikipedia(respond: impl Fn(&str, &str) -> Vec<u8> + Send + Sync + 'static) -> FakeGithub {
        fake_server(
            vec!["en.wikipedia.org".into(), "evil.example".into()],
            respond,
        )
    }

    fn online(server: FakeGithub) -> (WikipediaOnline, crate::pack_download::tests::Seen) {
        let seen = server.seen.clone();
        (
            WikipediaOnline::with_connector(Arc::new(server.connector)),
            seen,
        )
    }

    fn chunked(body: &str, sizes: &[usize]) -> Vec<u8> {
        let mut out = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        let mut rest = body.as_bytes();
        for &size in sizes.iter().chain(std::iter::repeat(&64)) {
            if rest.is_empty() {
                break;
            }
            let (chunk, tail) = rest.split_at(size.min(rest.len()));
            out.extend_from_slice(format!("{:x};ext=1\r\n", chunk.len()).as_bytes());
            out.extend_from_slice(chunk);
            out.extend_from_slice(b"\r\n");
            rest = tail;
        }
        out.extend_from_slice(b"0\r\nX-Trailer: 1\r\n\r\n");
        out
    }

    fn titles(hits: &[OnlineSearchHit]) -> Vec<(u64, &str)> {
        hits.iter()
            .map(|hit| (hit.page_id, hit.title.as_str()))
            .collect()
    }

    #[test]
    fn search_reads_sized_chunked_and_close_delimited_responses() {
        for respond in [
            |_: &str, _: &str| crate::pack_download::tests::ok(SEARCH.as_bytes()),
            |_: &str, _: &str| chunked(SEARCH, &[1, 7, 30]),
            |_: &str, _: &str| format!("HTTP/1.1 200 OK\r\n\r\n{SEARCH}").into_bytes(),
        ] {
            let (online, seen) = online(wikipedia(respond));
            let hits = online.search("enwiki".into(), "moon".into(), 5).unwrap();
            assert_eq!(titles(&hits), [(19331, "Moon"), (405, "Moonlight")]);
            let seen = seen.lock().unwrap();
            let (sni, head) = &seen[0];
            assert_eq!(sni, "en.wikipedia.org");
            assert!(head.starts_with("GET /w/api.php?"), "{head}");
            assert!(head.contains("\r\nHost: en.wikipedia.org\r\n"));
            assert!(head.contains("\r\nAccept: application/json\r\n"));
            assert!(head.contains("\r\nAccept-Encoding: identity\r\n"));
            assert!(head.contains(&format!(
                "\r\nUser-Agent: {}\r\n",
                crate::pack_download::USER_AGENT
            )));
        }
    }

    #[test]
    fn redirects_bad_framing_and_oversized_responses_are_refused() {
        let cases: Vec<(&str, Vec<u8>)> = vec![
            (
                "redirect",
                b"HTTP/1.1 301 Moved\r\nLocation: https://evil.example/\r\nContent-Length: 0\r\n\r\n"
                    .to_vec(),
            ),
            (
                "both framings",
                format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\n{:x}\r\n{SEARCH}\r\n0\r\n\r\n",
                    SEARCH.len()
                )
                .into_bytes(),
            ),
            (
                "gzip",
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n{SEARCH}",
                    SEARCH.len()
                )
                .into_bytes(),
            ),
            (
                "bad chunk size",
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n{}\r\n0\r\n\r\n".to_vec(),
            ),
            (
                "short chunk",
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n10\r\n{}\r\n".to_vec(),
            ),
            (
                "two transfer encodings",
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
                    .to_vec(),
            ),
            ("server error", b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n".to_vec()),
        ];
        for (name, response) in cases {
            let (online, _) = online(wikipedia(move |_, _| response.clone()));
            assert_eq!(
                online.search("enwiki".into(), "moon".into(), 5),
                Err(LibraryError::Network),
                "{name}"
            );
        }
        // Over the response cap, sized or chunked.
        let huge = "x".repeat(9 * 1024 * 1024);
        let mut transport = WikipediaHttps::new(Arc::new(
            wikipedia(move |_, _| chunked(&huge, &[1 << 20])).connector,
        ));
        let url = WikipediaRequests::new("enwiki")
            .unwrap()
            .search("moon", 5)
            .unwrap();
        assert!(matches!(
            transport.get(&url, 1024),
            Err(DownloadError::SizeMismatch)
        ));
    }

    #[test]
    fn only_canonical_wikipedia_api_requests_are_ever_sent() {
        let server = wikipedia(|_, _| crate::pack_download::tests::ok(SEARCH.as_bytes()));
        let seen = server.seen.clone();
        let mut transport = WikipediaHttps::new(Arc::new(server.connector));
        let canonical = WikipediaRequests::new("enwiki")
            .unwrap()
            .search("moon", 5)
            .unwrap();
        assert!(WikipediaHttps::allowed(&canonical));
        for url in [
            "https://evil.example/w/api.php?action=query".to_owned(),
            canonical.replace("en.wikipedia.org", "en.wikipedia.org.evil.example"),
            canonical.replace("https://", "http://"),
            canonical.replace("action=query", "action=edit"),
            format!("{canonical}&extra=1"),
            "https://en.wikipedia.org/wiki/Moon".to_owned(),
        ] {
            assert!(!WikipediaHttps::allowed(&url), "{url}");
            assert!(matches!(
                transport.get(&url, 1 << 20),
                Err(DownloadError::NotAllowed) | Err(DownloadError::InvalidUrl)
            ));
        }
        assert!(seen.lock().unwrap().is_empty());
        // Bad input is refused before any request.
        let online =
            WikipediaOnline::with_connector(Arc::new(wikipedia(|_, _| Vec::new()).connector));
        assert_eq!(
            online.search("enwiki".into(), "  ".into(), 5),
            Err(LibraryError::InvalidInput)
        );
        assert_eq!(
            online.open_page("not a project".into(), 1, false),
            Err(LibraryError::InvalidInput)
        );
        assert_eq!(
            online.open_title("enwiki".into(), "".into(), false),
            Err(LibraryError::InvalidInput)
        );
    }

    /// Opt-in: `FOUNDATION_LIVE_WIKIPEDIA=1 cargo test -p wiki-ffi
    /// online_https -- --ignored`. Searches and opens a real article over
    /// the operating system's verifier.
    #[test]
    #[ignore = "needs the Internet"]
    fn live_wikipedia_search_and_article() {
        if std::env::var_os("FOUNDATION_LIVE_WIKIPEDIA").is_none() {
            return;
        }
        let online = WikipediaOnline::new().unwrap();
        let hits = online.search("enwiki".into(), "Moon".into(), 5).unwrap();
        assert!(hits.iter().any(|hit| hit.title == "Moon"), "{hits:?}");
        let page = online
            .open_title("enwiki".into(), "Moon".into(), false)
            .unwrap()
            .unwrap();
        assert_eq!(page.title, "Moon");
        assert_eq!(page.base_url, "https://foundation.invalid/wiki/Moon");
        assert!(page.document.contains("live from Wikipedia"));
        assert!(page
            .document
            .contains("src=\"https://upload.wikimedia.org/"));
        assert!(!page.document.to_lowercase().contains("<script"));
        let by_id = online
            .open_page("enwiki".into(), page.page_id, true)
            .unwrap()
            .unwrap();
        assert_eq!(by_id.revision_id, page.revision_id);
        assert_eq!(
            online
                .open_title("enwiki".into(), "No such article zq9x7".into(), false)
                .unwrap(),
            None
        );
        println!(
            "Moon: page {} revision {}, {} bytes",
            page.page_id,
            page.revision_id,
            page.document.len()
        );
    }
}
