//! REM-021.6: an update does not write a search entry again for an article
//! whose entry would not change, and ends as a fresh install of the new pack
//! would.

use std::cell::Cell;

use super::*;
use crate::library::{lock, SearchHealth};

thread_local! {
    static ADDED: Cell<u64> = const { Cell::new(0) };
    static DELETED: Cell<u64> = const { Cell::new(0) };
}

/// Count the statements that write or delete one search entry.
fn count(sql: &str) {
    if sql.starts_with("INSERT INTO article_fts (title, body)") {
        ADDED.set(ADDED.get() + 1);
    } else if sql.starts_with("DELETE FROM article_fts WHERE rowid") {
        DELETED.set(DELETED.get() + 1);
    }
}

/// The entries written and deleted by installing `bytes`.
fn writes(library: &Library, bytes: &[u8]) -> (u64, u64) {
    lock(&library.conn).trace(Some(count));
    ADDED.set(0);
    DELETED.set(0);
    install(library, bytes).unwrap();
    lock(&library.conn).trace(None);
    (ADDED.get(), DELETED.get())
}

/// Each article's search entry.
fn entries(library: &Library) -> Vec<(u64, Option<i64>)> {
    let conn = lock(&library.conn);
    let mut stmt = conn
        .prepare("SELECT page_id, fts_rowid FROM articles ORDER BY page_id, fts_rowid")
        .unwrap();
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)? as u64, row.get(1)?)))
        .unwrap();
    rows.map(Result::unwrap).collect()
}

fn entry(library: &Library, page: u64) -> i64 {
    entries(library)
        .into_iter()
        .find_map(|(id, rowid)| (id == page).then_some(rowid).flatten())
        .unwrap()
}

/// What a reader can find, with the ranks to the bit.
fn answers(library: &Library) -> Vec<Vec<(u64, u64, u64)>> {
    [
        "shared",
        "unchanged",
        "revised",
        "first",
        "second",
        "redirect",
        "Old name",
        "New name",
        "Kept name",
        "arrives",
        "leaves",
    ]
    .iter()
    .map(|query| {
        library
            .search(query, 50, TermMatch::All)
            .unwrap()
            .into_iter()
            .map(|(hit, rank)| (hit.key.page_id, hit.revision_id, rank.to_bits()))
            .collect()
    })
    .collect()
}

fn pack(version: u64, articles: Vec<(Article, Vec<&'static str>)>) -> Vec<u8> {
    let mut pack = ArticlePack::new("enwiki/update/01", articles);
    pack.origin = official();
    pack.version = version;
    pack.bytes()
}

fn page(id: u64, revision: u64, text: &str) -> Article {
    article(id, &format!("Page {id}"), revision, text)
}

/// Pages 1 and 2 are the same in both versions, search entry and all. Page 3
/// gains a redirect name, page 4 loses one, page 5 is revised, page 6 leaves
/// and page 7 arrives.
fn old() -> Vec<u8> {
    pack(
        1,
        vec![
            (page(1, 10, "shared unchanged words"), vec![]),
            (page(2, 10, "shared unchanged redirect"), vec!["Kept name"]),
            (page(3, 10, "shared words"), vec![]),
            (page(4, 10, "shared words again"), vec!["Old name"]),
            (page(5, 10, "shared first text"), vec![]),
            (page(6, 10, "shared leaves"), vec![]),
        ],
    )
}

fn new() -> Vec<u8> {
    pack(
        2,
        vec![
            (page(1, 10, "shared unchanged words"), vec![]),
            (page(2, 10, "shared unchanged redirect"), vec!["Kept name"]),
            (page(3, 10, "shared words"), vec!["New name"]),
            (page(4, 10, "shared words again"), vec![]),
            (page(5, 11, "shared second text revised"), vec![]),
            (page(7, 10, "shared arrives"), vec![]),
        ],
    )
}

#[test]
fn an_update_writes_only_the_search_entries_that_change() {
    let updated = open(&temp_root("update-cost"));
    install(&updated, &old()).unwrap();
    let kept = (entry(&updated, 1), entry(&updated, 2));

    // Pages 3, 4, 5 and 7 are written; 3, 4, 5 and 6 are deleted.
    assert_eq!(writes(&updated, &new()), (4, 4));
    assert_eq!((entry(&updated, 1), entry(&updated, 2)), kept);

    let fresh = open(&temp_root("update-cost-fresh"));
    install(&fresh, &new()).unwrap();
    assert_eq!(answers(&updated), answers(&fresh));
    let pages = |library: &Library| -> Vec<(u64, bool)> {
        entries(library)
            .into_iter()
            .map(|(page, rowid)| (page, rowid.is_some()))
            .collect()
    };
    assert_eq!(pages(&updated), pages(&fresh));
    for name in ["Kept name", "Old name", "New name", "Page 6", "Page 7"] {
        assert_eq!(
            updated.lookup_title("enwiki", name).unwrap(),
            fresh.lookup_title("enwiki", name).unwrap(),
            "{name}"
        );
    }
    assert_eq!(updated.check_search(true), SearchHealth::Ready);
    updated.rebuild_search(&|| false, &|_, _| {}).unwrap();
    assert_eq!(answers(&updated), answers(&fresh));
}

/// The same holds for an identical copy in another pack that takes over, and
/// a copy that does not win leaves the entry where it is.
#[test]
fn an_identical_winning_copy_takes_over_the_search_entry() {
    let library = open(&temp_root("update-cost-overlap"));
    let mut first = ArticlePack::new(
        "enwiki/overlap/a",
        vec![(page(1, 10, "shared unchanged words"), vec!["Kept name"])],
    );
    first.version = 2;
    install(&library, &first.bytes()).unwrap();
    let held = entry(&library, 1);

    let mut older = ArticlePack::new(
        "enwiki/overlap/older",
        vec![(page(1, 10, "shared unchanged words"), vec!["Kept name"])],
    );
    older.version = 1;
    assert_eq!(writes(&library, &older.bytes()), (0, 0));
    assert_eq!(entry(&library, 1), held);

    let mut newer = ArticlePack::new(
        "enwiki/overlap/newer",
        vec![(page(1, 10, "shared unchanged words"), vec!["Kept name"])],
    );
    newer.version = 3;
    let newer = newer.bytes();
    assert_eq!(writes(&library, &newer), (0, 0));
    assert_eq!(entry(&library, 1), held);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    // The entry is the newer copy's now: removing it writes the next one's.
    let digest = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.lineage == "enwiki/overlap/newer")
        .unwrap()
        .digest;
    library.remove(&digest).unwrap();
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    assert_eq!(search_titles(&library, "unchanged"), ["Page 1"]);
}
