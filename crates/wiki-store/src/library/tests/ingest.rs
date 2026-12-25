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

/// With the index in its own file the article batches stay flushed (they
/// advance both files' generations), and both files get the cache.
#[test]
fn a_split_index_keeps_its_article_batches_flushed() {
    let root = temp_root("ingest-split");
    let index = temp_root("ingest-split-index");
    let library = Library::open_with_search_dir(&root, &keyring(), &index).unwrap();
    assert_eq!(pragma(&library, "temp_store"), 2, "MEMORY");
    assert_eq!(pragma(&library, "idx.cache_size"), -32 * 1024, "KiB");
    assert_eq!(pragma(&library, "idx.journal_size_limit"), 64 << 20);
    let first = pack("enwiki/ingest/01", 1, 1..600);
    // The pack row and the titles, then three article batches and publish.
    let levels = levels_of(|| {
        install(&library, &first).unwrap();
    });
    assert_eq!(levels, [vec![NORMAL; 4], vec![FULL; 4]].concat());
    assert_eq!(pragma(&library, "synchronous"), FULL);
    assert_eq!(pragma(&library, "idx.synchronous"), FULL);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&index);
}

/// The segments of the index, and their ids.
fn segments(library: &Library) -> Vec<i64> {
    let conn = lock(&library.conn);
    let mut stmt = conn
        .prepare("SELECT DISTINCT segid FROM article_fts_idx ORDER BY segid")
        .unwrap();
    let rows = stmt.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// An install adds a segment a batch, not one an article, and merges none:
/// that is the separate merge call's, which no install waits for.
#[test]
fn installs_merge_nothing() {
    let root = temp_root("ingest-no-merge");
    let library = open(&root);
    for n in 0..9u64 {
        let lineage: &'static str = Box::leak(format!("enwiki/ingest/m{n}").into_boxed_str());
        install(&library, &pack(lineage, 1, 100 * n + 1..100 * n + 41)).unwrap();
    }
    assert_eq!(segments(&library).len(), 9);
    // Three batches, three segments; a rebuild adds one a batch too.
    install(&library, &pack("enwiki/ingest/big", 1, 2001..2601)).unwrap();
    assert_eq!(segments(&library).len(), 12);
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    let rebuilt = segments(&library).len();
    assert!(rebuilt <= 4, "{rebuilt} segments for 960 articles");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// Updating a small part of the library leaves its large merged segment as it
/// is: FTS5's default would rewrite it once a tenth of it was deleted.
#[test]
fn an_update_of_a_fifth_does_not_rewrite_the_merged_index() {
    let root = temp_root("ingest-tombstones");
    let library = open(&root);
    let lineages = [
        "enwiki/ingest/t0",
        "enwiki/ingest/t1",
        "enwiki/ingest/t2",
        "enwiki/ingest/t3",
        "enwiki/ingest/t4",
    ];
    for (n, lineage) in (0u64..).zip(lineages) {
        install(&library, &pack(lineage, 1, 1000 * n + 1..1000 * n + 201)).unwrap();
    }
    library.merge_search_index(&|| false).unwrap();
    let merged = segments(&library);
    assert_eq!(merged.len(), 1, "{merged:?}");
    install(&library, &pack(lineages[0], 2, 1..201)).unwrap();
    library.merge_search_index(&|| false).unwrap();
    assert!(
        segments(&library).contains(&merged[0]),
        "segment {} was rewritten: {:?}",
        merged[0],
        segments(&library)
    );
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// The number of documents FTS5 counts when it ranks (the first varint of
/// its averages record).
fn ranked_documents(library: &Library) -> u64 {
    let record: Vec<u8> = lock(&library.conn)
        .query_row(
            "SELECT block FROM article_fts_data WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let mut value = 0;
    for byte in record {
        value = (value << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            break;
        }
    }
    value
}

/// R-021 / R-022, found 2026-12-24: FTS5 does not take a contentless delete
/// out of the totals bm25 ranks with, so every update or removal leaves the
/// library counting articles it no longer holds, a merge included, and its
/// searches drift from a fresh library's. Only a rebuild resets them.
#[test]
#[ignore = "known defect: deleted entries stay in bm25's totals until a rebuild"]
fn an_update_leaves_no_deleted_entries_in_the_ranking_totals() {
    let root = temp_root("ingest-totals");
    let library = open(&root);
    install(&library, &pack("enwiki/ingest/01", 1, 1..100)).unwrap();
    install(&library, &pack("enwiki/ingest/01", 2, 1..100)).unwrap();
    library.merge_search_index(&|| false).unwrap();
    assert_eq!(ranked_documents(&library), 99);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}
