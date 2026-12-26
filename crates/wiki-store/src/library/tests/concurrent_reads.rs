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
    assert!(!root.join("library.lock-journal").exists());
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

/// Hold a read open on another thread while `meanwhile` runs; `meanwhile`
/// is given the way to end it.
fn while_reading<T>(library: &Library, meanwhile: impl FnOnce(&dyn Fn()) -> T) -> T {
    std::thread::scope(|scope| {
        let (begun, wait) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        scope.spawn(move || {
            let reader = library.reader().unwrap();
            let count = |reader: &rusqlite::Connection| -> i64 {
                reader
                    .query_row("SELECT count(*) FROM packs", [], |row| row.get(0))
                    .unwrap()
            };
            let before = count(&reader);
            begun.send(()).unwrap();
            let _ = released.recv();
            // One read, one state, whatever was committed meanwhile.
            assert_eq!(count(&reader), before);
        });
        wait.recv().unwrap();
        let end = move || {
            let _ = release.send(());
        };
        let result = meanwhile(&end);
        end();
        result
    })
}

/// A read that began before a removal committed still names the pack's file,
/// so the file stays until the read has ended.
#[test]
fn a_removed_packs_file_outlives_the_reads_that_began_before() {
    let root = temp_root("remove-under-read");
    let library = open(&root);
    let digest = install(&library, &biology().bytes()).unwrap().digest;
    let file = root.join("packs").join(format!("{digest}.wpack"));
    while_reading(&library, |end| {
        std::thread::scope(|scope| {
            let removal = scope.spawn(|| library.remove(&digest));
            let started = std::time::Instant::now();
            // The removal is committed, and seen by later reads…
            while library.pack(&digest).unwrap().is_some() {
                assert!(started.elapsed() < PATIENCE, "the removal never committed");
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(200));
            // …but the file is still there for the earlier one.
            assert!(file.exists() && !removal.is_finished());
            end();
            removal.join().unwrap().unwrap();
        });
    });
    assert!(!file.exists());
    drop(library);
    done(&root);
}

