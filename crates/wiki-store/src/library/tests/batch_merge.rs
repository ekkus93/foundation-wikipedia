//! REM-021.6: during a batch of installs the search index is merged in
//! bounded steps, so no insert pays for a cascade of merges.
//!
//! FTS5 merges a whole level, inside the insert that fills it, once the
//! level holds 16 segments (`crisismerge`), and then the next level if that
//! filled it too. With `automerge` off and every merge left to the end of a
//! batch, one install rewrote all the batch had added so far.
//!
//! The tests make segments small and many with FTS5's own persistent
//! settings (`hashsize` 1: a segment an article; `pgsz` 64: a merge step of
//! 500 pages is 32 KB), so that a few small packs do what about fifty real
//! ones do.

use std::path::Path;

use super::*;
use crate::library::{lock, SearchHealth};

/// FTS5's `crisismerge`.
const CRISIS: usize = 16;
/// Articles of each pack.
const ARTICLES: u64 = 40;

fn batch_pack(n: u64, version: u64) -> Vec<u8> {
    let articles = (0..ARTICLES)
        .map(|i| {
            let page = n * 1000 + i + 1;
            let words: Vec<String> = (0..60).map(|w| format!("w{}x{w}", page % 97)).collect();
            let text = format!("enzyme pathway{n} version{version} {}", words.join(" "));
            (
                article(page, &format!("Entry {n}-{i}"), version, &text),
                vec![],
            )
        })
        .collect();
    let lineage: &'static str = Box::leak(format!("enwiki/batch/{n:02}").into_boxed_str());
    let mut pack = ArticlePack::new(lineage, articles);
    pack.origin = official();
    pack.version = version;
    pack.bytes()
}

fn small_segments(library: &Library) {
    let conn = lock(&library.conn);
    for (key, value) in [("pgsz", 64), ("hashsize", 1)] {
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES(?1, ?2)",
            rusqlite::params![key, value],
        )
        .unwrap();
    }
}

