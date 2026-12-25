//! REM-021.6: a storage failure reaches the app with its cause, as one line
//! that names no directory.

use std::fs;

use wiki_ffi::android::{LibraryError, OfflineLibrary};

mod support;
use support::*;

/// The error as the apps receive it must name `code` and no directory.
fn assert_cause(error: &LibraryError, code: &str, dir: &TestDir) {
    let text = format!("{error:?}");
    assert!(text.contains(code), "the cause is lost: {text}");
    assert!(
        !text.contains(&*dir.0.to_string_lossy()) && !text.contains('\n'),
        "the detail is not one line without directories: {text}"
    );
}

#[test]
fn a_database_that_is_not_a_database_says_so() {
    let dir = test_dir("detail-notadb");
    drop(library(&dir.0));
    let database = dir.0.join("library/library/library.sqlite");
    assert!(database.is_file(), "{}", database.display());
    for log in ["library.sqlite-wal", "library.sqlite-journal"] {
        let _ = fs::remove_file(database.with_file_name(log));
    }
    fs::write(&database, [0x5a; 8192]).unwrap();
    let error = OfflineLibrary::new(dir.0.join("library").to_string_lossy().into())
        .err()
        .expect("a garbage database must not open");
    assert_cause(&error, "SQLITE_NOTADB (26)", &dir);
    assert_cause(&error, "opening the library", &dir);
}

/// The database refuses the title rows of an install, as a failing disk
/// would: the detail says which step failed.
#[test]
fn a_failed_install_says_which_step_failed() {
    let dir = test_dir("detail-step");
    let pack = build_pack(&dir.0, "moon-pack");
    drop(library(&dir.0));
    rusqlite::Connection::open(dir.0.join("library/library/library.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON titles
             BEGIN SELECT RAISE(ABORT, 'secret title text'); END",
        )
        .unwrap();
    let library = library(&dir.0);
    let error = install(&library, &pack).unwrap_err();
    assert_cause(&error, "SQLITE_CONSTRAINT_TRIGGER (1811)", &dir);
    assert_cause(&error, "installing a pack, staging title rows", &dir);
    assert!(!format!("{error:?}").contains("secret"));
}

#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_written_names_the_os_error() {
    use std::os::unix::fs::PermissionsExt;

    let dir = test_dir("detail-read-only");
    let pack = build_pack(&dir.0, "moon-pack");
    let library = library(&dir.0);
    let incoming = dir.0.join("library/library/incoming");
    let writable = fs::metadata(&incoming).unwrap().permissions();
    fs::set_permissions(&incoming, fs::Permissions::from_mode(0o500)).unwrap();
    let result = install(&library, &pack);
    fs::set_permissions(&incoming, writable).unwrap();
    let error = result.unwrap_err();
    assert_cause(&error, "PermissionDenied (os error 13)", &dir);
    assert_cause(&error, "installing a pack", &dir);
}
