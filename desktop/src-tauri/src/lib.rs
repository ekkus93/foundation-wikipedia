//! Thin desktop Tauri adapter around the shared revision-safe Rust source API.
//! Host-only HTTPS transport uses system curl and never qualifies offline media.

mod data_migration;
mod hosted_ai_keys;
mod local_ai;
mod local_ai_profiles;
mod network_gate;
mod offline_packs;
mod pack_builder;
mod pack_chat;
mod saved_offline;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;
use wiki_model::ArticleKey;
use wiki_store::user_state::{UserState, UserStateError, MAX_LIVE_TITLE_BYTES};
use wiki_source::online_cache::OnlineRevisionCache;
use network_gate::NetworkGate;
use wiki_source::online_fetch::{
    fetch_page_id, fetch_page_id_with_cache, fetch_title, fetch_title_with_cache, FetchFailure,
    FetchOutcome, MediaWikiTransport,
};
use wiki_source::online_search::{fetch_search, SearchOutcome};
use wiki_source::online_selection::NetworkState;

/// Shared across desktop commands for this application process only. A cached
/// sanitized HTML preview is never an installed/offline-complete article.
#[derive(Clone, Default)]
struct DesktopOnlineCache(Arc<Mutex<OnlineRevisionCache>>, Arc<AtomicU64>, Arc<Mutex<Option<u64>>>);

/// Serialize privacy-sensitive writes with deletion and reject operations
/// queued before a privacy reset. The generation is captured at IPC entry,
/// not when a delayed blocking worker finally starts.
#[derive(Clone, Default)]
struct DesktopPersonalDataGate {
    lock: Arc<Mutex<()>>,
    generation: Arc<AtomicU64>,
    visit_generation: Arc<AtomicU64>,
}

impl DesktopPersonalDataGate {
    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn visit_generation(&self) -> u64 {
        self.visit_generation.load(Ordering::Acquire)
    }

    fn write<T>(
        &self,
        expected_generation: u64,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Personal reading data lock unavailable".to_owned())?;
        if self.generation() != expected_generation {
            return Err("Personal reading data was cleared; stale write rejected".to_owned());
        }
        action()
    }

    fn write_visit<T>(
        &self,
        expected_generation: u64,
        expected_visit_generation: u64,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.write(expected_generation, || {
            if self.visit_generation() != expected_visit_generation {
                return Err("Reading history was cleared; stale visit rejected".to_owned());
            }
            action()
        })
    }

    fn revoke_queued_visits<T>(
        &self,
        expected_generation: u64,
        action: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        // Check the personal-data epoch under the visit-writer lock. Stale
        // clear/disable requests must not revoke post-reset visits.
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Personal reading data lock unavailable".to_owned())?;
        if self.generation() != expected_generation {
            return Err("Personal reading data was cleared; stale write rejected".to_owned());
        }
        // Older visits either finished before this operation or will observe
        // the new epoch afterward. Bookmarks are unaffected.
        self.visit_generation.fetch_add(1, Ordering::AcqRel);
        action()
    }

    fn reset<T>(&self, action: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        // Invalidate queued workers before waiting for any active write.
        // A worker already holding the lock finishes before deletion begins.
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.visit_generation.fetch_add(1, Ordering::AcqRel);
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Personal reading data lock unavailable".to_owned())?;
        action()
    }
}

/// Avoid serializing independent HTTP operations behind the cache lock. If a
/// concurrent request owns the lock (or it was poisoned), use the uncached
/// revision-safe path. An offline command never inspects the online cache.
fn fetch_title_preview<T: MediaWikiTransport>(
    client: &mut T,
    project: &str,
    title: &str,
    network: NetworkState,
    cache: &DesktopOnlineCache,
    expected_generation: u64,
) -> Result<FetchOutcome, FetchFailure<T::Error>> {
    if network == NetworkState::Offline {
        return fetch_title(client, project, title, network);
    }
    // Requests queued before a privacy reset may start afterward. Never let
    // an older generation refill the cleared in-memory HTML cache.
    if cache.1.load(Ordering::Acquire) != expected_generation {
        return fetch_title(client, project, title, network);
    }
    match cache.0.try_lock() {
        Ok(mut locked) if cache.1.load(Ordering::Acquire) == expected_generation => {
            fetch_title_with_cache(client, project, title, network, &[], &mut locked)
        }
        _ => fetch_title(client, project, title, network),
    }
}

fn fetch_page_preview<T: MediaWikiTransport>(
    client: &mut T,
    project: &str,
    page_id: u64,
    network: NetworkState,
    cache: &DesktopOnlineCache,
    expected_generation: u64,
) -> Result<FetchOutcome, FetchFailure<T::Error>> {
    if network == NetworkState::Offline {
        return fetch_page_id(client, project, page_id, network);
    }
    if cache.1.load(Ordering::Acquire) != expected_generation {
        return fetch_page_id(client, project, page_id, network);
    }
    match cache.0.try_lock() {
        Ok(mut locked) if cache.1.load(Ordering::Acquire) == expected_generation => {
            fetch_page_id_with_cache(client, project, page_id, network, &[], &mut locked)
        }
        _ => fetch_page_id(client, project, page_id, network),
    }
}

/// Increment generation before locking: an old queued request cannot refill
/// the erased cache even if its worker begins after the reset completes.
fn clear_online_preview_cache(cache: &DesktopOnlineCache) -> Result<(), String> {
    cache.1.fetch_add(1, Ordering::AcqRel);
    let mut locked = cache.0.lock().map_err(|_| "Cannot clear online preview cache")?;
    *locked = OnlineRevisionCache::default();
    Ok(())
}

/// On desktop focus, reconcile another process's durable privacy epoch with
/// this process's in-memory HTML preview cache. The cache generation fence
/// prevents queued pre-reset network workers from refilling the old cache.
fn reconcile_preview_cache_generation(
    cache: &DesktopOnlineCache,
    durable_generation: u64,
) -> Result<(), String> {
    let mut seen = cache.2.lock().map_err(|_| "Cannot inspect privacy cache generation")?;
    // Concurrent IPC workers can finish out of order. A stale snapshot
    // must never roll back the observed epoch or clear newer cached content.
    if seen.is_some_and(|previous| durable_generation <= previous) {
        return Ok(());
    }
    if seen.is_some() {
        clear_online_preview_cache(cache)?;
    }
    *seen = Some(durable_generation);
    Ok(())
}

/// Search results are navigation identities only, never AI evidence.
#[tauri::command]
async fn search_wikipedia(
    query: String,
    project: String,
    offline: bool,
    gate: tauri::State<'_, NetworkGate>,
) -> Result<Vec<(u64, String)>, String> {
    // A request that can reach the network is registered with the gate, so
    // switching Work offline on stops it (and drops its late result).
    let request = if offline { None } else { Some(gate.begin_plain()?) };
    tauri::async_runtime::spawn_blocking(move || {
        let mut client = gated_transport(request.as_ref());
        let result = (|| {
        let network = if offline { NetworkState::Offline } else { NetworkState::Online };
        let outcome = fetch_search(&mut client, &project, &query, 10, network)
            .map_err(|error| format!("Wikipedia search failed: {error:?}"))?;
        match outcome {
            SearchOutcome::Results(hits) => Ok(hits
                .into_iter()
                .map(|hit| (hit.key.page_id, hit.title))
                .collect()),
            SearchOutcome::OfflineNeedsLocalIndex => {
                Err("Offline search requires an installed local index; no network request was made".to_owned())
            }
            // The desktop adapter has not yet been wired to a verified local catalog.
            // Never present an offline result without its required media objects.
            SearchOutcome::LocalResults(_) => {
                Err("Offline search integration is not yet available".to_owned())
            }
        }
        })();
        deliver(request.as_ref(), result)
    })
    .await
    .map_err(|_| "Wikipedia search worker stopped".to_owned())?
}

/// The transport for a request: it stops when the request is cancelled.
fn gated_transport(request: Option<&network_gate::Request>) -> wiki_source::online_curl::CurlTransport {
    request.map_or_else(wiki_source::online_curl::CurlTransport::new, network_gate::Request::transport)
}

/// A result only reaches the reader if Work offline stayed off meanwhile.
fn deliver<T>(request: Option<&network_gate::Request>, result: Result<T, String>) -> Result<T, String> {
    match request {
        Some(request) => request.deliver(result),
        None => result,
    }
}