thread_local! {
    /// Index pages written by each transaction, the last one still open.
    static WRITTEN: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Count the pages FTS5 writes to its index in each transaction: what one
/// hold of the database pays for.
fn count(sql: &str) {
    WRITTEN.with(|written| {
        let mut written = written.borrow_mut();
        if sql.contains("COMMIT") {
            written.push(0);
        } else if sql.contains("REPLACE INTO 'main'.'article_fts_data'") {
            if let Some(open) = written.last_mut() {
                *open += 1;
            }
        }
    });
}

fn watch(library: &Library) {
    lock(&library.conn).trace(Some(count));
}

/// The index pages of each transaction since the last call.
fn transactions() -> Vec<u64> {
    WRITTEN.with(|written| std::mem::replace(&mut *written.borrow_mut(), vec![0]))
}

/// The most one transaction wrote since the last call.
fn largest() -> u64 {
    transactions().into_iter().max().unwrap_or(0)
}

/// The index's pages.
fn index_pages(library: &Library) -> u64 {
    lock(&library.conn)
        .query_row("SELECT count(*) FROM article_fts_data", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn answers(library: &Library) -> Vec<Vec<(String, u64)>> {
    ["enzyme", "pathway3", "w5x7", "enzyme version1", "w11x0"]
        .iter()
        .map(|query| {
            library
                .search(query, 50, TermMatch::All)
                .unwrap()
                .into_iter()
                .map(|(hit, rank)| (hit.title, rank.to_bits()))
                .collect()
        })
        .collect()
}

fn done(root: &Path) {
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn no_install_of_a_batch_pays_for_a_merge_cascade() {
    let root = temp_root("batch-merge");
    let library = open(&root);
    small_segments(&library);
    install(&library, &batch_pack(0, 1)).unwrap();
    let one_pack = index_pages(&library);
    watch(&library);
    transactions();
    // Without merging between installs, the 7th pack fills level 1.
    for n in 1..20 {
        install(&library, &batch_pack(n, 1)).unwrap();
        let largest = largest();
        assert!(
            largest <= 4 * one_pack,
            "install {n}: one transaction wrote {largest} index pages; a pack's index is {one_pack}"
        );
    }
    let before = answers(&library);
    assert!(before.iter().all(|hits| !hits.is_empty()));
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    assert!(library.search_segments().unwrap().unwrap() <= 2);
    assert_eq!(answers(&library), before, "the final merge changes nothing");
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    assert_eq!(answers(&library), before, "as an index written in one pass");
    drop(library);
    done(&root);
}

/// An index left by a batch of the earlier schedule, or by a process that
/// ended mid-batch, one segment short of a cascade: the next install merges
/// it in steps first.
#[test]
fn an_index_about_to_cascade_is_merged_in_steps_by_the_next_install() {
    let root = temp_root("batch-merge-inherited");
    let library = open(&root);
    small_segments(&library);
    {
        // 15 segments on level 1 and 15 on level 0. They are entries of no
        // article, which only the deep check would mind.
        let conn = lock(&library.conn);
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('automerge', 0)",
            [],
        )
        .unwrap();
        for n in 0..(15 * CRISIS + 15) {
            let body: Vec<String> = (0..60).map(|w| format!("old{n}x{w}")).collect();
            conn.execute(
                "INSERT INTO article_fts (title, body) VALUES ('old', ?1)",
                [body.join(" ")],
            )
            .unwrap();
        }
    }
    assert_eq!(library.search_segments().unwrap(), Some(30));
    // What level 0 holds is all a single transaction may merge.
    let level_0 = 2 * index_pages(&library) / 16;
    watch(&library);
    transactions();
    install(&library, &batch_pack(0, 1)).unwrap();
    let largest = largest();
    let pack = 2 * ARTICLES * 20;
    assert!(
        largest <= level_0 + pack,
        "one transaction wrote {largest} index pages"
    );
    drop(library);
    done(&root);
}

/// Entries deleted while a merge is half done (an update or removal between
/// two steps) do not come back, and the rest stay.
#[test]
fn a_removal_and_an_update_during_a_half_done_merge_are_kept() {
    let root = temp_root("batch-merge-half");
    let library = open(&root);
    small_segments(&library);
    for n in 0..6 {
        install(&library, &batch_pack(n, 1)).unwrap();
    }
    {
        let conn = lock(&library.conn);
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('usermerge', 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('merge', 1)",
            [],
        )
        .unwrap();
    }
    let victim = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.pack_id.ends_with("-03"))
        .unwrap();
    library.remove(&victim.digest).unwrap();
    install(&library, &batch_pack(1, 2)).unwrap();
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let titles = |all: Vec<Vec<(String, u64)>>| -> Vec<std::collections::BTreeSet<String>> {
        all.into_iter()
            .map(|hits| hits.into_iter().map(|(title, _)| title).collect())
            .collect()
    };
    let merged = answers(&library);
    assert!(merged[1].is_empty(), "pathway3 left with its pack");
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    assert_eq!(titles(answers(&library)), titles(merged));
    drop(library);
    done(&root);
}

/// A merge step that fails, between two steps or inside one (at its commit),
/// as when the card goes away: the install fails whole, the index stays sound,
/// and the next install carries the merge on.
#[test]
fn a_failed_merge_step_fails_its_install_and_a_later_one_carries_on() {
    let root = temp_root("batch-merge-fault");
    let library = open(&root);
    small_segments(&library);
    for n in 0..5 {
        install(&library, &batch_pack(n, 1)).unwrap();
    }
    // Without a merge an install of one batch commits four times (the pack,
    // its titles, its articles, publishing): later commit points are steps.
    let (mut n, mut in_steps) = (5, 0);
    for nth in (4..10).cycle().take(14) {
        crate::fault::arm(crate::fault::Op::Commit, nth, 5);
        let result = install(&library, &batch_pack(n, 1));
        if crate::fault::disarm() && result.is_err() {
            in_steps += 1;
            assert_eq!(library.check_search(true), SearchHealth::Ready, "{nth}");
            install(&library, &batch_pack(n, 1)).unwrap();
        }
        n += 1;
    }
    assert!(in_steps > 2, "{in_steps} installs failed at a later commit");
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let found: u64 = lock(&library.conn)
        .query_row(
            "SELECT count(*) FROM article_fts WHERE article_fts MATCH 'enzyme'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(found, n * ARTICLES);
    drop(library);
    done(&root);
}
