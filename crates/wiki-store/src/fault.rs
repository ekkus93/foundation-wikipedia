//! Fault injection for the library's file and database writes (REM-009.2).
//!
//! Each write, file sync, rename, directory sync and transaction commit the
//! v2 library makes passes through [`hit`]. In test builds a test can arm
//! one fault: the `nth` matching operation on the current thread fails with
//! the given OS error (a write first writes half its bytes: a short write).
//! The library does all its work on the caller's thread, so a fault armed in
//! one test never reaches another. Outside tests [`hit`] does nothing.

use std::io::{self, Write};

/// A kind of operation a fault can be armed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    Write,
    Sync,
    Rename,
    DirSync,
    Commit,
    Remove,
}

#[cfg(test)]
thread_local! {
    /// The armed fault: the operation, how many matching operations still
    /// pass before it fires, and the OS error it fails with.
    static ARMED: std::cell::Cell<Option<(Op, u32, i32)>> = const { std::cell::Cell::new(None) };
    static FIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Storage gone: how many operations of any kind still pass, then every
    /// one fails with the OS error until disarmed (a removed card).
    static GONE: std::cell::Cell<Option<(u32, i32)>> = const { std::cell::Cell::new(None) };
    /// Process death: how many operations of any kind still pass.
    static KILL: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// The operations made on this thread since [`trace`].
    static TRACE: std::cell::RefCell<Option<Vec<Op>>> = const { std::cell::RefCell::new(None) };
}

/// Record every operation on this thread from now on.
#[cfg(test)]
pub(crate) fn trace() {
    TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

/// The operations recorded since [`trace`].
#[cfg(test)]
pub(crate) fn traced() -> Vec<Op> {
    TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

/// Let the next `nth` operations of any kind on this thread pass, then end
/// the process before the one after, with no unwinding or cleanup (for a
/// child process of a kill harness; REM-008.4).
#[cfg(test)]
pub(crate) fn arm_kill(nth: u32) {
    KILL.with(|kill| kill.set(Some(nth)));
}

/// Fail the `nth` (from 0) next `op` on this thread with OS error `errno`.
#[cfg(test)]
pub(crate) fn arm(op: Op, nth: u32, errno: i32) {
    ARMED.with(|armed| armed.set(Some((op, nth, errno))));
    FIRED.with(|fired| fired.set(false));
}

/// Let the next `nth` operations of any kind pass, then fail every later
/// one on this thread with OS error `errno` until [`disarm`]: the storage
/// went away mid-operation, as when a card is removed (REM-008.4).
#[cfg(test)]
pub(crate) fn arm_storage_gone(nth: u32, errno: i32) {
    GONE.with(|gone| gone.set(Some((nth, errno))));
    FIRED.with(|fired| fired.set(false));
}

/// Disarm, and say whether the armed fault fired.
#[cfg(test)]
pub(crate) fn disarm() -> bool {
    ARMED.with(|armed| armed.set(None));
    GONE.with(|gone| gone.set(None));
    FIRED.with(|fired| fired.replace(false))
}

/// Pass, or fail if the armed fault is due.
#[inline]
pub(crate) fn hit(op: Op) -> io::Result<()> {
    #[cfg(test)]
    {
        TRACE.with(|trace| {
            if let Some(trace) = trace.borrow_mut().as_mut() {
                trace.push(op);
            }
        });
        KILL.with(|kill| match kill.get() {
            Some(0) => std::process::abort(),
            Some(n) => kill.set(Some(n - 1)),
            None => {}
        });
        let gone = GONE.with(|gone| match gone.get() {
            Some((0, errno)) => Some(errno),
            Some((n, errno)) => {
                gone.set(Some((n - 1, errno)));
                None
            }
            None => None,
        });
        if let Some(errno) = gone {
            FIRED.with(|fired| fired.set(true));
            return Err(io::Error::from_raw_os_error(errno));
        }
        let due = ARMED.with(|armed| match armed.get() {
            Some((armed_op, 0, errno)) if armed_op == op => {
                armed.set(None);
                Some(errno)
            }
            Some((armed_op, n, errno)) if armed_op == op => {
                armed.set(Some((armed_op, n - 1, errno)));
                None
            }
            _ => None,
        });
        if let Some(errno) = due {
            FIRED.with(|fired| fired.set(true));
            return Err(io::Error::from_raw_os_error(errno));
        }
    }
    #[cfg(not(test))]
    let _ = op;
    Ok(())
}

/// `write_all`, unless a write fault is due: then half the bytes are
/// written and the fault is returned (a short write).
pub(crate) fn write_all(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if let Err(error) = hit(Op::Write) {
        out.write_all(&bytes[..bytes.len() / 2])?;
        return Err(error);
    }
    out.write_all(bytes)
}
