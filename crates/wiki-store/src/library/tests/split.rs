//! REM-021.5: the search index in its own file, apart from the library.

use super::*;
use crate::library::{SearchHealth, SearchProblem};

const MISSING: SearchHealth = SearchHealth::NeedsRebuild(SearchProblem::Missing);

fn cell_key() -> ArticleKey {
    ArticleKey {
        project: "enwiki".into(),
        page_id: 12,
    }
}

fn open_split(root: &Path, index: &Path) -> Library {
    Library::open_with_search_dir(root, &keyring(), index).unwrap()
}

fn rebuild(library: &Library) {
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    assert_eq!(library.check_search(true), SearchHealth::Ready);
}

/// A scalar of the library database, read with the library closed.
fn query(database: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(database)
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

fn has_index_table(database: &Path) -> bool {
    query(
        database,
        "SELECT count(*) FROM sqlite_master WHERE name='article_fts'",
    ) == 1
}

fn binding(root: &Path) -> i64 {
    query(
        &root.join(DATABASE),
        "SELECT value FROM search_meta WHERE key='split_binding'",
    )
}

/// A split library holding the biology pack and a saved article.
fn populated(name: &str) -> (PathBuf, PathBuf) {
    let root = temp_root(name);
    let index = temp_root(&format!("{name}-index"));
    let library = open_split(&root, &index);
    install(&library, &biology().bytes()).unwrap();
    library.save_pack_article(&cell_key(), 1).unwrap().unwrap();
    (root, index)
}

/// Nothing but search depends on the index.
fn assert_content_kept(library: &Library) {
    assert_eq!(library.packs().unwrap().len(), 1);
    assert!(library.article("enwiki", 40).unwrap().is_some());
    assert_eq!(library.saved_articles().unwrap().len(), 1);
    assert!(library.open_saved_article(&cell_key()).unwrap().is_some());
}

fn assert_needs_rebuild_then_recovers(library: &Library) {
    assert_eq!(library.search_health(), MISSING);
    assert!(matches!(
        library.search("basic", 5, TermMatch::Any),
        Err(LibraryError::SearchNeedsRebuild(_))
    ));
    assert_content_kept(library);
    rebuild(library);
    assert_eq!(search_titles(library, "basic"), vec!["Cell"]);
}

#[test]
fn the_index_is_kept_only_in_its_own_directory() {
    let (root, index) = populated("split-basic");
    let bound = binding(&root);
    let library = open_split(&root, &index);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
    library.merge_search_index(&|| false).unwrap();
    library.warm_search(&|| false).unwrap();
    assert_eq!(library.check_search(true), SearchHealth::Ready);
    drop(library);
    assert_eq!(binding(&root), bound, "an unchanged index was emptied");
    assert!(!has_index_table(&root.join(DATABASE)));
    assert!(has_index_table(&index.join("search-index.sqlite")));
}

#[test]
fn a_rebuild_keeps_the_index_in_its_own_directory() {
    let (root, index) = populated("split-rebuild");
    let library = open_split(&root, &index);
    rebuild(&library);
    drop(library);
    assert!(!has_index_table(&root.join(DATABASE)));
    let library = open_split(&root, &index);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(search_titles(&library, "energy"), vec!["Mitochondrion"]);
}

#[test]
fn every_change_to_what_is_indexed_advances_both_files() {
    let root = temp_root("split-generation");
    let index = temp_root("split-generation-index");
    let generations = || {
        (
            query(
                &root.join(DATABASE),
                "SELECT value FROM search_meta WHERE key='split_generation'",
            ),
            query(
                &index.join("search-index.sqlite"),
                "SELECT generation FROM search_stamp",
            ),
        )
    };
    let library = open_split(&root, &index);
    let pack = install(&library, &biology().bytes()).unwrap();
    drop(library);
    let installed = generations();
    assert_eq!(installed.0, installed.1);
    assert!(installed.0 > 0);
    let library = open_split(&root, &index);
    library.remove(&pack.digest).unwrap();
    drop(library);
    let removed = generations();
    assert_eq!(removed.0, removed.1);
    assert!(removed.0 > installed.0);
}

#[test]
fn a_lost_index_loses_nothing_else() {
    let (root, index) = populated("split-lost");
    std::fs::remove_dir_all(&index).unwrap();
    let library = open_split(&root, &index);
    assert_needs_rebuild_then_recovers(&library);
}

#[test]
fn a_damaged_index_file_is_replaced() {
    let (root, index) = populated("split-damaged");
    std::fs::write(index.join("search-index.sqlite"), [0x5a; 8192]).unwrap();
    let library = open_split(&root, &index);
    assert_needs_rebuild_then_recovers(&library);
}

#[test]
fn another_librarys_index_is_not_used() {
    let (root, _) = populated("split-mismatch");
    let (_, other) = populated("split-mismatch-other");
    let library = open_split(&root, &other);
    assert_needs_rebuild_then_recovers(&library);
}

#[test]
fn an_index_from_before_a_change_is_not_used() {
    let (root, index) = populated("split-stale");
    let file = index.join("search-index.sqlite");
    let old = std::fs::read(&file).unwrap();
    let library = open_split(&root, &index);
    let newer = ArticlePack::new(
        "enwiki/cells/01",
        vec![(
            article(77, "Ribosome", 1, "Ribosomes build proteins."),
            vec![],
        )],
    );
    install(&library, &newer.bytes()).unwrap();
    drop(library);
    // As after a crash that committed the library but not the index.
    std::fs::write(&file, old).unwrap();
    let library = open_split(&root, &index);
    assert_eq!(library.search_health(), MISSING);
    assert_eq!(library.packs().unwrap().len(), 2);
    // An install still works before the rebuild.
    let third = ArticlePack::new(
        "enwiki/genes/01",
        vec![(article(78, "Gene", 1, "A gene is inherited."), vec![])],
    );
    install(&library, &third.bytes()).unwrap();
    rebuild(&library);
    assert_eq!(search_titles(&library, "proteins"), vec!["Ribosome"]);
    assert_eq!(search_titles(&library, "inherited"), vec!["Gene"]);
}

#[test]
fn an_interrupted_install_is_discarded_from_both_files() {
    let (root, index) = populated("split-crash");
    let conn = rusqlite::Connection::open(root.join(DATABASE)).unwrap();
    conn.execute("UPDATE packs SET state='staging'", [])
        .unwrap();
    drop(conn);
    let library = open_split(&root, &index);
    assert!(library.packs().unwrap().is_empty());
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert!(search_titles(&library, "cell").is_empty());
    assert_eq!(library.saved_articles().unwrap().len(), 1);
    drop(library);
    assert_eq!(
        query(
            &index.join("search-index.sqlite"),
            "SELECT count(*) FROM article_fts"
        ),
        0
    );
}

#[test]
fn an_index_in_the_library_database_is_moved_by_rebuilding_it() {
    let root = temp_root("split-convert");
    let index = temp_root("split-convert-index");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    library.save_pack_article(&cell_key(), 1).unwrap().unwrap();
    drop(library);
    let library = open_split(&root, &index);
    assert_needs_rebuild_then_recovers(&library);
    drop(library);
    assert!(!has_index_table(&root.join(DATABASE)));
}

#[test]
fn opening_a_split_library_without_its_index_never_reports_an_empty_search() {
    let (root, index) = populated("split-back");
    let library = open(&root);
    assert_needs_rebuild_then_recovers(&library);
    drop(library);
    // And splitting it again does not trust the old index file.
    let library = open_split(&root, &index);
    assert_needs_rebuild_then_recovers(&library);
}

#[test]
fn an_unusable_index_directory_refuses_to_open_and_changes_nothing() {
    let root = temp_root("split-unusable");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    drop(library);
    let blocked = temp_root("split-unusable-index").join("file");
    std::fs::write(&blocked, b"not a directory").unwrap();
    assert!(Library::open_with_search_dir(&root, &keyring(), &blocked).is_err());
    let library = open(&root);
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
}

#[test]
fn a_library_opened_without_the_split_is_laid_out_as_before() {
    let root = temp_root("split-default");
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    drop(library);
    assert_eq!(
        files_in(&root),
        [
            "images",
            "incoming",
            "library.lock",
            "library.sqlite",
            "packs",
            "saved-objects"
        ]
    );
    let database = root.join(DATABASE);
    assert!(has_index_table(&database));
    assert_eq!(
        query(
            &database,
            "SELECT count(*) FROM search_meta WHERE key LIKE 'split%'"
        ),
        0
    );
    assert_eq!(
        query(
            &database,
            "SELECT value FROM search_meta WHERE key='verified'"
        ),
        0
    );
}

#[test]
fn a_split_library_opened_without_its_index_still_installs_before_the_rebuild() {
    let (root, _) = populated("split-back-install");
    let library = open(&root);
    // The entries the articles named are in the other file: a new entry
    // here must not collide with them.
    let newer = ArticlePack::new(
        "enwiki/cells/01",
        vec![(
            article(77, "Ribosome", 1, "Ribosomes build proteins."),
            vec![],
        )],
    );
    install(&library, &newer.bytes()).unwrap();
    rebuild(&library);
    assert_eq!(search_titles(&library, "proteins"), vec!["Ribosome"]);
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
}