/// Return sanitized HTML tied to the exact Wikimedia page and revision.
/// This is an online-only, text-preview bridge, not an offline-ready article.
#[tauri::command]
async fn open_wikipedia_title(
    title: String,
    project: String,
    offline: bool,
    cache: tauri::State<'_, DesktopOnlineCache>,
    gate: tauri::State<'_, NetworkGate>,
) -> Result<(u64, u64, String, String, bool), String> {
    let request = if offline { None } else { Some(gate.begin_plain()?) };
    let generation = cache.1.load(Ordering::Acquire);
    let cache = (*cache).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut client = gated_transport(request.as_ref());
        let network = if offline { NetworkState::Offline } else { NetworkState::Online };
        let result = fetch_title_preview(&mut client, &project, &title, network, &cache, generation)
            .map_err(|error| format!("Wikipedia article fetch failed: {error:?}"))
            .and_then(preview_response);
        deliver(request.as_ref(), result)
    })
    .await
    .map_err(|_| "Wikipedia article worker stopped".to_owned())?
}

/// Convert only authenticated, exact-revision rendered HTML into the preview DTO.
/// The last field says whether the HTML is the temporary copy (reused after
/// a fresh check that it is still the current revision).
fn preview_response(outcome: FetchOutcome) -> Result<(u64, u64, String, String, bool), String> {
    let (article, cached) = match outcome {
        FetchOutcome::Rendered(article) => (article, false),
        FetchOutcome::CachedOnline(article) => (article, true),
        FetchOutcome::MissingOffline => {
            return Err("Article is not installed for offline reading; no network request was made".to_owned())
        }
        _ => return Err("No current online article is available".to_owned()),
    };
    Ok((
        article.revision.key.page_id,
        article.revision.revision_id,
        article.revision.title,
        article.html,
        cached,
    ))
}

/// Search hits carry page IDs. Re-resolving their mutable titles can select
/// a different article between search and click, so open the stable ID instead.
#[tauri::command]
async fn open_wikipedia_page(
    page_id: u64,
    project: String,
    offline: bool,
    cache: tauri::State<'_, DesktopOnlineCache>,
    gate: tauri::State<'_, NetworkGate>,
) -> Result<(u64, u64, String, String, bool), String> {
    let request = if offline { None } else { Some(gate.begin_plain()?) };
    let generation = cache.1.load(Ordering::Acquire);
    let cache = (*cache).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut client = gated_transport(request.as_ref());
        let network = if offline { NetworkState::Offline } else { NetworkState::Online };
        let result = fetch_page_preview(&mut client, &project, page_id, network, &cache, generation)
            .map_err(|error| format!("Wikipedia article fetch failed: {error:?}"))
            .and_then(preview_response);
        deliver(request.as_ref(), result)
    })
    .await
    .map_err(|_| "Wikipedia article worker stopped".to_owned())?
}


/// DUI-001 external-browser policy: only a short, printable `http(s)` URL
/// with a host and no credentials is handed to the system browser, and the
/// reader calls this only after the user confirmed that exact URL.
/// SEC-001: hosts on this computer or its local network. A Wikipedia
/// article has no reason to link there, and one click on such a link could
/// send a request to a router, printer or other device: IP literals in any
/// spelling (dotted, decimal or hex IPv4; bracketed IPv6), `localhost` and
/// local-only names.
fn local_network_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.starts_with('[') {
        return true;
    }
    let numeric = !host.is_empty()
        && host.split('.').all(|label| {
            let hex = label
                .strip_prefix("0x")
                .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
            hex || (!label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()))
        });
    numeric
        || host == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|suffix| host.ends_with(suffix))
}

fn external_link_allowed(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if authority.starts_with('[') {
        authority
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    url.len() <= 2048
        && !authority.is_empty()
        && !authority.contains('@')
        && !local_network_host(host)
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b'<' | b'>' | b'`'))
}

#[tauri::command]
fn open_external_link(url: String) -> Result<(), String> {
    if !external_link_allowed(&url) {
        return Err("Only web links can be opened".to_owned());
    }
    open::that_detached(&url).map_err(|_| "Cannot open the web browser".to_owned())
}

/// What the in-app player needs for one "Play online" link (MOBPACK-003).
#[derive(serde::Serialize)]
struct AvStreamInfo {
    title: String,
    video: bool,
    candidates: Vec<String>,
}

fn av_stream_info(url: &str) -> Option<AvStreamInfo> {
    use wiki_source::av_stream::{candidates, from_commons_page, StreamOrder};
    let file = from_commons_page(url)?;
    Some(AvStreamInfo {
        title: file.title(),
        video: file.video,
        candidates: candidates(&file, StreamOrder::Desktop),
    })
}

/// Stream addresses for a Commons audio or video page link, or `None` for
/// any other link. Works the addresses out only; nothing is fetched here.
#[tauri::command]
fn av_stream(url: String) -> Option<AvStreamInfo> {
    av_stream_info(&url)
}

fn open_private_bookmark_store(app: &tauri::AppHandle) -> Result<UserState, String> {
    let base = app.path().app_data_dir()
        .map_err(|_| "Cannot find the app data directory")?;
    std::fs::create_dir_all(&base)
        .map_err(|_| "Cannot create the app data directory")?;
    let private = base.join("reader-state");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        match std::fs::DirBuilder::new().mode(0o700).create(&private) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("Cannot create private reader state".into()),
        }
        let metadata = std::fs::symlink_metadata(&private)
            .map_err(|_| "Cannot inspect private reader state")?;
        if !metadata.is_dir() || metadata.file_type().is_symlink()
            || metadata.permissions().mode() & 0o077 != 0
        {
            return Err("Reader state directory is not private".into());
        }
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(&private)
            .map_err(|_| "Cannot create private reader state")?;
        let metadata = std::fs::symlink_metadata(&private)
            .map_err(|_| "Cannot inspect private reader state")?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("Reader state directory is unsafe".into());
        }
    }
    let database = private.join("user-state.sqlite");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        match std::fs::OpenOptions::new()
            .write(true).create_new(true).mode(0o600).open(&database)
        {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("Cannot initialize private bookmark database".into()),
        }
        let metadata = std::fs::symlink_metadata(&database)
            .map_err(|_| "Cannot inspect bookmark database")?;
        if !metadata.is_file() || metadata.file_type().is_symlink()
            || metadata.nlink() != 1
        {
            return Err("Bookmark database path is unsafe".into());
        }
    }
    #[cfg(not(unix))]
    if let Ok(metadata) = std::fs::symlink_metadata(&database) {
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("Bookmark database path is unsafe".into());
        }
    }
    UserState::open(&database).map_err(|_| "Cannot open bookmark database".to_owned())
}

/// Capture the cross-process SQLite epoch at IPC entry, before a queued
/// blocking worker can run after another application process resets state.
fn capture_persistent_generation(app: &tauri::AppHandle) -> Result<u64, String> {
    open_private_bookmark_store(app)?
        .personal_generation()
        .map_err(|_| "Cannot read personal data generation".to_owned())
}

/// Return a canonical decimal string: SQLite generations can exceed the
/// JavaScript safe-integer range. Also invalidate any preview cache retained
/// by this process when another process advanced the durable generation.
#[tauri::command]
async fn sync_reader_privacy_generation(
    app: tauri::AppHandle,
    cache: tauri::State<'_, DesktopOnlineCache>,
) -> Result<String, String> {
    let cache = (*cache).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let generation = capture_persistent_generation(&app)?;
        reconcile_preview_cache_generation(&cache, generation)?;
        Ok(generation.to_string())
    })
    .await
    .map_err(|_| "Privacy generation worker stopped".to_owned())?
}

/// Refuse to return private rows from an IPC request started before another
/// process revoked history consent or cleared personal data. Recheck after
/// reading because a second SQLite handle can reset state during the query.
fn read_personal_data_for_generation<T>(
    state: &UserState,
    generation: u64,
    read: impl FnOnce() -> Result<T, UserStateError>,
) -> Result<T, UserStateError> {
    if state.personal_generation()? != generation {
        return Err(UserStateError::InvalidValue);
    }
    let result = read()?;
    if state.personal_generation()? != generation {
        return Err(UserStateError::InvalidValue);
    }
    Ok(result)
}

/// Read only private chat thread IDs for this exact article revision.
/// Capture the durable privacy generation before scheduling any worker.
fn reader_chat_thread_rows(
    state: &UserState,
    key: &ArticleKey,
    revision_id: u64,
    generation: u64,
) -> Result<Vec<i64>, UserStateError> {
    read_personal_data_for_generation(state, generation, || {
        state.list_chat_threads(key, revision_id, 50)
    })
}

