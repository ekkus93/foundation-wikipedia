//! REM-022: after removals and updates a library ranks as one that was only
//! ever given the packs it holds (`library/ranking_totals.rs`).

use std::ops::Range;

use rusqlite::params;

use super::*;
use crate::fault::{self, Op};
use crate::library::{lock, SearchHealth};

/// A pack of `pages`, their words and lengths varying with page and version.
/// Official packs retire their older versions; custom ones are replaced.
fn pack(lineage: &'static str, version: u64, signed: bool, pages: Range<u64>) -> Vec<u8> {
    let articles = pages
        .map(|page| {
            let text = format!(
                "enzyme {} pathway{} catalyst{} version{version} {}",
                "substrate ".repeat(1 + ((page + version) % 5) as usize),
                page % 7,
                page % 13,
                "padding ".repeat(((page * 7 + version * 3) % 31) as usize),
            );
            (
                article(page, &format!("Entry {page}"), 100 + version, &text),
                vec![],
            )
        })
        .collect();
    let mut pack = ArticlePack::new(lineage, articles);
    if signed {
        pack.origin = official();
    }
    pack.version = version;
    pack.bytes()
}

fn first(version: u64) -> Vec<u8> {
    pack("enwiki/totals/a", version, true, 1..201)
}

/// Shares pages 151 to 200 with `first`.
fn second(version: u64) -> Vec<u8> {
    pack("enwiki/totals/b", version, true, 151..331)
}

fn third(version: u64) -> Vec<u8> {
    pack("enwiki/totals/c", version, false, 400..470)
}

/// What bm25 ranks with: the averages record, and the length of each
/// searched copy.
#[derive(Debug, PartialEq, Eq)]
struct Inputs {
    averages: Vec<u8>,
    lengths: Vec<(i64, String, Vec<u8>)>,
}

