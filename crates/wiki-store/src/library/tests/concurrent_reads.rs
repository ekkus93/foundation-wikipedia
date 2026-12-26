//! REM-022: a read does not wait for a write (ADR 0015).
//!
//! Every read used to wait for the one connection that installs, removals,
//! search merge steps and checkpoints held (2.7–18.4 s on a phone with the
//! library on a card).

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::library::lock;

/// Far more than any of these reads takes, so only a read that waits for
/// the writer misses it.
const PATIENCE: Duration = Duration::from_secs(20);

fn done(root: &Path) {
    let _ = std::fs::remove_dir_all(root);
}

/// The reads a reader screen makes, against [`biology`] and one image.
fn read_everything(library: &Library, digest: &str, image: &str) {
    let listed = library.packs().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(library.pack(digest).unwrap().is_some());
    assert_eq!(
        library.article("enwiki", 12).unwrap().unwrap().title,
        "Cell"
    );
    assert_eq!(library.article_pack("enwiki", 12).unwrap().unwrap(), digest);
    assert_eq!(
        library
            .lookup_title("enwiki", "Cells")
            .unwrap()
            .unwrap()
            .page_id,
        12
    );
    for terms in [TermMatch::All, TermMatch::Any] {
        let hits = library.search_bounded("cell unit", 10, terms).unwrap();
        assert!(hits.iter().any(|(hit, _)| hit.title == "Cell"), "{hits:?}");
    }
    assert!(!library
        .search("cell", 10, TermMatch::All)
        .unwrap()
        .is_empty());
    assert!(!library
        .search_with_saved("cell", 10, &[])
        .unwrap()
        .is_empty());
    assert!(library.image(image).unwrap().is_some());
    assert!(library
        .missing_images(digest, &[image.to_owned()])
        .unwrap()
        .is_empty());
    assert!(library.saved_articles().unwrap().is_empty());
    assert!(library.search_segments().unwrap().is_some());
}

fn with_an_image(library: &Library) -> (String, String) {
    let picture = png(16, 1);
    install(
        library,
        &volume(
            "enwiki/images/biology/01",
            1,
            &[("image/png", picture.clone())],
        ),
    )
    .unwrap();
    let digest = install(library, &biology().bytes()).unwrap().digest;
    (digest, sha(&picture))
}

/// The writer is in the middle of a transaction that would change what every
/// one of these reads returns: they neither wait for it nor see it.
#[test]
fn reads_complete_while_the_writer_holds_a_write_transaction() {
    let root = temp_root("read-during-write");
    let library = open(&root);
    let (digest, image) = with_an_image(&library);
    let writer = lock(&library.conn);
    writer
        .execute_batch(
            "BEGIN IMMEDIATE;
             UPDATE articles SET title='Uncommitted';
             UPDATE packs SET state='damaged';
             DELETE FROM titles;",
        )
        .unwrap();
    std::thread::scope(|scope| {
        let (finished, wait) = mpsc::channel();
        let (library, digest, image) = (&library, &digest, &image);
        scope.spawn(move || {
            read_everything(library, digest, image);
            finished.send(()).unwrap();
        });
        let read = wait.recv_timeout(PATIENCE);
        writer.execute_batch("ROLLBACK").unwrap();
        drop(writer);
        assert!(read.is_ok(), "a read waited for the writer");
    });
    drop(library);
    done(&root);
}

/// Where the library is on removable storage behind Android's FUSE layer, no
/// shared-memory file is mapped: with one that cannot be made, the library
/// still opens, installs, and reads while the writer is busy.
#[cfg(unix)]
#[test]
fn no_shared_memory_file_is_needed() {
    let root = temp_root("no-shm");
    drop(open(&root));
    std::fs::create_dir(root.join("library.sqlite-shm")).unwrap();
    let library = open(&root);
    let (digest, image) = with_an_image(&library);
    let writer = lock(&library.conn);
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::thread::scope(|scope| {
        let (finished, wait) = mpsc::channel();
        let (library, digest, image) = (&library, &digest, &image);
        scope.spawn(move || {
            read_everything(library, digest, image);
            finished.send(()).unwrap();
        });
        let read = wait.recv_timeout(PATIENCE);
        writer.execute_batch("ROLLBACK").unwrap();
        drop(writer);
        assert!(read.is_ok(), "a read waited for the writer");
    });
    drop(library);
    assert_eq!(
        std::fs::read_dir(root.join("library.sqlite-shm"))
            .unwrap()
            .count(),
        0
    );
    done(&root);
}

const HOLD_ENV: &str = "WIKI_LIBRARY_SECOND_OPEN";

/// One process owns a library: opening it again, from this process or from
/// another, is refused, so no second open "recovers" a running install.
#[test]
fn a_library_that_is_open_is_not_opened_again() {
    if let Ok(root) = std::env::var(HOLD_ENV) {
        let opened = Library::open(Path::new(&root), &keyring());
        eprintln!("second process: {:?}", opened.as_ref().err());
        let busy = match opened {
            Err(LibraryError::Sql(error)) => {
                error.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
            }
            _ => false,
        };
        std::process::exit(if busy { 42 } else { 1 });
    }
    let root = temp_root("open-twice");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    let again = Library::open(&root, &keyring());
    assert!(matches!(again, Err(LibraryError::Sql(_))), "opened twice");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "library::tests::concurrent_reads::a_library_that_is_open_is_not_opened_again",
            "--nocapture",
        ])
        .env(HOLD_ENV, &root)
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(42), "another process opened it");
    assert_eq!(
        library.article("enwiki", 12).unwrap().unwrap().title,
        "Cell"
    );
    drop(library);
    drop(open(&root));
    done(&root);
}