/// Return validated complete pairs, never a fragment or untrusted citation DTO.
/// Saved text is plain text; the UI must not infer citation authority from it.
fn reader_chat_exchange_rows(
    state: &UserState,
    key: &ArticleKey,
    revision_id: u64,
    thread_id: i64,
    generation: u64,
) -> Result<Vec<(i64, i64, String, String)>, UserStateError> {
    read_personal_data_for_generation(state, generation, || {
        state
            .recent_chat_exchanges(key, revision_id, thread_id, 20)
            .map(|exchanges| {
                exchanges
                    .into_iter()
                    .map(|exchange| {
                        (
                            exchange.question.id,
                            exchange.answer.id,
                            exchange.question.content,
                            exchange.answer.content,
                        )
                    })
                    .collect()
            })
    })
}

#[tauri::command]
async fn list_reader_chat_threads(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
    revision_id: u64,
) -> Result<Vec<i64>, String> {
    let generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = open_private_bookmark_store(&app)?;
        let key = ArticleKey { project, page_id };
        reader_chat_thread_rows(&state, &key, revision_id, generation)
            .map_err(|_| "Cannot read revision-scoped chat threads".to_owned())
    })
    .await
    .map_err(|_| "Chat history worker stopped".to_owned())?
}

#[tauri::command]
async fn read_reader_chat_exchanges(
    app: tauri::AppHandle,
    project: String,
    page_id: u64,
    revision_id: u64,
    thread_id: i64,
) -> Result<Vec<(i64, i64, String, String)>, String> {
    let generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let state = open_private_bookmark_store(&app)?;
        let key = ArticleKey { project, page_id };
        reader_chat_exchange_rows(&state, &key, revision_id, thread_id, generation)
            .map_err(|_| "Cannot read complete revision-scoped chat exchanges".to_owned())
    })
    .await
    .map_err(|_| "Chat history worker stopped".to_owned())?
}

/// Delete only the requested exact-revision thread and its cascading messages.
fn delete_reader_chat_thread_row(
    state: &UserState,
    key: &ArticleKey,
    revision_id: u64,
    thread_id: i64,
    generation: u64,
) -> Result<bool, UserStateError> {
    state.delete_chat_thread_for_generation(generation, key, revision_id, thread_id)
}

#[tauri::command]
async fn delete_reader_chat_thread(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
    project: String,
    page_id: u64,
    revision_id: u64,
    thread_id: i64,
) -> Result<bool, String> {
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    let gate = gate.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            let key = ArticleKey { project, page_id };
            delete_reader_chat_thread_row(&state, &key, revision_id, thread_id, persistent_generation)
                .map_err(|_| "Cannot delete exact-revision chat thread".to_owned())
        })
    })
    .await
    .map_err(|_| "Chat deletion worker stopped".to_owned())?
}

/// The title shown for a saved page, kept so the saved list can name it without
/// any pack or network lookup. A title that is empty, too long or holds a NUL
/// is not kept: the page is still saved and listed by its page ID.
fn saved_title(title: Option<&str>) -> Option<&str> {
    title.filter(|title| {
        !title.is_empty() && title.len() <= MAX_LIVE_TITLE_BYTES && !title.contains('\0')
    })
}

fn toggle_saved_bookmark(
    state: &UserState,
    key: &ArticleKey,
    revision_id: u64,
    persistent_generation: u64,
    title: Option<&str>,
) -> Result<bool, UserStateError> {
    key.validate().map_err(|_| UserStateError::InvalidValue)?;
    if revision_id == 0 || revision_id > i64::MAX as u64
        || state.personal_generation()? != persistent_generation
    {
        return Err(UserStateError::InvalidValue);
    }
    let saved = if state.bookmark(key)?.is_some() {
        // Atomic generation predicate also protects the read/write gap when
        // another process resets personal data after the bookmark lookup.
        if !state.remove_bookmark_for_generation(persistent_generation, key)? {
            return Err(UserStateError::InvalidValue);
        }
        false
    } else {
        // Empty anchor means page-level bookmark; it is not an AI citation.
        let saved = match saved_title(title) {
            Some(title) => state.set_live_bookmark_for_generation(
                persistent_generation, key, revision_id, title,
            )?,
            None => state.set_bookmark_for_generation(persistent_generation, key, revision_id, "")?,
        };
        if !saved {
            return Err(UserStateError::InvalidValue);
        }
        true
    };
    if state.personal_generation()? != persistent_generation {
        return Err(UserStateError::InvalidValue);
    }
    Ok(saved)
}

/// Bookmark an exact page identity without saving text or media for offline use.
/// Bookmark rows live in a private SQLite database, separate from pack content.
#[tauri::command]
async fn toggle_reader_bookmark(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
    project: String,
    page_id: u64,
    revision_id: u64,
    title: Option<String>,
) -> Result<bool, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            let key = ArticleKey { project, page_id };
            toggle_saved_bookmark(&state, &key, revision_id, persistent_generation, title.as_deref())
                .map_err(|_| "Invalid bookmark identity or stale privacy generation".to_owned())
        })
    })
    .await
    .map_err(|_| "Bookmark worker stopped".to_owned())?
}


/// `(project, page_id, revision_id, saved_at, title)`; `saved_at` is Unix
/// seconds (UTC), or `None` for a bookmark saved before dates were kept;
/// `title` is `None` for a bookmark saved before titles were kept.
type BookmarkRow = (String, u64, u64, Option<i64>, Option<String>);

/// `(project, page_id, revision_id, visited_at, title)`.
type VisitRow = (String, u64, u64, i64, Option<String>);

fn saved_bookmark_rows(state: &UserState) -> Result<Vec<BookmarkRow>, UserStateError> {
    Ok(state
        .list_bookmarks(100)?
        .into_iter()
        .map(|item| (item.key.project, item.key.page_id, item.revision_id, item.saved_at, item.live_title))
        .collect())
}

/// Retrieve bounded saved identities only; no article HTML or offline media.
#[tauri::command]
async fn list_reader_bookmarks(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<Vec<BookmarkRow>, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            read_personal_data_for_generation(&state, persistent_generation, || {
                saved_bookmark_rows(&state)
            }).map_err(|_| "Cannot read saved page identities or stale privacy generation".to_owned())
        })
    })
    .await
    .map_err(|_| "Bookmark reader stopped".to_owned())?
}

/// Remove a bookmark without deleting an installed pack or cached media.
#[tauri::command]
async fn remove_reader_bookmark(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
    project: String,
    page_id: u64,
) -> Result<bool, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            let key = ArticleKey { project, page_id };
            let removed = state.remove_bookmark_for_generation(persistent_generation, &key)
                .map_err(|_| "Cannot remove bookmark identity".to_owned())?;
            if state.personal_generation().map_err(|_| "Cannot check privacy generation")?
                != persistent_generation
            {
                return Err("Stale bookmark removal rejected".to_owned());
            }
            Ok(removed)
        })
    })
    .await
    .map_err(|_| "Bookmark removal worker stopped".to_owned())?
}

/// Erase personal reading activity in one SQLite transaction without touching
/// pack ownership, builder jobs or ordinary settings. The UI requires an explicit
/// second confirmation before invoking this destructive operation.
#[tauri::command]
async fn clear_reader_personal_data(
    app: tauri::AppHandle,
    cache: tauri::State<'_, DesktopOnlineCache>,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<(), String> {
    let cache = (*cache).clone();
    let gate = (*gate).clone();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.reset(|| {
            let mut state = open_private_bookmark_store(&app)?;
            let cleared = state.clear_personal_reading_data_for_generation(persistent_generation)
                .map_err(|_| "Cannot clear personal reading data".to_owned())?;
            if !cleared {
                return Err("Stale personal data clear rejected".to_owned());
            }
            clear_online_preview_cache(&cache)
        })
    })
    .await
    .map_err(|_| "Personal reading data worker stopped".to_owned())?
}


fn reader_history_rows(state: &UserState) -> Result<Vec<VisitRow>, UserStateError> {
    Ok(state.recent_history(50)?.into_iter()
        .map(|entry| (entry.key.project, entry.key.page_id, entry.revision_id, entry.visited_at, entry.live_title))
        .collect())
}

/// One generation-checked panel response prevents separate bookmark, consent
/// and visit IPC calls from returning a mixed pre-/post-deletion snapshot.
type SavedPanelRows = (Vec<BookmarkRow>, bool, Vec<VisitRow>);

