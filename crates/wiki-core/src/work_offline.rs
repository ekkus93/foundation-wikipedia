//! Work offline: whether the app may use the network now.
//!
//! This is the one place Rust code decides it. Everything that opens a socket
//! takes a [`Permit`] from the process's [`Gate`] before it resolves a name or
//! connects, and reads and writes through [`Permit::guard`], so that switching
//! Work offline on also stops a transfer already running. The apps tell the
//! gate the value of their switch (`set_work_offline`). The on-device model
//! runs inside the process and takes no permit.
//!
//! "Network" includes a model server on the same device (loopback): the only
//! AI that works with Work offline on is the one inside the app.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

/// What a connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A model server on this device or the local network, or a hosted
    /// provider: model lists, connection tests and chat.
    AiServer,
    /// Every other HTTPS request the app makes itself: official packs,
    /// on-device model downloads and Wikipedia.
    Https,
}

/// Work offline is on; nothing was requested, or the request was stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkingOffline;

impl std::fmt::Display for WorkingOffline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Work offline is on")
    }
}

impl std::error::Error for WorkingOffline {}

/// The switch. The lowest bit says whether it is on; the value goes up at
/// every change, so a permit taken earlier stays revoked even if the switch
/// is turned off again before the transfer looks.
#[derive(Debug, Default)]
pub struct Gate(AtomicU64);

/// The gate every transport of this process asks.
pub fn global() -> &'static Gate {
    static GATE: Gate = Gate::new();
    &GATE
}

impl Gate {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn set_offline(&self, offline: bool) {
        let _ = self
            .0
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |state| {
                (offline != (state & 1 == 1)).then(|| state + 1)
            });
    }

    pub fn is_offline(&self) -> bool {
        self.0.load(Ordering::SeqCst) & 1 == 1
    }

    /// Ask to use the network for `purpose`. No purpose is allowed while Work
    /// offline is on.
    pub fn begin(&'static self, purpose: Use) -> Result<Permit, WorkingOffline> {
        let state = self.0.load(Ordering::SeqCst);
        match purpose {
            Use::AiServer | Use::Https if state & 1 == 1 => Err(WorkingOffline),
            Use::AiServer | Use::Https => Ok(Permit { gate: self, state }),
        }
    }
}

/// Permission for one request, until Work offline is turned on.
#[derive(Clone, Copy, Debug)]
pub struct Permit {
    gate: &'static Gate,
    state: u64,
}

impl Permit {
    pub fn revoked(&self) -> bool {
        self.gate.0.load(Ordering::SeqCst) != self.state
    }

    /// `Err` once the permit is revoked.
    pub fn check(&self) -> Result<(), WorkingOffline> {
        if self.revoked() {
            Err(WorkingOffline)
        } else {
            Ok(())
        }
    }

    /// `stream`, refusing to read or write once the permit is revoked. A
    /// socket with a short read timeout is therefore stopped promptly.
    pub fn guard<S>(&self, stream: S) -> Guarded<S> {
        Guarded {
            stream,
            permit: *self,
        }
    }
}

/// See [`Permit::guard`].
#[derive(Debug)]
pub struct Guarded<S> {
    stream: S,
    permit: Permit,
}

impl<S> Guarded<S> {
    pub fn get_ref(&self) -> &S {
        &self.stream
    }

    fn open(&self) -> std::io::Result<()> {
        self.permit.check().map_err(std::io::Error::other)
    }
}

impl<S: Read> Read for Guarded<S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.open()?;
        self.stream.read(buf)
    }
}

impl<S: Write> Write for Guarded<S> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.open()?;
        self.stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.open()?;
        self.stream.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> &'static Gate {
        Box::leak(Box::new(Gate::new()))
    }

    #[test]
    fn nothing_is_permitted_while_the_switch_is_on() {
        let gate = gate();
        assert!(!gate.is_offline());
        gate.set_offline(true);
        gate.set_offline(true);
        assert!(gate.is_offline());
        for purpose in [Use::AiServer, Use::Https] {
            assert_eq!(gate.begin(purpose).err(), Some(WorkingOffline));
        }
        gate.set_offline(false);
        for purpose in [Use::AiServer, Use::Https] {
            assert!(gate.begin(purpose).is_ok());
        }
    }

    #[test]
    fn a_running_request_stays_revoked_after_the_switch_goes_off_again() {
        let gate = gate();
        let permit = gate.begin(Use::AiServer).unwrap();
        assert!(!permit.revoked());
        gate.set_offline(false);
        assert!(!permit.revoked(), "no change, so nothing is revoked");
        gate.set_offline(true);
        gate.set_offline(false);
        assert!(permit.revoked());
        let mut stream = permit.guard(std::io::Cursor::new(vec![1u8]));
        assert!(stream.read(&mut [0]).is_err());
        assert!(stream.write(&[0]).is_err());
    }
}
