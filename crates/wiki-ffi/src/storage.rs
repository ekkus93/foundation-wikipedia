//! REM-021.6: the cause of a storage failure travels to the apps and into the
//! log, as one line: the operation, the step the library was in, and the
//! error's kind and code (`wiki_store::diagnosis`). It holds no directory, no
//! article title or text and no query, so it can be shown and reported.

use std::cell::Cell;
use std::io;

use wiki_store::diagnosis;

use crate::android::LibraryError;

thread_local! {
    static OPERATION: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Names what this thread is doing until dropped, for the detail of a failure
/// in it. The innermost operation is the one named.
#[must_use]
pub(crate) struct Operation(Option<&'static str>);

pub(crate) fn operation(name: &'static str) -> Operation {
    diagnosis::clear_step();
    Operation(OPERATION.replace(Some(name)))
}

impl Drop for Operation {
    fn drop(&mut self) {
        OPERATION.set(self.0);
    }
}

/// The one line describing `cause` where it happened, after logging it.
pub(crate) fn report(cause: &str) -> String {
    let detail = match OPERATION.get() {
        Some(operation) => match diagnosis::current_step() {
            Some(step) => format!("{operation}, {step}: {cause}"),
            None => format!("{operation}: {cause}"),
        },
        None => cause.to_owned(),
    };
    log(&detail);
    detail
}

/// [`LibraryError::Storage`] for `cause`.
pub(crate) fn failed(cause: &str) -> LibraryError {
    LibraryError::Storage {
        detail: report(cause),
    }
}

/// [`failed`] for an operating-system error.
pub(crate) fn io_failed(error: io::Error) -> LibraryError {
    failed(&diagnosis::io_cause(&error))
}

/// One error line, under one tag: logcat on Android, standard error elsewhere.
#[cfg(target_os = "android")]
fn log(detail: &str) {
    use log::Log;
    use std::sync::OnceLock;

    // Used directly, not installed as the process's logger, so nothing that
    // other code logs is written.
    static LOGGER: OnceLock<android_logger::AndroidLogger> = OnceLock::new();
    LOGGER
        .get_or_init(|| {
            android_logger::AndroidLogger::new(
                android_logger::Config::default()
                    .with_tag(TAG)
                    .with_max_level(log::LevelFilter::Error),
            )
        })
        .log(
            &log::Record::builder()
                .level(log::Level::Error)
                .target(TAG)
                .args(format_args!("{detail}"))
                .build(),
        );
}

#[cfg(target_os = "android")]
const TAG: &str = "FoundationStorage";

#[cfg(not(target_os = "android"))]
fn log(detail: &str) {
    use std::io::Write;

    // A closed standard error must not turn one failure into a panic.
    let _ = writeln!(std::io::stderr(), "FoundationStorage: {detail}");
}