fn saved_panel_rows(state: &UserState, generation: u64) -> Result<SavedPanelRows, UserStateError> {
    let (bookmarks, consent, visits) = state.saved_panel_snapshot_for_generation(generation)?;
    Ok((
        bookmarks.into_iter()
            .map(|item| (item.key.project, item.key.page_id, item.revision_id, item.saved_at, item.live_title))
            .collect(),
        consent,
        visits.into_iter()
            .map(|item| (item.key.project, item.key.page_id, item.revision_id, item.visited_at, item.live_title))
            .collect(),
    ))
}

#[tauri::command]
async fn read_reader_saved_panel(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<SavedPanelRows, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            saved_panel_rows(&state, persistent_generation)
                .map_err(|_| "Cannot load saved content or stale privacy generation".to_owned())
        })
    })
    .await
    .map_err(|_| "Saved content worker stopped".to_owned())?
}

/// Visit storage is strictly opt-in and records only an exact verified article
/// identity following a user-initiated successful navigation. No HTML is stored.
#[tauri::command]
async fn record_reader_visit(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
    project: String,
    page_id: u64,
    revision_id: u64,
    title: Option<String>,
) -> Result<bool, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let visit_generation = gate.visit_generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write_visit(generation, visit_generation, || {
            let state = open_private_bookmark_store(&app)?;
            let key = ArticleKey { project, page_id };
            let seconds = SystemTime::now().duration_since(UNIX_EPOCH)
                .map_err(|_| "System clock is invalid")?.as_secs();
            let timestamp = i64::try_from(seconds).map_err(|_| "System clock is invalid")?;
            let recorded = match saved_title(title.as_deref()) {
                Some(title) => state.record_live_visit_for_generation(
                    persistent_generation, &key, revision_id, timestamp, title,
                ),
                None => state.record_visit_for_generation(
                    persistent_generation, &key, revision_id, timestamp,
                ),
            }.map_err(|_| "Cannot record reading history".to_owned())?;
            if state.personal_generation().map_err(|_| "Cannot check privacy generation")?
                != persistent_generation
            {
                return Err("Stale history visit rejected".to_owned());
            }
            Ok(recorded)
        })
    })
    .await
    .map_err(|_| "Reading history worker stopped".to_owned())?
}

#[tauri::command]
async fn reader_history_enabled(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<bool, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            read_personal_data_for_generation(&state, persistent_generation, || {
                state.history_enabled()
            }).map_err(|_| "Cannot read history preference or stale privacy generation".to_owned())
        })
    })
    .await
    .map_err(|_| "History preference worker stopped".to_owned())?
}

#[tauri::command]
async fn set_reader_history_enabled(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
    enabled: bool,
) -> Result<(), String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let update = || {
            let mut state = open_private_bookmark_store(&app)?;
            let updated = state
                .set_history_enabled_for_generation(persistent_generation, enabled)
                .map_err(|_| "Cannot save history preference".to_owned())?;
            if !updated {
                return Err("Stale history preference update rejected".to_owned());
            }
            Ok(())
        };
        if enabled {
            gate.write(generation, update)
        } else {
            // Revoking consent fences visits from this and other processes,
            // including requests replayed after another process opts back in.
            gate.revoke_queued_visits(generation, update)
        }
    })
    .await
    .map_err(|_| "History preference worker stopped".to_owned())?
}

#[tauri::command]
async fn list_reader_history(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<Vec<VisitRow>, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.write(generation, || {
            let state = open_private_bookmark_store(&app)?;
            read_personal_data_for_generation(&state, persistent_generation, || {
                reader_history_rows(&state)
            }).map_err(|_| "Cannot load reading history or stale privacy generation".to_owned())
        })
    })
    .await
    .map_err(|_| "Reading history worker stopped".to_owned())?
}

#[tauri::command]
async fn clear_reader_history(
    app: tauri::AppHandle,
    gate: tauri::State<'_, DesktopPersonalDataGate>,
) -> Result<usize, String> {
    let gate = (*gate).clone();
    let generation = gate.generation();
    let persistent_generation = capture_persistent_generation(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        gate.revoke_queued_visits(generation, || {
            let mut state = open_private_bookmark_store(&app)?;
            state.clear_history_for_generation(persistent_generation)
                .map_err(|_| "Cannot clear reading history".to_owned())?
                .ok_or_else(|| "Stale history clear rejected".to_owned())
        })
    })
    .await
    .map_err(|_| "Reading history worker stopped".to_owned())?
}

fn validated_reader_theme(state: &UserState) -> Result<Option<String>, UserStateError> {
    match state.setting("reading.theme")? {
        None => Ok(None),
        Some(value) if matches!(value.as_str(), "system" | "light" | "dark") => Ok(Some(value)),
        _ => Err(UserStateError::InvalidValue),
    }
}

/// Persist non-secret appearance settings in the same private user-state DB.
#[tauri::command]
async fn read_reader_theme(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = open_private_bookmark_store(&app)?;
        validated_reader_theme(&state).map_err(|_| "Invalid saved appearance preference".to_owned())
    })
    .await
    .map_err(|_| "Appearance preference worker stopped".to_owned())?
}

#[tauri::command]
async fn set_reader_theme(app: tauri::AppHandle, theme: String) -> Result<(), String> {
    if !matches!(theme.as_str(), "system" | "light" | "dark") {
        return Err("Unsupported appearance preference".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        open_private_bookmark_store(&app)?.set_setting("reading.theme", &theme)
            .map_err(|_| "Cannot save appearance preference".to_owned())
    })
    .await
    .map_err(|_| "Appearance preference worker stopped".to_owned())?
}


fn validated_reader_layout(state: &UserState) -> Result<(String, String), UserStateError> {
    let text_size = state.setting("reading.text_size")?
        .unwrap_or_else(|| "standard".to_owned());
    let reading_width = state.setting("reading.width")?
        .unwrap_or_else(|| "standard".to_owned());
    if !matches!(text_size.as_str(), "small" | "standard" | "large")
        || !matches!(reading_width.as_str(), "narrow" | "standard" | "wide")
    {
        return Err(UserStateError::InvalidValue);
    }
    Ok((text_size, reading_width))
}

/// These preferences only affect app-controlled presentation, never untrusted
/// article HTML, and contain no provider credentials or personal article data.
#[tauri::command]

async fn read_reader_layout(app: tauri::AppHandle) -> Result<(String, String), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = open_private_bookmark_store(&app)?;
        validated_reader_layout(&state)
            .map_err(|_| "Invalid saved reading layout".to_owned())
    })
    .await
    .map_err(|_| "Reading layout worker stopped".to_owned())?
}

#[tauri::command]
async fn set_reader_text_size(app: tauri::AppHandle, text_size: String) -> Result<(), String> {
    if !matches!(text_size.as_str(), "small" | "standard" | "large") {
        return Err("Unsupported reading text size".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        open_private_bookmark_store(&app)?.set_setting("reading.text_size", &text_size)
            .map_err(|_| "Cannot save reading text size".to_owned())
    })
    .await
    .map_err(|_| "Reading text size worker stopped".to_owned())?
}

