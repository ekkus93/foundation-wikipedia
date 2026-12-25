//! With Work offline on, the app's Rust entry points that reach a server
//! open no connection. The switch is one per process, so this is its own
//! test binary with one test.

use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use wiki_ffi::android::{discover_local_ai, set_work_offline, LocalAiError, LocalAiProtocol};
use wiki_ffi::pack_download::{
    fetch_api_json, fetch_small, Connector, DownloadError, HttpsUrl, Stream, CATALOG_URL,
};

/// Records the hosts asked for and connects to none.
#[derive(Default)]
struct Recording(AtomicUsize);

impl Connector for Recording {
    fn connect(
        &self,
        _host: &str,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Box<dyn Stream>, DownloadError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(DownloadError::Transport)
    }
}

#[test]
fn no_entry_point_connects_with_work_offline_on() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let connector = Arc::new(Recording::default());
    let api = HttpsUrl::parse("https://en.wikipedia.org/w/api.php?action=query").unwrap();

    set_work_offline(true);
    for protocol in [LocalAiProtocol::Ollama, LocalAiProtocol::OpenAiCompatible] {
        assert_eq!(
            discover_local_ai(protocol, endpoint.clone()).err(),
            Some(LocalAiError::WorkingOffline)
        );
    }
    assert!(fetch_small(&*connector, CATALOG_URL, 1024, &|| false).is_err());
    assert!(fetch_api_json(&*connector, &api, 1024, &|| false).is_err());
    std::thread::sleep(Duration::from_millis(150));
    assert!(listener.accept().is_err(), "nothing may reach the server");
    assert_eq!(connector.0.load(Ordering::SeqCst), 0);

    set_work_offline(false);
    assert!(fetch_small(&*connector, CATALOG_URL, 1024, &|| false).is_err());
    assert_eq!(connector.0.load(Ordering::SeqCst), 1);
}