/// A replacement publishes the new pack and removes the old in two
/// transactions, while articles are read and searched: every read finds the
/// article, once, and lists its pack once.
#[test]
fn a_pack_being_replaced_is_read_exactly_once() {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    let root = temp_root("replace-under-read");
    let library = open(&root);
    let version = |n: u64| {
        let mut pack = biology();
        pack.origin = official();
        pack.version = n;
        pack.articles[0].0 = article(
            12,
            "Cell",
            100 + n,
            &format!("The cell, revision {n}, is the basic unit of life."),
        );
        pack.bytes()
    };
    install(&library, &version(1)).unwrap();
    let stop = AtomicBool::new(false);
    let reads = AtomicU64::new(0);
    std::thread::scope(|scope| {
        let (library, stop, reads) = (&library, &stop, &reads);
        let readers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(move || {
                    while !stop.load(Ordering::SeqCst) {
                        assert_eq!(library.packs().unwrap().len(), 1);
                        assert_eq!(
                            library.article("enwiki", 12).unwrap().unwrap().title,
                            "Cell"
                        );
                        let hits = library.search("cell", 10, TermMatch::All).unwrap();
                        assert_eq!(
                            hits.iter().filter(|(hit, _)| hit.key.page_id == 12).count(),
                            1,
                            "{hits:?}"
                        );
                        reads.fetch_add(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for n in 2..30 {
            install(library, &version(n)).unwrap();
            if readers
                .iter()
                .any(std::thread::ScopedJoinHandle::is_finished)
            {
                break;
            }
        }
        stop.store(true, Ordering::SeqCst);
        for reader in readers {
            reader.join().unwrap();
        }
    });
    assert!(reads.load(Ordering::SeqCst) > 0);
    drop(library);
    done(&root);
}

fn log_bytes(root: &Path) -> u64 {
    std::fs::metadata(root.join("library.sqlite-wal")).map_or(0, |meta| meta.len())
}

fn numbered(n: u64) -> Vec<u8> {
    let articles = (0..40)
        .map(|i| {
            let page = 1_000 * (n + 1) + i;
            let text = format!("enzyme pathway{n} item{page} ").repeat(40);
            (article(page, &format!("Entry {n}-{i}"), 1, &text), vec![])
        })
        .collect();
    let lineage: &'static str = Box::leak(format!("enwiki/log/{n:02}").into_boxed_str());
    ArticlePack::new(lineage, articles).bytes()
}

/// Reads that overlap without a gap keep a checkpoint from ever starting the
/// log again; the writer then makes a gap.
#[test]
fn the_log_stays_bounded_while_reads_go_on() {
    use std::sync::atomic::{AtomicBool, Ordering};
    const BOUND: u64 = 256 << 10;
    let root = temp_root("log-bound");
    let library = open(&root);
    install(&library, &numbered(0)).unwrap();
    let stop = AtomicBool::new(false);
    crate::library::connections::LOG_BOUND.set(Some(BOUND));
    let mut most = 0;
    std::thread::scope(|scope| {
        let (library, stop) = (&library, &stop);
        for _ in 0..4 {
            scope.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    assert!(!library
                        .search("enzyme", 20, TermMatch::All)
                        .unwrap()
                        .is_empty());
                }
            });
        }
        for n in 1..30 {
            install(library, &numbered(n)).unwrap();
            most = most.max(log_bytes(&root));
        }
        stop.store(true, Ordering::SeqCst);
    });
    crate::library::connections::LOG_BOUND.set(None);
    // The bound, and what one install adds after its last look.
    assert!(most <= 4 * BOUND, "the log reached {most} bytes");
    drop(library);
    done(&root);
}

/// A read that does not end cannot stop the writer: the checkpoint is put
/// off, and made once the read has ended.
#[test]
fn a_read_that_lasts_delays_the_checkpoint_and_nothing_else() {
    const BOUND: u64 = 64 << 10;
    let root = temp_root("log-held");
    let library = open(&root);
    install(&library, &numbered(0)).unwrap();
    crate::library::connections::LOG_BOUND.set(Some(BOUND));
    while_reading(&library, |end| {
        install(&library, &numbered(1)).unwrap();
        assert!(log_bytes(&root) > BOUND);
        // Others still read while it lasts.
        assert!(library.article("enwiki", 2_000).unwrap().is_some());
        end();
    });
    library.bound_log();
    assert_eq!(log_bytes(&root), 0);
    crate::library::connections::LOG_BOUND.set(None);
    drop(library);
    done(&root);
}

/// Readers that have read before see what is committed after, ranked as a
/// library opened afresh ranks it (FTS5 keeps totals per connection).
#[test]
fn a_reader_ranks_with_what_was_committed_last() {
    let root = temp_root("reader-totals");
    let library = open(&root);
    install(&library, &numbered(0)).unwrap();
    let ranks = |library: &Library| -> Vec<(String, u64)> {
        library
            .search("enzyme pathway0 item1003", 50, TermMatch::Any)
            .unwrap()
            .into_iter()
            .map(|(hit, rank)| (hit.title, rank.to_bits()))
            .collect()
    };
    let digest = {
        let before = ranks(&library);
        let digest = install(&library, &numbered(1)).unwrap().digest;
        assert_ne!(ranks(&library), before);
        digest
    };
    library.merge_search_index(&|| false).unwrap();
    library.remove(&digest).unwrap();
    let held = ranks(&library);
    drop(library);
    let library = open(&root);
    assert_eq!(ranks(&library), held);
    drop(library);
    done(&root);
}

/// A rebuild builds the new index beside the old and swaps them in one
/// commit: a search finds the article whichever it reads.
#[test]
fn searches_go_on_across_an_index_rebuild() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let root = temp_root("rebuild-under-read");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (library, stop) = (&library, &stop);
        let readers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(move || {
                    while !stop.load(Ordering::SeqCst) {
                        let hits = library.search("basic", 10, TermMatch::All).unwrap();
                        assert_eq!(hits.len(), 1, "{hits:?}");
                    }
                })
            })
            .collect();
        for _ in 0..20 {
            library.rebuild_search(&|| false, &|_, _| {}).unwrap();
        }
        stop.store(true, Ordering::SeqCst);
        for reader in readers {
            reader.join().unwrap();
        }
    });
    drop(library);
    done(&root);
}

/// Each reader is configured so that it never writes, checkpoints as
/// durably as the writer if it closes last, and holds a bounded cache; with
/// the index in its own file there are none.
#[test]
fn readers_cannot_write_and_a_split_index_has_none() {
    use crate::library::connections::{READERS, READER_CACHE_KIB};
    let root = temp_root("reader-settings");
    let library = open(&root);
    {
        let reader = library.reader().unwrap();
        let pragma = |name: &str| -> i64 {
            reader
                .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(pragma("query_only"), 1);
        assert_eq!(pragma("synchronous"), 2);
        assert_eq!(pragma("fullfsync"), 1);
        assert_eq!(pragma("cache_size"), -READER_CACHE_KIB);
        assert!(reader.execute("DELETE FROM packs", []).is_err());
    }
    assert!(!library.readers.is_empty());
    assert_eq!(READERS, 3);
    drop(library);
    let root_split = temp_root("reader-split");
    let library = Library::open_with_search_dir(
        &root_split.join("library"),
        &keyring(),
        &root_split.join("index"),
    )
    .unwrap();
    assert!(library.readers.is_empty());
    install(&library, &biology().bytes()).unwrap();
    assert!(library.article("enwiki", 12).unwrap().is_some());
    drop(library);
    done(&root);
    done(&root_split);
}

/// Windows maps a shared-memory file. Where it cannot, the library opens
/// with its one connection, as it did before readers.
#[cfg(windows)]
#[test]
fn without_a_shared_memory_file_reads_use_the_writers_connection() {
    let root = temp_root("no-shm-windows");
    drop(open(&root));
    let _ = std::fs::remove_file(root.join("library.sqlite-shm"));
    std::fs::create_dir(root.join("library.sqlite-shm")).unwrap();
    let library = open(&root);
    assert!(library.readers.is_empty());
    let (digest, image) = with_an_image(&library);
    read_everything(&library, &digest, &image);
    drop(library);
    done(&root);
}