#[tauri::command]
async fn set_reader_width(app: tauri::AppHandle, reading_width: String) -> Result<(), String> {
    if !matches!(reading_width.as_str(), "narrow" | "standard" | "wide") {
        return Err("Unsupported reading width".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || {
        open_private_bookmark_store(&app)?.set_setting("reading.width", &reading_width)
            .map_err(|_| "Cannot save reading width".to_owned())
    })
    .await
    .map_err(|_| "Reading width worker stopped".to_owned())?
}

#[cfg(test)]
mod online_preview_cache_tests {
    use super::*;
    use std::collections::VecDeque;

    const METADATA: &str = r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics","revisions":[{"revid":333,"timestamp":"2026-10-13T10:45:00Z"}]}]}}"#;
    const RENDERED: &str =
        r#"{"parse":{"pageid":42,"revid":333,"title":"Physics","text":"<p>Physics</p>"}}"#;
    const TITLE: &str =
        r#"{"query":{"pages":[{"pageid":42,"ns":0,"title":"Physics"}]}}"#;

    #[derive(Default)]
    struct FakeTransport {
        responses: VecDeque<Vec<u8>>,
        calls: usize,
    }

    impl MediaWikiTransport for FakeTransport {
        type Error = &'static str;

        fn get(&mut self, _url: &str, _max_bytes: usize) -> Result<Vec<u8>, Self::Error> {
            self.calls += 1;
            self.responses.pop_front().ok_or("unexpected HTTP request")
        }
    }

    #[test]
    fn online_search_makes_no_request_while_work_offline_is_on() {
        // A response is queued so a request would be answered, not refused.
        let mut transport = FakeTransport::default();
        transport.responses.push_back(br#"{"query":{"search":[]}}"#.to_vec());
        let outcome = fetch_search(&mut transport, "enwiki", "physics", 10, NetworkState::Offline);
        assert!(matches!(outcome, Ok(SearchOutcome::OfflineNeedsLocalIndex)));
        assert_eq!(transport.calls, 0);
        assert_eq!(transport.responses.len(), 1);
    }

    #[test]
    fn desktop_page_and_title_share_revision_pinned_html_but_not_metadata() {
        let cache = DesktopOnlineCache::default();
        let another_command = cache.clone();
        let mut transport = FakeTransport::default();
        transport.responses.extend([
            METADATA.as_bytes().to_vec(),
            RENDERED.as_bytes().to_vec(),
        ]);
        let first = fetch_page_preview(
            &mut transport,
            "enwiki",
            42,
            NetworkState::Online,
            &cache,
            cache.1.load(Ordering::Acquire),
        )
        .unwrap();
        assert_eq!(transport.calls, 2);

        // A different Tauri command shares the in-process cache but still
        // resolves the title and current revision from the network.
        transport.responses.extend([
            TITLE.as_bytes().to_vec(),
            METADATA.as_bytes().to_vec(),
        ]);
        let second = fetch_title_preview(
            &mut transport,
            "enwiki",
            "Physics",
            NetworkState::Online,
            &another_command,
            another_command.1.load(Ordering::Acquire),
        )
        .unwrap();
        // The same exact revision, now labelled as the temporary copy.
        let FetchOutcome::Rendered(fetched) = first.clone() else {
            panic!("first open fetches the HTML");
        };
        assert_eq!(second, FetchOutcome::CachedOnline(fetched));
        assert_eq!(transport.calls, 4);
        assert_eq!(cache.0.lock().unwrap().len(), 1);

        // An offline request must not consume cached online HTML or call HTTP.
        assert_eq!(
            fetch_page_preview(
                &mut transport,
                "enwiki",
                42,
                NetworkState::Offline,
                &cache,
                cache.1.load(Ordering::Acquire),
            ),
            Ok(FetchOutcome::MissingOffline)
        );
        assert_eq!(
            fetch_title_preview(
                &mut transport,
                "enwiki",
                "Physics",
                NetworkState::Offline,
                &cache,
                cache.1.load(Ordering::Acquire),
            ),
            Ok(FetchOutcome::MissingOffline)
        );
        assert_eq!(transport.calls, 4);

        // Privacy reset drops recently opened page identities from RAM too.
        clear_online_preview_cache(&cache).unwrap();
        assert!(another_command.0.lock().unwrap().is_empty());
        // A queued old request can return an online preview but cannot
        // repopulate RAM after the explicit privacy reset.
        let stale_generation = cache.1.load(Ordering::Acquire).saturating_sub(1);
        transport.responses.extend([
            METADATA.as_bytes().to_vec(),
            RENDERED.as_bytes().to_vec(),
        ]);
        assert!(matches!(
            fetch_page_preview(
                &mut transport,
                "enwiki",
                42,
                NetworkState::Online,
                &cache,
                stale_generation,
            ),
            Ok(FetchOutcome::Rendered(_))
        ));
        assert!(cache.0.lock().unwrap().is_empty());
        transport.responses.extend([
            METADATA.as_bytes().to_vec(),
            RENDERED.as_bytes().to_vec(),
        ]);
        assert_eq!(
            fetch_page_preview(
                &mut transport,
                "enwiki",
                42,
                NetworkState::Online,
                &cache,
                cache.1.load(Ordering::Acquire),
            ),
            Ok(first)
        );
        assert_eq!(transport.calls, 8);
    }

    #[test]
    fn concurrent_cache_ownership_falls_back_without_waiting_or_reusing_html() {
        let cache = DesktopOnlineCache::default();
        let held = cache.0.lock().unwrap();
        let mut transport = FakeTransport::default();
        transport.responses.extend([
            METADATA.as_bytes().to_vec(),
            RENDERED.as_bytes().to_vec(),
        ]);
        assert!(matches!(
            fetch_page_preview(
                &mut transport,
                "enwiki",
                42,
                NetworkState::Online,
                &cache,
                cache.1.load(Ordering::Acquire),
            ),
            Ok(FetchOutcome::Rendered(_))
        ));
        assert_eq!(transport.calls, 2);
        assert!(held.is_empty());
    }
}

#[cfg(test)]
mod privacy_cache_generation_tests {
    use super::*;

    #[test]
    fn cross_process_generation_change_invalidates_cached_previews_once() {
        let cache = DesktopOnlineCache::default();
        reconcile_preview_cache_generation(&cache, 0).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 0);
        reconcile_preview_cache_generation(&cache, 0).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 0);
        reconcile_preview_cache_generation(&cache, 1).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 1);
        reconcile_preview_cache_generation(&cache, 1).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 1);
        reconcile_preview_cache_generation(&cache, 2).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 2);
        // A slower worker captured the old generation before another worker
        // observed generation 2. It must not invalidate the newer cache.
        reconcile_preview_cache_generation(&cache, 1).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 2);
        reconcile_preview_cache_generation(&cache, 2).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 2);
        reconcile_preview_cache_generation(&cache, 3).unwrap();
        assert_eq!(cache.1.load(Ordering::Acquire), 3);
    }
}

#[cfg(test)]
mod bookmark_tests {
    use super::*;

    #[test]
    fn desktop_chat_history_reads_are_revision_scoped_and_privacy_fenced() {
        let mut state = UserState::in_memory().unwrap();
        let key = ArticleKey {
            project: "enwiki".to_owned(),
            page_id: 42,
        };
        let generation = state.personal_generation().unwrap();
        let thread = state
            .create_chat_thread_for_generation(generation, &key, 333)
            .unwrap()
            .unwrap();
        let (question_id, answer_id) = state
            .append_chat_exchange_for_generation(
                generation,
                &key,
                333,
                thread,
                "What is gravity?",
                "Gravity attracts mass.",
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            reader_chat_thread_rows(&state, &key, 333, generation).unwrap(),
            vec![thread]
        );
        assert_eq!(
            reader_chat_exchange_rows(&state, &key, 333, thread, generation).unwrap(),
            vec![(
                question_id,
                answer_id,
                "What is gravity?".to_owned(),
                "Gravity attracts mass.".to_owned(),
            )]
        );
        assert!(reader_chat_thread_rows(&state, &key, 334, generation)
            .unwrap()
            .is_empty());
        assert!(matches!(
            reader_chat_exchange_rows(&state, &key, 334, thread, generation),
            Err(UserStateError::InvalidValue)
        ));
        state.clear_personal_reading_data().unwrap();
        assert!(matches!(
            reader_chat_thread_rows(&state, &key, 333, generation),
            Err(UserStateError::InvalidValue)
        ));
        assert!(matches!(
            reader_chat_exchange_rows(&state, &key, 333, thread, generation),
            Err(UserStateError::InvalidValue)
        ));
    }

    #[test]
    fn desktop_chat_thread_delete_is_exact_revision_and_generation_scoped() {
        let mut state = UserState::in_memory().unwrap();
        let key = ArticleKey { project: "enwiki".to_owned(), page_id: 42 };
        let other = ArticleKey { project: "enwiki".to_owned(), page_id: 43 };
        let generation = state.personal_generation().unwrap();
        let target = state.create_chat_thread_for_generation(generation, &key, 333).unwrap().unwrap();
        let kept = state.create_chat_thread_for_generation(generation, &other, 333).unwrap().unwrap();
        state.append_chat_exchange_for_generation(generation, &key, 333, target, "Question", "Answer").unwrap();
        assert!(!delete_reader_chat_thread_row(&state, &key, 334, target, generation).unwrap());
        assert!(!delete_reader_chat_thread_row(&state, &other, 333, target, generation).unwrap());
        assert!(delete_reader_chat_thread_row(&state, &key, 333, target, generation).unwrap());
        assert!(!delete_reader_chat_thread_row(&state, &key, 333, target, generation).unwrap());
        assert!(reader_chat_thread_rows(&state, &key, 333, generation).unwrap().is_empty());
        assert_eq!(reader_chat_thread_rows(&state, &other, 333, generation).unwrap(), vec![kept]);
        state.clear_personal_reading_data().unwrap();
        assert!(!delete_reader_chat_thread_row(&state, &key, 333, target, generation).unwrap());
        let new_generation = state.personal_generation().unwrap();
        let newer = state.create_chat_thread_for_generation(new_generation, &key, 333).unwrap().unwrap();
        assert!(!delete_reader_chat_thread_row(&state, &key, 333, newer, generation).unwrap());
        assert_eq!(reader_chat_thread_rows(&state, &key, 333, new_generation).unwrap(), vec![newer]);
    }

