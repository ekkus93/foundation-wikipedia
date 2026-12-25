//! REM-017.3: the search index is merged after installs, in steps, without
//! changing a result and without risking an install.

use super::*;
use crate::library::SearchHealth;
use rusqlite::params;

/// `packs` packs of `each` articles every one of which mentions "enzyme".
fn install_many(library: &Library, packs: usize, each: usize) {
    for pack in 0..packs {
        let lineage: &'static str = Box::leak(format!("enwiki/enzymes/{pack:02}").into_boxed_str());
        let articles = (0..each)
            .map(|n| {
                let page = (pack * 1000 + n) as u64 + 1;
                let text = format!(
                    "enzyme {} pathway{} catalyst{}",
                    "substrate ".repeat(1 + n % 5),
                    pack,
                    n % 13
                );
                (
                    article(page, &format!("Entry {pack}-{n}"), 1, &text),
                    vec![],
                )
            })
            .collect();
        install(library, &ArticlePack::new(lineage, articles).bytes()).unwrap();
    }
}

/// Every hit, in order, with its rank to the bit, for several queries.
fn answers(library: &Library) -> Vec<Vec<(String, u64)>> {
    [
        "enzyme",
        "substrate",
        "pathway3",
        "catalyst4",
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

/// The segments FTS5 really holds, counted from its leaf index.
fn segments_in_index(library: &Library) -> u32 {
    library
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT count(DISTINCT segid) FROM article_fts_idx",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn installs_leave_segments_and_a_merge_joins_them_without_changing_results() {
    let root = temp_root("merge");
    let library = open(&root);
    // Fewer than an install merges by itself (`batch_merge`).
    install_many(&library, 9, 40);
    let before = library.search_segments().unwrap().expect("a structure");
    assert_eq!(
        before,
        segments_in_index(&library),
        "structure is read right"
    );
    assert!(before >= 4, "installs left {before} segments");
    let wanted = answers(&library);
    assert!(wanted.iter().all(|hits| !hits.is_empty()));

    let report = library.merge_search_index(&|| false).unwrap();
    assert!(report.settled);
    assert_eq!(report.segments_before, Some(before));
    let after = report.segments_after.unwrap();
    assert!(after < before, "{before} segments became {after}");
    assert!(after <= 2, "{after} segments are left");
    assert_eq!(after, segments_in_index(&library));
    assert_eq!(answers(&library), wanted, "same hits, order and ranks");
    assert_eq!(library.check_search(true), SearchHealth::Ready);

    // Settled: another call does nothing, and a reopened library is whole.
    let again = library.merge_search_index(&|| false).unwrap();
    assert!(again.settled);
    assert_eq!(again.steps, 0);
    assert_eq!(again.segments_after, Some(after));
    drop(library);
    let library = open(&root);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(answers(&library), wanted);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_pack_added_to_a_merged_library_does_not_rewrite_it() {
    let root = temp_root("merge-incremental");
    let library = open(&root);
    install_many(&library, 12, 40);
    library.merge_search_index(&|| false).unwrap();
    let pages = |library: &Library| -> i64 {
        library
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM article_fts_data", [], |r| r.get(0))
            .unwrap()
    };
    let merged = pages(&library);
    // Merged into one segment, which this is; a new segment may be given a
    // lower number than it.
    let has = |library: &Library, segment: i64| -> bool {
        library
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM article_fts_idx WHERE segid = ?1)",
                [segment],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(segments_in_index(&library), 1);
    let first: i64 = library
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT min(segid) FROM article_fts_idx", [], |row| {
            row.get(0)
        })
        .unwrap();
    install_many_from(&library, 12, 1, 40);
    let report = library.merge_search_index(&|| false).unwrap();
    assert!(report.settled);
    assert!(pages(&library) >= merged);
    // The old segment is still the one the index began with: the new pack
    // joined segments of its own size, not the whole index.
    assert!(has(&library, first));
    assert!(report.segments_after.unwrap() >= 2);
    let _ = std::fs::remove_dir_all(&root);
}

/// Like `install_many`, numbering the packs from `first`.
fn install_many_from(library: &Library, first: usize, packs: usize, each: usize) {
    for pack in first..first + packs {
        let lineage: &'static str = Box::leak(format!("enwiki/enzymes/{pack:02}").into_boxed_str());
        let articles = (0..each)
            .map(|n| {
                let page = (pack * 1000 + n) as u64 + 1;
                (
                    article(
                        page,
                        &format!("Entry {pack}-{n}"),
                        1,
                        &format!("enzyme substrate pathway{pack} catalyst{}", n % 13),
                    ),
                    vec![],
                )
            })
            .collect();
        install(library, &ArticlePack::new(lineage, articles).bytes()).unwrap();
    }
}

#[test]
fn a_stopped_merge_changes_nothing_and_a_later_one_finishes() {
    let root = temp_root("merge-stopped");
    let library = open(&root);
    install_many(&library, 9, 30);
    let before = library.search_segments().unwrap();
    let wanted = answers(&library);
    let stopped = library.merge_search_index(&|| true).unwrap();
    assert_eq!(stopped.steps, 0);
    assert!(!stopped.settled);
    assert_eq!(library.search_segments().unwrap(), before);
    assert_eq!(answers(&library), wanted);
    let done = library.merge_search_index(&|| false).unwrap();
    assert!(done.settled);
    assert!(done.segments_after < before);
    assert_eq!(answers(&library), wanted);
    let _ = std::fs::remove_dir_all(&root);
}

/// A merge that is interrupted (the process ends between steps, or in the
/// middle of one, which rolls that step back) leaves a library that opens,
/// searches exactly as before, and merges on from where it stopped.
#[test]
fn an_interrupted_merge_leaves_the_library_whole() {
    let root = temp_root("merge-interrupted");
    let library = open(&root);
    install_many(&library, 12, 40);
    let wanted = answers(&library);
    let before = library.search_segments().unwrap().unwrap();
    {
        // One page of work, committed: the index holds a half-done merge.
        let conn = library.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('usermerge', 2)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('merge', ?1)",
            params![1],
        )
        .unwrap();
        // And a step that never committed: dropped with the connection.
        conn.execute_batch("BEGIN").unwrap();
        conn.execute(
            "INSERT INTO article_fts(article_fts, rank) VALUES('merge', ?1)",
            params![50],
        )
        .unwrap();
    }
    // The process ends here: the open step never commits.
    drop(library);

    let library = open(&root);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(answers(&library), wanted);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let report = library.merge_search_index(&|| false).unwrap();
    assert!(report.settled);
    assert!(report.segments_after.unwrap() < before);
    assert_eq!(answers(&library), wanted);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn searching_and_installing_go_on_while_a_merge_runs() {
    let root = temp_root("merge-concurrent");
    let library = open(&root);
    install_many(&library, 12, 40);
    let wanted = answers(&library);
    std::thread::scope(|scope| {
        let merging = scope.spawn(|| library.merge_search_index(&|| false).unwrap());
        for _ in 0..30 {
            assert_eq!(answers(&library), wanted);
        }
        assert!(merging.join().unwrap().settled);
    });
    // An install after the merge is searchable at once, then merged in.
    install_many_from(&library, 20, 1, 10);
    assert_eq!(
        library
            .search("pathway20", 50, TermMatch::Any)
            .unwrap()
            .len(),
        10
    );
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_merge_after_a_removal_keeps_the_rest_searchable() {
    let root = temp_root("merge-removal");
    let library = open(&root);
    install_many(&library, 8, 40);
    library.merge_search_index(&|| false).unwrap();
    let victim = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.pack_id.ends_with("-03"))
        .unwrap();
    library.remove(&victim.digest).unwrap();
    let wanted = answers(&library);
    assert!(wanted[2].is_empty(), "pathway3 left with its pack");
    let report = library.merge_search_index(&|| false).unwrap();
    assert!(report.settled);
    assert_eq!(answers(&library), wanted);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_settled_library_is_not_written_by_a_merge_call() {
    let root = temp_root("merge-quiet");
    let library = open(&root);
    install_many(&library, 6, 20);
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    // The index's own pages and settings, byte for byte.
    let state = |library: &Library| -> (i64, i64, i64) {
        library
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT (SELECT count(*) FROM article_fts_data),
                        (SELECT sum(length(block)) FROM article_fts_data),
                        (SELECT count(*) FROM article_fts_config)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
    };
    let before = state(&library);
    assert!(library.merge_search_index(&|| false).unwrap().settled);
    assert_eq!(state(&library), before, "nothing written when settled");
    let _ = std::fs::remove_dir_all(&root);
}
