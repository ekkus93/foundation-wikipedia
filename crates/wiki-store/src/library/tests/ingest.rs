//! R-021: what installing a pack costs to write, and which of its commits
//! are flushed.

use super::*;
use crate::library::{lock, COMMIT_LEVELS};

/// `PRAGMA synchronous` values.
const NORMAL: i64 = 1;
const FULL: i64 = 2;

fn pragma(library: &Library, name: &str) -> i64 {
    lock(&library.conn)
        .query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
        .unwrap()
}

/// The levels of the commits `action` made.
fn levels_of(action: impl FnOnce()) -> Vec<i64> {
    COMMIT_LEVELS.with(|levels| levels.borrow_mut().clear());
    action();
    COMMIT_LEVELS.with(|levels| levels.borrow_mut().split_off(0))
}

fn pack(lineage: &'static str, version: u64, pages: std::ops::Range<u64>) -> Vec<u8> {
    let articles = pages
        .map(|page| {
            let text = format!(
                "enzyme {} pathway{} catalyst{} version{version}",
                "substrate ".repeat(1 + (page % 5) as usize),
                page % 7,
                page % 13
            );
            (
                article(page, &format!("Entry {page}"), version, &text),
                vec![],
            )
        })
        .collect();
    let mut pack = ArticlePack::new(lineage, articles);
    pack.origin = official();
    pack.version = version;
    pack.bytes()
}

/// SQLite's statement journals and sorter files stay off the disk, the page
/// cache holds an install's working set, and the write-ahead log is
/// checkpointed rarely and cut back afterwards.
#[test]
fn ingest_keeps_temporary_data_in_memory_and_bounds_the_log() {
    let root = temp_root("ingest-settings");
    let library = open(&root);
    assert_eq!(pragma(&library, "temp_store"), 2, "MEMORY");
    assert_eq!(pragma(&library, "cache_size"), -32 * 1024, "KiB");
    assert_eq!(pragma(&library, "wal_autocheckpoint"), 8192, "pages");
    assert_eq!(pragma(&library, "journal_size_limit"), 64 << 20);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// Staging rows are discarded after a crash, so their commits are not
/// flushed; the commit that publishes the pack is, which flushes the log up
/// to and including it. Everything else stays flushed.
#[test]
fn only_staging_commits_skip_the_flush() {
    let root = temp_root("ingest-durability");
    let library = open(&root);
    let first = pack("enwiki/ingest/01", 1, 1..600);
    // The pack row, the titles (three batches), the articles (three), then
    // the publish.
    let levels = levels_of(|| {
        install(&library, &first).unwrap();
    });
    assert_eq!(levels, [vec![NORMAL; 7], vec![FULL]].concat());
    assert_eq!(pragma(&library, "synchronous"), FULL);

    // An update also removes the old version, in a flushed commit.
    let second = pack("enwiki/ingest/01", 2, 1..600);
    let levels = levels_of(|| {
        install(&library, &second).unwrap();
    });
    assert_eq!(levels, [vec![NORMAL; 7], vec![FULL; 2]].concat());

    let digest = library.packs().unwrap()[0].digest.clone();
    assert_eq!(levels_of(|| library.remove(&digest).unwrap()), [FULL]);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// A refused install leaves the connection flushing every commit again.
#[test]
fn a_failed_install_restores_the_flush() {
    let root = temp_root("ingest-failed");
    let library = open(&root);
    let mut broken = ArticlePack::new(
        "enwiki/ingest/02",
        vec![(article(1, "One", 1, "first"), vec![])],
    )
    .parts();
    broken.0.counts.titles += 1;
    let bytes = write(&broken.0, &broken.1);
    let levels = levels_of(|| {
        install(&library, &bytes).unwrap_err();
    });
    assert_eq!(levels.last(), Some(&FULL), "the discard is flushed");
    assert_eq!(pragma(&library, "synchronous"), FULL);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// Every hit, in order, with its rank to the bit.
fn answers(library: &Library) -> Vec<Vec<(String, u64)>> {
    [
        "enzyme",
        "substrate",
        "pathway3",
        "version2",
        "enzyme catalyst7",
    ]
    .iter()
    .map(|query| {
        library
            .search(query, 50, TermMatch::Any)
            .unwrap()
            .into_iter()
            .map(|(hit, rank)| (hit.title, rank.to_bits()))
            .collect()
    })
    .collect()
}

/// However the index was written (by installs and an update, merged, or
/// rebuilt in one pass), search says the same, and an update's freed pages
/// are reused by the next one.
#[test]
fn search_results_do_not_depend_on_how_the_index_was_written() {
    let root = temp_root("ingest-results");
    let library = open(&root);
    install(&library, &pack("enwiki/ingest/01", 1, 1..700)).unwrap();
    install(&library, &pack("enwiki/ingest/03", 1, 700..900)).unwrap();
    install(&library, &pack("enwiki/ingest/01", 2, 1..700)).unwrap();
    let installed = answers(&library);
    assert!(installed.iter().all(|hits| !hits.is_empty()));
    library.merge_search_index(&|| false).unwrap();
    assert_eq!(pragma(&library, "synchronous"), FULL);
    assert_eq!(answers(&library), installed, "after a merge");
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    // A rebuild drops the deleted entries from bm25's average length, so
    // the ranks move in their last digits; the hits and their order do not.
    let titles = |all: Vec<Vec<(String, u64)>>| -> Vec<Vec<String>> {
        all.into_iter()
            .map(|hits| hits.into_iter().map(|(title, _)| title).collect())
            .collect()
    };
    assert_eq!(
        titles(answers(&library)),
        titles(installed),
        "after a rebuild"
    );

    let size = |library: &Library| pragma(library, "page_count");
    install(&library, &pack("enwiki/ingest/01", 3, 1..700)).unwrap();
    library.merge_search_index(&|| false).unwrap();
    let after_one = size(&library);
    for version in 4..=6 {
        install(&library, &pack("enwiki/ingest/01", version, 1..700)).unwrap();
        library.merge_search_index(&|| false).unwrap();
    }
    assert!(
        size(&library) <= after_one + after_one / 4,
        "{after_one} pages became {}",
        size(&library)
    );
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}