    #[test]
    fn visit_history_is_opt_in_bounded_and_independent_of_bookmarks() {
        let state = UserState::in_memory().unwrap();
        let key = ArticleKey { project: "enwiki".to_owned(), page_id: 42 };
        state.set_bookmark(&key, 333, "").unwrap();
        assert!(!state.history_enabled().unwrap());
        assert!(!state.record_visit(&key, 333, 1700000000).unwrap());
        assert!(reader_history_rows(&state).unwrap().is_empty());
        state.set_history_enabled(true).unwrap();
        assert!(state.record_visit(&key, 333, 1700000001).unwrap());
        assert!(state.record_visit(&key, 334, 1700000002).unwrap());
        assert_eq!(reader_history_rows(&state).unwrap(),
            vec![("enwiki".to_owned(), 42, 334, 1700000002, None),
                 ("enwiki".to_owned(), 42, 333, 1700000001, None)]);
        state.set_history_enabled(false).unwrap();
        assert!(!state.record_visit(&key, 335, 1700000003).unwrap());
        assert_eq!(state.clear_history().unwrap(), 2);
        assert!(reader_history_rows(&state).unwrap().is_empty());
        assert_eq!(state.bookmark(&key).unwrap(), Some((333, String::new())));
    }

    #[test]
    fn saved_theme_is_typed_and_rejects_corrupt_preferences() {
        let state = UserState::in_memory().unwrap();
        assert_eq!(validated_reader_theme(&state).unwrap(), None);
        for theme in ["system", "light", "dark"] {
            state.set_setting("reading.theme", theme).unwrap();
            assert_eq!(validated_reader_theme(&state).unwrap().as_deref(), Some(theme));
        }
        state.set_setting("reading.theme", "invalid").unwrap();
        assert!(matches!(validated_reader_theme(&state), Err(UserStateError::InvalidValue)));
    }


    #[test]
    fn reading_layout_is_defaulted_validated_and_preserves_independent_choices() {
        let state = UserState::in_memory().unwrap();
        assert_eq!(validated_reader_layout(&state).unwrap(), ("standard".to_owned(), "standard".to_owned()));
        for size in ["small", "standard", "large"] {
            state.set_setting("reading.text_size", size).unwrap();
            assert_eq!(validated_reader_layout(&state).unwrap().0, size);
        }
        for width in ["narrow", "standard", "wide"] {
            state.set_setting("reading.width", width).unwrap();
            assert_eq!(validated_reader_layout(&state).unwrap().1, width);
        }
        state.set_setting("reading.text_size", "42px; color: red").unwrap();
        assert!(matches!(validated_reader_layout(&state), Err(UserStateError::InvalidValue)));
        state.set_setting("reading.text_size", "standard").unwrap();
        state.set_setting("reading.width", "calc(100vh)").unwrap();
        assert!(matches!(validated_reader_layout(&state), Err(UserStateError::InvalidValue)));
    }

    #[test]
    fn reading_layout_survives_restart_without_changing_other_user_state() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-layout-persistence-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("user-state.sqlite");
        {
            let state = UserState::open(&db).unwrap();
            state.set_setting("reading.text_size", "large").unwrap();
            state.set_setting("reading.width", "narrow").unwrap();
            state.set_setting("reading.theme", "dark").unwrap();
        }

