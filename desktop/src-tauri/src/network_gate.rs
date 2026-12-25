//! Work offline, enforced natively (REM-018.2).
//!
//! The reader's Work offline switch used to be a request gate only: it
//! stopped new requests, but one already in flight kept running and
//! finished. Every command that can reach the network now takes a
//! [`Request`] from this gate before it starts. Switching Work offline on
//! (`set_work_offline`) refuses every later request and runs the cancel
//! action each running request registered, so no further traffic happens
//! and no late result is shown or stored.
//!
//! The front end tells the gate whenever the switch changes, and once at
//! start-up with the remembered value.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wiki_source::online_curl::{CancelCheck, CurlTransport};

/// What a refused request says. It never mentions a request being made.
pub const REFUSED: &str = "Work offline is on; no network request was made";
/// What a request stopped by the switch says.
pub const STOPPED: &str = "Work offline was turned on; the request was stopped";

type CancelAction = Box<dyn Fn() + Send>;

#[derive(Default)]
struct Inner {
    offline: bool,
    next: u64,
    running: HashMap<u64, CancelAction>,
}

/// Shared by every command; cheap to clone.
#[derive(Clone, Default)]
pub struct NetworkGate(Arc<Mutex<Inner>>);

/// One network request in progress. Dropping it ends it. It is cancelled
/// when Work offline is switched on while it runs.
pub struct Request {
    gate: NetworkGate,
    id: u64,
    cancelled: Arc<AtomicBool>,
}

impl NetworkGate {
    /// Start a request. `on_cancel` stops the work (kill a process, set a
    /// cancel flag) and must not block. Refused while Work offline is on.
    pub fn begin(&self, on_cancel: impl Fn() + Send + 'static) -> Result<Request, String> {
        let mut inner = self.0.lock().map_err(|_| "Network state unavailable".to_owned())?;
        if inner.offline {
            return Err(REFUSED.to_owned());
        }
        inner.next += 1;
        let id = inner.next;
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        inner.running.insert(
            id,
            Box::new(move || {
                flag.store(true, Ordering::SeqCst);
                on_cancel();
            }),
        );
        Ok(Request { gate: self.clone(), id, cancelled })
    }

    /// A request with no work of its own to stop; check [`Request::cancelled`].
    pub fn begin_plain(&self) -> Result<Request, String> {
        self.begin(|| {})
    }

    /// Record the switch. Turning it on cancels every running request.
    pub fn set_offline(&self, offline: bool) {
        let stopping: Vec<CancelAction> = {
            let Ok(mut inner) = self.0.lock() else { return };
            inner.offline = offline;
            if offline {
                inner.running.drain().map(|(_, action)| action).collect()
            } else {
                Vec::new()
            }
        };
        // Outside the lock: an action may take other locks.
        for action in stopping {
            action();
        }
    }

    #[cfg(test)]
    fn running(&self) -> usize {
        self.0.lock().map(|inner| inner.running.len()).unwrap_or(0)
    }
}

impl Request {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// The check a curl transport polls.
    pub fn check(&self) -> CancelCheck {
        let flag = self.cancelled.clone();
        CancelCheck::new(move || flag.load(Ordering::SeqCst))
    }

    /// A curl transport that stops when this request is cancelled.
    pub fn transport(&self) -> CurlTransport {
        CurlTransport::new().with_cancel(self.check())
    }

    /// Pass a finished result on only if the switch stayed off meanwhile.
    pub fn deliver<T>(&self, result: Result<T, String>) -> Result<T, String> {
        if self.cancelled() {
            Err(STOPPED.to_owned())
        } else {
            result
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.gate.0.lock() {
            inner.running.remove(&self.id);
        }
    }
}

/// The front end's Work offline switch changed (or was restored at start).
#[tauri::command]
pub fn set_work_offline(gate: tauri::State<'_, NetworkGate>, offline: bool) {
    // The shared Rust transports (AI servers) ask their own gate, so that one
    // is told too: before the running requests are cancelled here.
    wiki_core::work_offline::global().set_offline(offline);
    gate.set_offline(offline);
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiki_source::online_curl::CurlTransportError;
    use wiki_source::online_fetch::MediaWikiTransport;
    use wiki_source::online_requests::WikipediaRequests;

    #[test]
    fn switching_offline_on_cancels_every_running_request_and_runs_its_stop_action() {
        let gate = NetworkGate::default();
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = stopped.clone();
        let first = gate.begin(move || flag.store(true, Ordering::SeqCst)).unwrap();
        let second = gate.begin_plain().unwrap();
        assert!(!first.cancelled() && !second.cancelled());
        gate.set_offline(true);
        assert!(first.cancelled() && second.cancelled());
        assert!(stopped.load(Ordering::SeqCst), "the stop action ran");
    }

    #[test]
    fn no_request_starts_while_offline_and_requests_work_again_after_it_is_off() {
        let gate = NetworkGate::default();
        gate.set_offline(true);
        assert_eq!(gate.begin_plain().err().as_deref(), Some(REFUSED));
        gate.set_offline(false);
        let again = gate.begin_plain().unwrap();
        assert!(!again.cancelled(), "an earlier switch-on does not cancel a new request");
    }

    #[test]
    fn a_request_that_finished_after_the_switch_delivers_nothing() {
        let gate = NetworkGate::default();
        let request = gate.begin_plain().unwrap();
        assert_eq!(request.deliver(Ok(7)), Ok(7));
        gate.set_offline(true);
        assert_eq!(request.deliver(Ok(7)), Err(STOPPED.to_owned()));
        assert_eq!(request.deliver::<u8>(Err("x".into())), Err(STOPPED.to_owned()));
    }

    #[test]
    fn finished_requests_are_forgotten_so_the_switch_never_runs_a_stale_action() {
        let gate = NetworkGate::default();
        let ran = Arc::new(AtomicBool::new(false));
        let flag = ran.clone();
        let request = gate.begin(move || flag.store(true, Ordering::SeqCst)).unwrap();
        assert_eq!(gate.running(), 1);
        drop(request);
        assert_eq!(gate.running(), 0);
        gate.set_offline(true);
        assert!(!ran.load(Ordering::SeqCst));
    }

    #[test]
    fn a_transport_of_a_cancelled_request_makes_no_request() {
        let gate = NetworkGate::default();
        let request = gate.begin_plain().unwrap();
        gate.set_offline(true);
        let mut transport = request.transport();
        let url = WikipediaRequests::new("enwiki").unwrap().current_revision(42).unwrap();
        // Refused before curl is started: nothing is sent.
        assert_eq!(transport.get(&url, 1024), Err(CurlTransportError::Cancelled));
    }

    #[test]
    fn a_dump_checksum_download_of_a_cancelled_request_makes_no_request() {
        use wiki_source::public_dump_https::{InventoryCurl, InventoryFetchError};
        let gate = NetworkGate::default();
        let request = gate.begin_plain().unwrap();
        gate.set_offline(true);
        let digest = "0".repeat(64);
        assert_eq!(
            InventoryCurl::new()
                .with_cancel(request.check())
                .fetch_verified_inventory("enwiki", "2026-10-01", &digest),
            Err(InventoryFetchError::Cancelled)
        );
    }
}