fn inputs(library: &Library) -> Inputs {
    let conn = lock(&library.conn);
    let averages = conn
        .query_row(
            "SELECT block FROM article_fts_data WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let mut statement = conn
        .prepare(
            "SELECT a.page_id, p.digest, d.sz FROM articles a JOIN packs p ON p.id = a.pack
             JOIN article_fts_docsize d ON d.id = a.fts_rowid ORDER BY a.page_id",
        )
        .unwrap();
    let lengths = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    Inputs { averages, lengths }
}

/// Every hit, in order, with its rank to the bit: the apps' searches and
/// the ranked body search.
fn answers(library: &Library) -> Vec<Vec<(u64, String, u64)>> {
    let mut all = Vec::new();
    for query in [
        "enzyme",
        "substrate",
        "pathway3",
        "version2",
        "enzyme catalyst7",
        "substrate padding pathway5",
        "entry 17",
    ] {
        for limit in [20, 100] {
            for terms in [TermMatch::All, TermMatch::Any] {
                for hits in [
                    library.search(query, limit, terms).unwrap(),
                    library.search_bounded(query, limit, terms).unwrap(),
                ] {
                    all.push(
                        hits.into_iter()
                            .map(|(hit, rank)| (hit.key.page_id, hit.title, rank.to_bits()))
                            .collect(),
                    );
                }
            }
        }
    }
    all
}

/// `library` ranks as a new library given `packs`.
fn assert_as_fresh(library: &Library, packs: &[Vec<u8>], at: &str) {
    let root = temp_root("totals-fresh");
    let fresh = open(&root);
    for bytes in packs {
        install(&fresh, bytes).unwrap();
    }
    assert_eq!(inputs(library), inputs(&fresh), "{at}: ranking inputs");
    let expected = answers(&fresh);
    assert!(expected.iter().any(|hits| hits.len() == 100), "{at}");
    assert!(answers(library) == expected, "{at}: search answers");
    drop(fresh);
    let _ = std::fs::remove_dir_all(&root);
}

fn digest_of(library: &Library, lineage: &str) -> String {
    let packs = library.packs().unwrap();
    let pack = packs.iter().find(|pack| pack.lineage == lineage).unwrap();
    pack.digest.clone()
}

/// A library holding the three packs at version 1.
fn library_of(root: &Path) -> Library {
    let library = open(root);
    for bytes in [first(1), second(1), third(1)] {
        install(&library, &bytes).unwrap();
    }
    library
}

#[test]
fn a_removal_leaves_the_ranking_of_a_library_that_never_had_the_pack() {
    let root = temp_root("totals-remove");
    let library = library_of(&root);
    library.merge_search_index(&|| false).unwrap();
    // The shared pages go back to the other pack.
    library
        .remove(&digest_of(&library, "enwiki/totals/b"))
        .unwrap();
    assert_as_fresh(&library, &[first(1), third(1)], "removed");
    library.merge_search_index(&|| false).unwrap();
    assert_as_fresh(&library, &[first(1), third(1)], "removed and merged");
    drop(library);
    assert_as_fresh(&open(&root), &[first(1), third(1)], "reopened");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_update_and_a_replacement_leave_a_fresh_librarys_ranking() {
    let root = temp_root("totals-update");
    let library = library_of(&root);
    library.merge_search_index(&|| false).unwrap();
    install(&library, &first(2)).unwrap();
    assert_as_fresh(&library, &[first(2), second(1), third(1)], "updated");
    let old = digest_of(&library, "enwiki/totals/c");
    library
        .install_replacing(&third(2)[..], u64::MAX, &[old], |_| true)
        .unwrap();
    assert_as_fresh(&library, &[first(2), second(1), third(2)], "replaced");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_batch_of_updates_leaves_a_fresh_librarys_ranking() {
    let root = temp_root("totals-batch");
    let library = library_of(&root);
    for version in 2..=4 {
        install(&library, &first(version)).unwrap();
        install(&library, &second(version)).unwrap();
    }
    library.merge_search_index(&|| false).unwrap();
    assert_as_fresh(&library, &[first(4), second(4), third(1)], "batch");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_reinstalled_pack_leaves_a_fresh_librarys_ranking() {
    let root = temp_root("totals-reinstall");
    let library = library_of(&root);
    for _ in 0..3 {
        library
            .remove(&digest_of(&library, "enwiki/totals/a"))
            .unwrap();
        install(&library, &first(1)).unwrap();
    }
    assert_as_fresh(&library, &[first(1), second(1), third(1)], "reinstalled");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

/// An install that fails after staging its articles discards their entries.
#[test]
fn a_failed_install_leaves_the_ranking_as_it_was() {
    let root = temp_root("totals-failed");
    let library = library_of(&root);
    // The pack row, a title batch, an article batch, then the publish.
    fault::arm(Op::Commit, 3, 5);
    install(&library, &first(2)).unwrap_err();
    assert!(fault::disarm(), "the publish was not reached");
    assert_as_fresh(&library, &[first(1), second(1), third(1)], "failed");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_split_index_keeps_its_totals_too() {
    let root = temp_root("totals-split");
    let index = temp_root("totals-split-index");
    let library = Library::open_with_search_dir(&root, &keyring(), &index).unwrap();
    for bytes in [first(1), second(1), third(1)] {
        install(&library, &bytes).unwrap();
    }
    install(&library, &first(2)).unwrap();
    library
        .remove(&digest_of(&library, "enwiki/totals/b"))
        .unwrap();
    assert_as_fresh(&library, &[first(2), third(1)], "split");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&index);
}

/// The totals as an app without this left them: entries added and deleted
/// with FTS5 alone, which does not take them out again.
fn skew(library: &Library, entries: u64) {
    let conn = lock(&library.conn);
    for n in 0..entries {
        conn.execute(
            "INSERT INTO article_fts (title, body) VALUES ('gone', ?1)",
            params!["enzyme ".repeat(100 + n as usize % 3)],
        )
        .unwrap();
        conn.execute(
            "DELETE FROM article_fts WHERE rowid = ?1",
            params![conn.last_insert_rowid()],
        )
        .unwrap();
    }
}

/// The next merge repairs a library whose totals are already wrong, stopped
/// or not, and writes nothing to one that is right.
#[test]
fn a_merge_repairs_a_library_with_wrong_totals() {
    let root = temp_root("totals-repair");
    let library = library_of(&root);
    let right = inputs(&library);
    let expected = answers(&library);
    skew(&library, 500);
    drop(library);
    let library = open(&root);
    assert_ne!(inputs(&library).averages, right.averages);
    assert!(answers(&library) != expected, "the skew changes no answer");
    library.merge_search_index(&|| true).unwrap();
    assert_eq!(inputs(&library), right);
    assert!(answers(&library) == expected);
    let written = lock(&library.conn).total_changes();
    library.merge_search_index(&|| true).unwrap();
    assert_eq!(lock(&library.conn).total_changes(), written);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    drop(library);
    assert_as_fresh(&open(&root), &[first(1), second(1), third(1)], "repaired");
    let _ = std::fs::remove_dir_all(&root);
}

/// A removal from a library already wrong takes its own entries out and no
/// more; the merge then repairs the rest.
#[test]
fn a_removal_before_the_repair_does_not_get_in_its_way() {
    let root = temp_root("totals-before-repair");
    let library = library_of(&root);
    skew(&library, 100);
    library
        .remove(&digest_of(&library, "enwiki/totals/b"))
        .unwrap();
    library.merge_search_index(&|| false).unwrap();
    assert_as_fresh(&library, &[first(1), third(1)], "removed, then repaired");
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}