        {
            let state = UserState::open(&db).unwrap();
            assert_eq!(
                validated_reader_layout(&state).unwrap(),
                ("large".to_owned(), "narrow".to_owned())
            );
            assert_eq!(validated_reader_theme(&state).unwrap(), Some("dark".to_owned()));
            state.set_setting("reading.text_size", "small").unwrap();
        }
        {
            let state = UserState::open(&db).unwrap();
            assert_eq!(
                validated_reader_layout(&state).unwrap(),
                ("small".to_owned(), "narrow".to_owned())
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn privacy_reset_fences_queued_bookmark_and_visit_writes() {
        let gate = DesktopPersonalDataGate::default();
        let queued_generation = gate.generation();
        let queued_visit_generation = gate.visit_generation();
        let mut state = UserState::in_memory().unwrap();
        let key = ArticleKey {
            project: "enwiki".to_owned(),
            page_id: 42,
        };
        state.set_history_enabled(true).unwrap();
        gate.write_visit(queued_generation, queued_visit_generation, || {
            state.record_visit(&key, 333, 1_700_000_000)
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        gate.write(queued_generation, || {
            toggle_saved_bookmark(&state, &key, 333, state.personal_generation().unwrap(), None)
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        gate.reset(|| {
            state.clear_personal_reading_data()
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert!(reader_history_rows(&state).unwrap().is_empty());
        assert!(state.bookmark(&key).unwrap().is_none());

        // Workers queued before reset cannot reintroduce cleared activity.
        assert!(gate
            .write_visit(queued_generation, queued_visit_generation, || {
                state.record_visit(&key, 334, 1_700_000_001)
                    .map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert!(gate
            .write(queued_generation, || {
                toggle_saved_bookmark(&state, &key, 334, state.personal_generation().unwrap(), None)
                    .map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert!(reader_history_rows(&state).unwrap().is_empty());
        assert!(state.bookmark(&key).unwrap().is_none());

        // A deliberate post-reset action is still permitted.
        let current_generation = gate.generation();
        assert_ne!(queued_generation, current_generation);
        assert!(gate
            .write(current_generation, || {
                toggle_saved_bookmark(&state, &key, 335, state.personal_generation().unwrap(), None)
                    .map_err(|error| format!("{error:?}"))
            })
            .unwrap());
        assert_eq!(state.bookmark(&key).unwrap(), Some((335, String::new())));
    }

    #[test]
    fn clearing_history_fences_queued_visits_without_affecting_bookmarks() {
        let gate = DesktopPersonalDataGate::default();
        let state = UserState::in_memory().unwrap();
        let key = ArticleKey {
            project: "enwiki".to_owned(),
            page_id: 42,
        };
        state.set_history_enabled(true).unwrap();
        let generation = gate.generation();
        let old_visit_generation = gate.visit_generation();
        gate.write_visit(generation, old_visit_generation, || {
            state.record_visit(&key, 333, 1_700_000_000)
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        gate.write(generation, || {
            toggle_saved_bookmark(&state, &key, 333, state.personal_generation().unwrap(), None)
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        gate.revoke_queued_visits(generation, || {
            state.clear_history().map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert!(reader_history_rows(&state).unwrap().is_empty());
        assert_eq!(state.bookmark(&key).unwrap(), Some((333, String::new())));

        assert!(gate
            .write_visit(generation, old_visit_generation, || {
                state.record_visit(&key, 334, 1_700_000_001)
                    .map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert!(reader_history_rows(&state).unwrap().is_empty());
        // A fresh visit is allowed; history-only deletion must not invalidate
        // independently queued bookmark operations.
        gate.write_visit(generation, gate.visit_generation(), || {
            state.record_visit(&key, 335, 1_700_000_002)
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert_eq!(reader_history_rows(&state).unwrap().len(), 1);
        assert!(gate.write(generation, || Ok(())).is_ok());
    }

    #[test]
    fn disabling_history_fences_queued_visits_even_after_reenable() {
        let gate = DesktopPersonalDataGate::default();
        let state = UserState::in_memory().unwrap();
        let key = ArticleKey {
            project: "enwiki".to_owned(),
            page_id: 42,
        };
        let generation = gate.generation();
        gate.write(generation, || {
            state.set_history_enabled(true).map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        let stale_visit_generation = gate.visit_generation();
        gate.revoke_queued_visits(generation, || {
            state.set_history_enabled(false).map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert!(!state.history_enabled().unwrap());
        // Re-enabling consent must not resurrect visits queued before opt-out.
        gate.write(generation, || {
            state.set_history_enabled(true).map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert!(gate
            .write_visit(generation, stale_visit_generation, || {
                state.record_visit(&key, 333, 1_700_000_000)
                    .map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert!(reader_history_rows(&state).unwrap().is_empty());
        assert!(gate
            .write_visit(generation, gate.visit_generation(), || {
                state.record_visit(&key, 334, 1_700_000_001)
                    .map_err(|error| format!("{error:?}"))
            })
            .unwrap());
    }

    #[test]
    fn stale_history_clear_cannot_invalidate_new_privacy_epoch() {
        let gate = DesktopPersonalDataGate::default();
        let mut state = UserState::in_memory().unwrap();
        let stale_generation = gate.generation();
        gate.reset(|| {
            state.clear_personal_reading_data()
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        let new_generation = gate.generation();
        let new_visit_generation = gate.visit_generation();
        assert!(gate
            .revoke_queued_visits(stale_generation, || {
                state.clear_history().map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert_eq!(gate.visit_generation(), new_visit_generation);
        assert!(gate
            .revoke_queued_visits(stale_generation, || {
                state.set_history_enabled(false)
                    .map_err(|error| format!("{error:?}"))
            })
            .is_err());
        assert_eq!(gate.visit_generation(), new_visit_generation);
        assert!(gate.write(new_generation, || Ok(())).is_ok());
    }

    #[test]
    fn stale_personal_data_reads_are_rejected_after_reset() {
        let gate = DesktopPersonalDataGate::default();
        let generation = gate.generation();
        let mut state = UserState::in_memory().unwrap();
        gate.reset(|| {
            state.clear_personal_reading_data()
                .map_err(|error| format!("{error:?}"))
        })
        .unwrap();
        assert!(gate.write(generation, || reader_history_rows(&state)
            .map_err(|error| format!("{error:?}"))).is_err());
        assert!(gate.write(generation, || saved_bookmark_rows(&state)
            .map_err(|error| format!("{error:?}"))).is_err());
    }

    #[test]
    fn cross_process_privacy_reset_rejects_stale_desktop_reads() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-desktop-private-read-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("user-state.sqlite");
        let mut owner = UserState::open(&db).unwrap();
        let reader = UserState::open(&db).unwrap();
        let key = ArticleKey { project: "enwiki".to_owned(), page_id: 42 };
        owner.set_bookmark(&key, 333, "").unwrap();
        owner.set_history_enabled(true).unwrap();
        assert!(owner.record_visit(&key, 333, 1_700_000_000).unwrap());
        let stale = reader.personal_generation().unwrap();

        // The reset occurs after the first generation check and after rows
        // have been loaded, but before the desktop adapter returns them.
        let raced = read_personal_data_for_generation(&reader, stale, || {
            let rows = saved_bookmark_rows(&reader)?;
            assert_eq!(rows.len(), 1);
            assert!(owner.clear_personal_reading_data_for_generation(stale)?);
            Ok(rows)
        });
        assert!(matches!(raced, Err(UserStateError::InvalidValue)));
        assert!(matches!(
            read_personal_data_for_generation(&reader, stale, || reader_history_rows(&reader)),
            Err(UserStateError::InvalidValue)
        ));
        assert!(matches!(
            read_personal_data_for_generation(&reader, stale, || reader.history_enabled()),
            Err(UserStateError::InvalidValue)
        ));

        // A newly initiated request may read the new state normally.
        let fresh = reader.personal_generation().unwrap();
        assert_ne!(fresh, stale);
        assert!(read_personal_data_for_generation(&reader, fresh, || {
            saved_bookmark_rows(&reader)
        }).unwrap().is_empty());
        assert!(read_personal_data_for_generation(&reader, fresh, || {
            reader_history_rows(&reader)
        }).unwrap().is_empty());
        drop(reader);
        drop(owner);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn history_consent_revocation_invalidates_stale_desktop_preference_read() {
        let state = UserState::in_memory().unwrap();
        let old = state.personal_generation().unwrap();
        assert!(read_personal_data_for_generation(&state, old, || {
            state.history_enabled()
        }).is_ok());
        // Use a separate generation-aware write, as an external process would.
        let mut state = state;
        assert!(state.set_history_enabled_for_generation(old, false).unwrap());
        assert!(matches!(
            read_personal_data_for_generation(&state, old, || state.history_enabled()),
            Err(UserStateError::InvalidValue)
        ));
        let fresh = state.personal_generation().unwrap();
        assert!(!read_personal_data_for_generation(&state, fresh, || {
            state.history_enabled()
        }).unwrap());
    }

    #[test]
    fn desktop_bookmark_toggle_rejects_cross_process_privacy_reset() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-desktop-generation-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("user-state.sqlite");
        let mut owner = UserState::open(&db).unwrap();
        let other = UserState::open(&db).unwrap();
        let key = ArticleKey { project: "enwiki".to_owned(), page_id: 42 };
        let stale = other.personal_generation().unwrap();
        assert!(toggle_saved_bookmark(&other, &key, 333, stale, None).unwrap());
        assert!(owner.clear_personal_reading_data_for_generation(stale).unwrap());
        let fresh = other.personal_generation().unwrap();
        assert!(other.set_bookmark_for_generation(fresh, &key, 334, "").unwrap());
        assert!(matches!(
            toggle_saved_bookmark(&other, &key, 335, stale, None),
            Err(UserStateError::InvalidValue)
        ));
        assert_eq!(owner.bookmark(&key).unwrap(), Some((334, String::new())));
        assert!(!other.remove_bookmark_for_generation(stale, &key).unwrap());
        assert_eq!(owner.bookmark(&key).unwrap(), Some((334, String::new())));
        drop(owner);
        drop(other);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_panel_rejects_a_cross_process_privacy_generation_change() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "wiki-desktop-saved-panel-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("user-state.sqlite");
        let mut owner = UserState::open(&db).unwrap();
        let reader = UserState::open(&db).unwrap();
        let key = ArticleKey { project: "enwiki".to_owned(), page_id: 42 };
        let before = reader.personal_generation().unwrap();
        assert!(owner.set_bookmark_for_generation_at(before, &key, 333, "", 1_795_651_200).unwrap());
        let (bookmarks, consent, visits) = saved_panel_rows(&reader, before).unwrap();
        assert_eq!(bookmarks, vec![("enwiki".to_owned(), 42, 333, Some(1_795_651_200), None)]);
        assert!(!consent);
        assert!(visits.is_empty());
        assert!(owner.clear_personal_reading_data_for_generation(before).unwrap());
        assert!(matches!(
            saved_panel_rows(&reader, before),
            Err(UserStateError::InvalidValue)
        ));
        let after = reader.personal_generation().unwrap();
        let (bookmarks, consent, visits) = saved_panel_rows(&reader, after).unwrap();
        assert!(bookmarks.is_empty());
        assert!(!consent);
        assert!(visits.is_empty());
        drop(reader);
        drop(owner);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn page_bookmarks_toggle_without_creating_offline_content() {
        let state = UserState::in_memory().unwrap();
        let article = ArticleKey {
            project: "enwiki".to_owned(),
            page_id: 42,
        };
        assert!(toggle_saved_bookmark(&state, &article, 333, state.personal_generation().unwrap(), None).unwrap());
        assert_eq!(state.bookmark(&article).unwrap(), Some((333, String::new())));
        let rows = saved_bookmark_rows(&state).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "enwiki");
        assert_eq!((rows[0].1, rows[0].2), (42, 333));
        // New bookmarks carry the time they were saved.
        assert!(rows[0].3.is_some_and(|time| time > 1_700_000_000));
        assert!(!toggle_saved_bookmark(&state, &article, 334, state.personal_generation().unwrap(), None).unwrap());
        assert!(saved_bookmark_rows(&state).unwrap().is_empty());
        assert_eq!(state.bookmark(&article).unwrap(), None);
        assert!(toggle_saved_bookmark(&state, &article, 0, state.personal_generation().unwrap(), None).is_err());
        assert!(toggle_saved_bookmark(&state, &article, i64::MAX as u64 + 1, state.personal_generation().unwrap(), None).is_err());
    }

    #[test]
    fn saved_pages_keep_their_titles_for_the_saved_list() {
        let state = UserState::in_memory().unwrap();
        let moon = ArticleKey { project: "enwiki".to_owned(), page_id: 19331 };
        let generation = state.personal_generation().unwrap();
        assert!(toggle_saved_bookmark(&state, &moon, 333, generation, Some("Moon")).unwrap());
        assert_eq!(saved_bookmark_rows(&state).unwrap()[0].4.as_deref(), Some("Moon"));
        // Titles that cannot be kept still save the page, listed by page ID.
        let too_long = "a".repeat(MAX_LIVE_TITLE_BYTES + 1);
        for (page_id, title) in [(1, ""), (2, "Nul\0title"), (3, too_long.as_str())] {
            let key = ArticleKey { project: "enwiki".to_owned(), page_id };
            assert!(toggle_saved_bookmark(&state, &key, 7, generation, Some(title)).unwrap());
        }
        let rows = saved_bookmark_rows(&state).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows.iter().filter(|row| row.4.is_some()).count(), 1);
        assert_eq!(saved_title(Some(&"a".repeat(MAX_LIVE_TITLE_BYTES))).map(str::len), Some(MAX_LIVE_TITLE_BYTES));

        state.set_history_enabled(true).unwrap();
        assert!(state.record_live_visit_for_generation(generation, &moon, 333, 1_700_000_000, "Moon").unwrap());
        let (bookmarks, _, visits) = saved_panel_rows(&state, generation).unwrap();
        assert!(bookmarks.iter().any(|row| row.1 == 19331 && row.4.as_deref() == Some("Moon")));
        assert_eq!(visits, vec![("enwiki".to_owned(), 19331, 333, 1_700_000_000, Some("Moon".to_owned()))]);
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Pack images for the offline article frame (PACK-003), read off
        // the UI thread.
        .register_asynchronous_uri_scheme_protocol("packimage", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || {
                responder.respond(offline_packs::pack_image_response(&app, &request));
            });
        })
        .setup(|app| {
            // Before anything opens app data: move a pre-rename data
            // directory to the new identifier path (never copies or
            // deletes; on failure the old data stays and a fresh dir is used).
            if let Ok(dir) = app.path().app_data_dir() {
                let _ = data_migration::migrate_app_data(&dir);
            }
            // The window is created only now ("create": false in the
            // config): its WebView writes its storage into the app data
            // directory, which would otherwise exist before the migration
            // and make it skip.
            for window in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(app.handle(), &window)?.build()?;
            }
            Ok(())
        })
        .manage(offline_packs::OfflineLibraryState::default())
        .manage(offline_packs::SearchRebuildState::default())
        .manage(offline_packs::ReviewedPacks::default())
        .manage(saved_offline::OfflineSaveState::default())
        .manage(NetworkGate::default())
        .manage(pack_builder::OfficialDownloadState::default())
        .manage(pack_builder::BuildRunner::default())
        .manage(pack_chat::PackChatState::default())
        .manage(DesktopOnlineCache::default())
        .manage(DesktopPersonalDataGate::default())
        .manage(local_ai::LocalAiProbeRegistry::default())
        .manage(local_ai::LocalAiDiscoveryRegistry::default())
        .invoke_handler(tauri::generate_handler![
            search_wikipedia,
            open_external_link,
            av_stream,
            offline_packs::pick_offline_pack,
            offline_packs::pick_offline_pack_folder,
            offline_packs::review_offline_packs,
            offline_packs::install_offline_packs,
            offline_packs::list_offline_packs,
            offline_packs::offline_pack_notices,
            offline_packs::has_legacy_offline_packs,
            offline_packs::offline_search_state,
            offline_packs::rebuild_offline_search,
            offline_packs::cancel_offline_search_rebuild,
            offline_packs::remove_legacy_offline_packs,
            offline_packs::remove_offline_pack,
            offline_packs::search_offline_packs,
            offline_packs::open_offline_page,
            offline_packs::official_volume_pack_id,
            offline_packs::open_offline_title,
            offline_packs::offline_storage_usage,
            offline_packs::offline_library_upgrade,
            offline_packs::app_data_location,
            saved_offline::offline_article_status,
            saved_offline::save_offline_article,
            saved_offline::save_pack_offline_article,
            saved_offline::cancel_offline_save,
            network_gate::set_work_offline,
            saved_offline::remove_saved_offline_article,
            saved_offline::list_saved_offline_articles,
            pack_builder::builder_overview,
            pack_builder::builder_add_definition,
            pack_builder::builder_import_source,
            pack_builder::builder_verify_source,
            pack_builder::builder_job_packs,
            pack_builder::builder_official_catalog,
            pack_builder::builder_install_official,
            pack_builder::builder_rebase_definition,
            pack_builder::builder_compare_previous,
            pack_builder::builder_cancel_download,
            pack_builder::builder_curated_tiles,
            pack_builder::builder_save_definition,
            pack_builder::builder_import_tables,
            pack_builder::builder_preview_definition,
            pack_builder::builder_estimate,
            pack_builder::builder_start_build,
            pack_builder::builder_run_job,
            pack_builder::builder_cancel_job,
            pack_builder::builder_job_log,
            pack_builder::builder_export_job,
            pack_chat::prepare_pack_chat,
            pack_chat::send_pack_chat,
            pack_chat::cancel_pack_chat,
            pack_chat::open_offline_citation,
            local_ai::discover_local_ai_models,
            local_ai::begin_local_ai_model_discovery,
            local_ai::cancel_local_ai_model_discovery,
            local_ai::begin_local_ai_model_test,
            local_ai::test_local_ai_model,
            local_ai::cancel_local_ai_model_test,
            local_ai::read_local_ai_profile,
            local_ai::save_local_ai_profile,
            local_ai_profiles::read_local_ai_profiles,
            local_ai_profiles::upsert_local_ai_profile,
            local_ai_profiles::activate_local_ai_profile,
            local_ai_profiles::deactivate_local_ai_profile,
            local_ai_profiles::remove_local_ai_profile,
            hosted_ai_keys::save_hosted_ai_key,
            hosted_ai_keys::hosted_ai_key_configured,
            hosted_ai_keys::delete_hosted_ai_key,
            hosted_ai_keys::check_hosted_ai_connection,
            open_wikipedia_title,
            open_wikipedia_page,
            toggle_reader_bookmark,
            list_reader_bookmarks,
            remove_reader_bookmark,
            clear_reader_personal_data,
            sync_reader_privacy_generation,
            record_reader_visit,
            reader_history_enabled,
            set_reader_history_enabled,
            list_reader_history,
            read_reader_saved_panel,
            list_reader_chat_threads,
            read_reader_chat_exchanges,
            delete_reader_chat_thread,
            clear_reader_history,
            read_reader_theme,
            set_reader_theme,
            read_reader_layout,
            set_reader_text_size,
            set_reader_width
        ])
        .run(tauri::generate_context!())
        .expect("Foundation Library desktop failed to start");
}

#[cfg(test)]
mod av_stream_tests {
    use super::av_stream_info;

    #[test]
    fn a_commons_video_link_gives_webm_first_on_the_media_host() {
        let info = av_stream_info(
            "https://commons.wikimedia.org/wiki/File:Night_of_the_Living_Dead_(1968).webm",
        )
        .expect("a video link");
        assert!(info.video);
        assert_eq!(info.title, "Night of the Living Dead (1968).webm");
        assert_eq!(info.candidates.len(), 5);
        assert!(info.candidates[0].ends_with(".480p.vp9.webm"));
        assert!(info.candidates[3].ends_with(".360p.mpeg4.mov"));
        assert!(info
            .candidates
            .iter()
            .all(|c| c.starts_with("https://upload.wikimedia.org/wikipedia/commons/")));
    }

    #[test]
    fn other_links_give_nothing() {
        assert!(av_stream_info("https://example.org/wiki/File:A.webm").is_none());
        assert!(av_stream_info("https://commons.wikimedia.org/wiki/File:A.jpg").is_none());
    }
}

#[cfg(test)]
mod external_link_tests {
    use super::external_link_allowed;

    #[test]
    fn only_plain_web_links_reach_the_system_browser() {
        for good in [
            "https://example.org/",
            "http://example.org/a?b=1#c",
            "https://en.wikipedia.org/wiki/File:Moon.jpg",
        ] {
            assert!(external_link_allowed(good), "{good}");
        }
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://",
            "https://user:pw@example.org/",
            "https://example.org/a b",
            "https://example.org/\"x",
            "smb://host/share",
            " https://example.org/",
            "HTTPS://example.org/",
        ] {
            assert!(!external_link_allowed(bad), "{bad}");
        }
        // SEC-001: nothing on this computer or its local network.
        for local in ["http://192.168.1.1/admin", "https://10.0.0.5:8443/x", "http://127.0.0.1/", "http://2130706433/", "http://0x7f.0x0.0x0.0x1/", "http://[::1]/", "https://[fe80::1]:80/", "http://localhost:8080/", "http://printer.local/", "https://router.lan/", "http://nas.home.arpa/", "http://app.localhost/", "http://intranet.internal/"] {
            assert!(!external_link_allowed(local), "{local}");
        }
        // Names that merely contain digits or those words are fine.
        for fine in ["https://1password.com/", "https://www.local.com/", "https://lan.example/", "https://example.org:8443/"] {
            assert!(external_link_allowed(fine), "{fine}");
        }
        assert!(!external_link_allowed(&format!("https://e.org/{}", "a".repeat(2048))));
    }
}

#[cfg(test)]
mod pack_set_journey_tests;
