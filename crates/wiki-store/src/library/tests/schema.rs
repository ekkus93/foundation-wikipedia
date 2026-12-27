//! REM-021.4: the compact schema (version 8) and the migration to it.
//!
//! A version 6 library is made by running the ordinary operations and then
//! moving every row into a database built by version 6's own statements,
//! frozen below, keeping the full-text index byte for byte.

use rusqlite::Connection;

use super::*;
use crate::fault::{self, Op};
use crate::library::schema::{FREE_BYTES, NEW_DATABASE, OLD_DATABASE};
use crate::library::SearchHealth;

/// What `create_schema` ran in version 6 (commit 8da2f612), its saved
/// tables included. A copy, so a change to the library cannot change what a
/// version 6 library was.
const V6_SCHEMA: &str = "
    CREATE TABLE packs (
      digest TEXT PRIMARY KEY,
      kind TEXT NOT NULL CHECK (kind IN ('articles','images')),
      pack_id TEXT NOT NULL,
      project TEXT NOT NULL,
      snapshot TEXT NOT NULL,
      lineage TEXT NOT NULL,
      version INTEGER NOT NULL,
      publisher TEXT,
      key_id TEXT,
      articles INTEGER NOT NULL,
      images INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      image_volumes TEXT NOT NULL,
      text_license TEXT NOT NULL,
      state TEXT NOT NULL
        CHECK (state IN ('staging','ready','missing','untrusted','damaged')),
      authority TEXT NOT NULL
    );
    CREATE TABLE articles (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      title TEXT NOT NULL,
      revision_id INTEGER NOT NULL,
      wikidata_id TEXT,
      frame_offset INTEGER NOT NULL,
      frame_bytes INTEGER NOT NULL,
      frame_sha256 BLOB NOT NULL,
      fts_rowid INTEGER UNIQUE,
      PRIMARY KEY (project, page_id, pack)
    );
    CREATE UNIQUE INDEX official_versions
      ON packs(project, kind, authority, lineage, version)
      WHERE authority <> 'custom';
    CREATE INDEX packs_by_family ON packs(project, kind, authority, lineage);
    CREATE TABLE replacements (
      new TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      old TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      PRIMARY KEY (new, old)
    );
    CREATE INDEX replacements_by_old ON replacements(old);
    CREATE INDEX articles_by_pack ON articles(pack);
    CREATE INDEX articles_by_wikidata ON articles(project, wikidata_id);
    CREATE TABLE titles (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      project TEXT NOT NULL,
      normalized TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      PRIMARY KEY (project, normalized, pack)
    );
    CREATE INDEX titles_by_pack ON titles(pack);
    CREATE TABLE images (
      sha256 BLOB NOT NULL,
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      mime TEXT NOT NULL,
      offset INTEGER NOT NULL,
      bytes INTEGER NOT NULL,
      PRIMARY KEY (sha256, pack)
    );
    CREATE INDEX images_by_pack ON images(pack);
    CREATE TABLE image_volume_of (
      pack TEXT NOT NULL REFERENCES packs(digest) ON DELETE CASCADE,
      sha256 BLOB NOT NULL,
      volume INTEGER NOT NULL,
      PRIMARY KEY (pack, sha256)
    ) WITHOUT ROWID;
    CREATE TABLE search_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
    CREATE TABLE saved (
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      revision_id INTEGER NOT NULL,
      title TEXT NOT NULL,
      saved_at INTEGER NOT NULL,
      record_sha256 BLOB NOT NULL,
      record_bytes INTEGER NOT NULL,
      text_license TEXT,
      PRIMARY KEY (project, page_id)
    );
    CREATE INDEX saved_by_record ON saved(record_sha256);
    CREATE TABLE saved_objects (sha256 BLOB PRIMARY KEY, mime TEXT, bytes INTEGER NOT NULL);
    CREATE TABLE saved_images (
      project TEXT NOT NULL,
      page_id INTEGER NOT NULL,
      sha256 BLOB NOT NULL,
      PRIMARY KEY (project, page_id, sha256),
      FOREIGN KEY (project, page_id) REFERENCES saved(project, page_id)
        ON DELETE CASCADE
    );
    CREATE INDEX saved_images_by_sha ON saved_images(sha256);
    CREATE TABLE saved_files (
      sha256 BLOB PRIMARY KEY,
      state TEXT NOT NULL CHECK (state IN ('pending','reclaim'))
    );";

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

/// Turn the closed library at `root` into the version 6 library the same
/// operations would have left, with `free_rows` rows of 4 KiB written and
/// deleted so it has free pages, as a used library does.
pub(super) fn as_version_6(root: &Path, free_rows: u32) {
    let database = root.join(DATABASE);
    let old = root.join("v6-fixture.sqlite");
    {
        let conn = Connection::open(&database).unwrap();
        // Already version 6 (the code before this change): nothing to do.
        let compact = count(
            &conn,
            "SELECT count(*) FROM pragma_table_info('packs') WHERE name='id'",
        ) == 1;
        if !compact {
            return;
        }
    }
    let conn = Connection::open(&old).unwrap();
    conn.execute_batch(V6_SCHEMA).unwrap();
    conn.execute("ATTACH DATABASE ?1 AS new", [database.to_str().unwrap()])
        .unwrap();
    conn.execute_batch(
        "INSERT INTO packs (rowid,digest,kind,pack_id,project,snapshot,lineage,version,publisher,
             key_id,articles,images,bytes,image_volumes,text_license,state,authority)
           SELECT id,digest,kind,pack_id,project,snapshot,lineage,version,publisher,key_id,
             articles,images,bytes,image_volumes,text_license,state,authority FROM new.packs;
         INSERT INTO articles
           SELECT p.digest,a.project,a.page_id,a.title,a.revision_id,a.wikidata_id,
             a.frame_offset,a.frame_bytes,a.frame_sha256,a.fts_rowid
           FROM new.articles a JOIN new.packs p ON p.id=a.pack;
         INSERT INTO titles SELECT p.digest,t.project,t.normalized,t.page_id
           FROM new.titles t JOIN new.packs p ON p.id=t.pack;
         INSERT INTO images SELECT i.sha256,p.digest,i.mime,i.offset,i.bytes
           FROM new.images i JOIN new.packs p ON p.id=i.pack;
         INSERT INTO image_volume_of SELECT p.digest,m.sha256,m.volume
           FROM new.image_volume_of m JOIN new.packs p ON p.id=m.pack;
         INSERT INTO replacements SELECT n.digest,o.digest FROM new.replacements r
           JOIN new.packs n ON n.id=r.new JOIN new.packs o ON o.id=r.old;
         INSERT INTO search_meta SELECT key,value FROM new.search_meta;
         INSERT INTO saved (project,page_id,revision_id,title,saved_at,record_sha256,
             record_bytes,text_license)
           SELECT project,page_id,revision_id,title,saved_at,record_sha256,record_bytes,
             text_license FROM new.saved;
         INSERT INTO saved_objects SELECT sha256,mime,bytes FROM new.saved_objects;
         INSERT INTO saved_images SELECT project,page_id,sha256 FROM new.saved_images;
         INSERT INTO saved_files SELECT sha256,state FROM new.saved_files;",
    )
    .unwrap();
    let fts: Option<String> = conn
        .query_row(
            "SELECT sql FROM new.sqlite_master WHERE name='article_fts'",
            [],
            |row| row.get(0),
        )
        .ok();
    if let Some(sql) = fts {
        conn.execute_batch(&sql).unwrap();
        for table in ["data", "idx", "docsize", "config"] {
            conn.execute_batch(&format!(
                "DELETE FROM article_fts_{table};
                 INSERT INTO article_fts_{table} SELECT * FROM new.article_fts_{table};"
            ))
            .unwrap();
        }
    }
    conn.execute_batch("DETACH DATABASE new").unwrap();
    conn.execute_batch("CREATE TABLE filler (bytes BLOB)")
        .unwrap();
    for _ in 0..free_rows {
        conn.execute("INSERT INTO filler VALUES (randomblob(4000))", [])
            .unwrap();
    }
    conn.execute_batch("DROP TABLE filler").unwrap();
    conn.pragma_update(None, "user_version", 6).unwrap();
    drop(conn);
    // The app leaves its database in WAL mode.
    let conn = Connection::open(&old).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    drop(conn);
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(root.join(format!("{DATABASE}{suffix}")));
    }
    std::fs::rename(&old, &database).unwrap();
}

/// Everything the library answers about [`used_library`].
pub(super) fn every_answer(library: &Library) -> Vec<String> {
    let mut out = vec![format!("{:?}", library.search_health())];
    let packs = library.packs().unwrap();
    for pack in &packs {
        out.push(format!("{pack:?}"));
        out.push(format!(
            "{:?}",
            library.media_credits(&pack.digest, 50).unwrap()
        ));
        let wanted = [sha(&png(1, 1)), sha(&png(2, 2)), "0".repeat(64)];
        out.push(format!(
            "{:?}",
            library.missing_images(&pack.digest, &wanted).unwrap()
        ));
    }
    for page in 0..60 {
        out.push(format!(
            "{:?}",
            library.article_with_source("enwiki", page).unwrap()
        ));
    }
    for title in [
        "Cell",
        "Mitochondrion",
        "Mitochondria",
        "Powerhouse of the cell",
        "Cell biology",
        "Ribosome",
        "Nothing",
    ] {
        out.push(format!(
            "{title}: {:?}",
            library.lookup_title("enwiki", title).unwrap()
        ));
    }
    for seed in 1..4 {
        out.push(format!(
            "{:?}",
            library.image(&sha(&png(u32::from(seed), seed))).unwrap()
        ));
    }
    if library.search_health() == SearchHealth::Ready {
        for query in ["cell", "unit of life", "energy", "mitochondria", "ribosome"] {
            for terms in [TermMatch::All, TermMatch::Any] {
                out.push(format!(
                    "{query}: {:?}",
                    library.search(query, 10, terms).unwrap()
                ));
                out.push(format!(
                    "{query}: {:?}",
                    library.search_bounded(query, 10, terms).unwrap()
                ));
            }
        }
    }
    out.push(format!("{:?}", library.saved_articles().unwrap()));
    for saved in library.saved_articles().unwrap() {
        let key = ArticleKey {
            project: saved.project.clone(),
            page_id: saved.page_id,
        };
        out.push(format!("{:?}", library.open_saved_article(&key).unwrap()));
    }
    out
}

/// A library with everything a schema holds: two volumes, two article
/// packs sharing a page, an official update that retired a version, a
/// removal and two saved articles.
pub(super) fn used_library(root: &Path) {
    let library = open(root);
    install(
        &library,
        &volume("enwiki/images/01", 1, &[("image/png", png(1, 1))]),
    )
    .unwrap();
    install(
        &library,
        &volume("enwiki/images/02", 1, &[("image/png", png(2, 2))]),
    )
    .unwrap();
    let mut first = biology();
    first.lineage = "enwiki/biology/01";
    first.origin = official();
    install(&library, &first.bytes()).unwrap();
    install(
        &library,
        &ArticlePack::new(
            "enwiki/extra/01",
            vec![
                (article(12, "Cell", 3, "An older cell text."), vec![]),
                (
                    article(40, "Ribosome", 1, "Ribosomes build proteins."),
                    vec!["Ribosomes"],
                ),
            ],
        )
        .bytes(),
    )
    .unwrap();
    // The update: the same family, a newer version with another revision.
    let mut second = biology();
    second.lineage = "enwiki/biology/01";
    second.origin = official();
    second.version = 2;
    second.articles[0].0.revision.revision_id += 100;
    install(&library, &second.bytes()).unwrap();
    let gone = install(
        &library,
        &ArticlePack::new(
            "enwiki/gone/01",
            vec![(article(50, "Gone", 1, "Removed again."), vec![])],
        )
        .bytes(),
    )
    .unwrap();
    library.remove(&gone.digest).unwrap();
    for page in [12, 40] {
        library
            .save_pack_article(
                &ArticleKey {
                    project: "enwiki".into(),
                    page_id: page,
                },
                1_000 + page,
            )
            .unwrap()
            .unwrap();
    }
}

fn pragma(root: &Path, name: &str) -> i64 {
    let conn = Connection::open(root.join(DATABASE)).unwrap();
    count(&conn, &format!("PRAGMA {name}"))
}

/// Version 8 keys every table on an integer pack id.
fn assert_compact(root: &Path) {
    assert_eq!(pragma(root, "user_version"), 8);
    assert_eq!(pragma(root, "auto_vacuum"), 2, "incremental");
    let conn = Connection::open(root.join(DATABASE)).unwrap();
    for table in ["articles", "titles", "images", "image_volume_of"] {
        let kind: String = conn
            .query_row(
                &format!("SELECT type FROM pragma_table_info('{table}') WHERE name='pack'"),
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kind, "INTEGER", "{table}");
    }
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_master
             WHERE name IN ('articles_by_wikidata','images_by_pack','filler')"
        ),
        0
    );
}

#[test]
fn a_fresh_library_is_created_compact() {
    let root = temp_root("fresh-v8");
    drop(open(&root));
    assert_compact(&root);
}

#[test]
fn a_version_6_library_migrates_and_answers_the_same() {
    let root = temp_root("migrate-v6");
    used_library(&root);
    let expected = every_answer(&open(&root));
    as_version_6(&root, 2_000);
    let before = std::fs::metadata(root.join(DATABASE)).unwrap().len();
    {
        let library = open(&root);
        assert_eq!(every_answer(&library), expected);
        assert_eq!(
            library.check_search(true),
            SearchHealth::Ready,
            "the copied index passes SQLite's own check"
        );
    }
    assert_compact(&root);
    assert_eq!(pragma(&root, "freelist_count"), 0);
    let after = std::fs::metadata(root.join(DATABASE)).unwrap().len();
    assert!(after + 6_000_000 < before, "{after} of {before}");
    // And it goes on working: an update, a removal, another open.
    let library = open(&root);
    let extra = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.lineage == "enwiki/extra/01")
        .unwrap();
    library.remove(&extra.digest).unwrap();
    assert_eq!(library.packs().unwrap().len(), 3, "without the extra pack");
    assert!(search_titles(&library, "ribosomes").is_empty());
    assert_eq!(library.check_search(true), SearchHealth::Ready);
}

thread_local! {
    static STATEMENTS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record(sql: &str) {
    STATEMENTS.with(|statements| statements.borrow_mut().push(sql.to_owned()));
}

/// The tables that grow with the library.
const LARGE_TABLES: [&str; 5] = ["articles", "titles", "images", "image_volume_of", "docsize"];

/// Every statement the library runs on its read, install, update and removal
/// paths searches the large tables by an index; none walks one.
#[test]
fn no_statement_walks_a_large_table() {
    let root = temp_root("plans");
    used_library(&root);
    let library = open(&root);
    library.conn.lock().unwrap().trace(Some(record));
    let _ = every_answer(&library);
    let pack = install(
        &library,
        &ArticlePack::new(
            "enwiki/plans/01",
            vec![(article(70, "Plan", 1, "A planned cell."), vec!["Plans"])],
        )
        .bytes(),
    )
    .unwrap();
    assert!(library.article_pack("enwiki", 70).unwrap().is_some());
    library
        .visit_articles::<LibraryError>(&pack.digest, |_| Ok(()))
        .unwrap();
    library
        .saved_images_to_add(&ArticleKey {
            project: "enwiki".into(),
            page_id: 12,
        })
        .unwrap();
    library.remove(&pack.digest).unwrap();
    let conn = library.conn.lock().unwrap();
    for (sql, index) in [
        (
            crate::library::REDIRECT_TITLES_SQL,
            "titles_by_pack (pack=? AND page_id=?)",
        ),
        (
            "SELECT i.bytes FROM images i CROSS JOIN packs p ON p.id=i.pack
             WHERE i.sha256=?1 AND p.state='ready' ORDER BY p.digest",
            "images_by_sha (sha256=?)",
        ),
    ] {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let plan: Vec<String> = stmt
            .query_map(
                rusqlite::params_from_iter(vec![1; stmt.parameter_count()]),
                |row| row.get(3),
            )
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(plan.iter().any(|step| step.contains(index)), "{plan:#?}");
    }
    let mut statements = STATEMENTS.with(|statements| statements.take());
    statements.sort();
    statements.dedup();
    assert!(statements.len() > 40, "{}", statements.len());
    for sql in statements {
        // The counts behind `check_search` read every entry by design, and
        // FTS5's own statements on its own tables are not ours.
        let counted = sql.contains("count(*) FROM articles")
            || sql.contains("SELECT DISTINCT a.project, a.page_id FROM articles")
            || sql.contains("article_fts_")
            || sql.starts_with("--");
        let Ok(mut stmt) = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")) else {
            continue;
        };
        let plan: Vec<String> = stmt
            .query_map([], |row| row.get(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for step in &plan {
            let Some(rest) = step.strip_prefix("SCAN ") else {
                continue;
            };
            let name = rest.split(' ').next().unwrap();
            let large = LARGE_TABLES.iter().any(|table| name.ends_with(table))
                || ["a", "t", "i", "m", "o", "n"].contains(&name);
            assert!(!large || counted, "{sql}\n{plan:#?}");
        }
        // A search by the project alone walks everything the library holds.
        assert!(
            counted || !plan.iter().any(|step| step.ends_with("(project=?)")),
            "{sql}\n{plan:#?}"
        );
    }
}

/// Removing a pack makes SQLite look for its rows in every table that refers
/// to packs, and in those that refer to them: each needs an index that
/// begins with the referring columns.
#[test]
fn every_foreign_key_has_an_index() {
    let root = temp_root("fk-index");
    let library = open(&root);
    let conn = library.conn.lock().unwrap();
    let strings = |sql: &str| -> Vec<String> {
        let mut stmt = conn.prepare(sql).unwrap();
        stmt.query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let mut keys = 0;
    for table in strings("SELECT name FROM sqlite_master WHERE type='table'") {
        for column in strings(&format!(
            "SELECT \"from\" FROM pragma_foreign_key_list('{table}') WHERE seq=0"
        )) {
            keys += 1;
            let leading = strings(&format!(
                "SELECT i.name FROM pragma_index_list('{table}') l
                 JOIN pragma_index_info(l.name) i ON i.seqno=0"
            ));
            assert!(leading.contains(&column), "{table}.{column}: {leading:?}");
        }
    }
    assert_eq!(keys, 7);
}

/// The version 6 fixture of [`used_library`] and what it answers.
fn fixture(name: &str) -> (PathBuf, Vec<String>) {
    let root = temp_root(name);
    used_library(&root);
    let expected = every_answer(&open(&root));
    as_version_6(&root, 50);
    (root, expected)
}

fn copy_of(fixture: &Path, name: &str) -> PathBuf {
    let root = temp_root(name);
    std::fs::remove_dir(&root).unwrap();
    copy_tree(fixture, &root);
    root
}

/// The library at `root` opens at version 8, answers as before, and keeps no
/// other database file.
fn opens_as_before(root: &Path, expected: &[String], at: &str) {
    {
        let library = open(root);
        assert_eq!(every_answer(&library), expected, "{at}");
    }
    assert_compact(root);
    for name in [NEW_DATABASE, OLD_DATABASE] {
        assert!(!root.join(name).exists(), "{at}: {name} is left");
    }
}

#[test]
fn a_migration_that_fails_at_any_step_finishes_at_a_later_open() {
    let (base, expected) = fixture("migrate-faults");
    for op in [Op::Commit, Op::Sync, Op::Rename, Op::DirSync, Op::Remove] {
        for nth in 0.. {
            let root = copy_of(&base, "migrate-fault");
            fault::arm(op, nth, 5);
            drop(Library::open(&root, &keyring()));
            let fired = fault::disarm();
            opens_as_before(&root, &expected, &format!("{op:?} {nth}"));
            std::fs::remove_dir_all(&root).unwrap();
            if !fired {
                assert!(nth > 0, "{op:?} is never reached");
                break;
            }
        }
    }
}

#[test]
fn a_migration_whose_storage_goes_away_finishes_at_a_later_open() {
    let (base, expected) = fixture("migrate-gone");
    for nth in 0.. {
        let root = copy_of(&base, "migrate-gone-copy");
        fault::arm_storage_gone(nth, 5);
        drop(Library::open(&root, &keyring()));
        let fired = fault::disarm();
        opens_as_before(&root, &expected, &format!("gone after {nth}"));
        std::fs::remove_dir_all(&root).unwrap();
        if !fired {
            break;
        }
    }
}

const KILL_ROOT: &str = "WIKI_LIBRARY_UPGRADE_ROOT";
/// `op <n>` or `progress <n>`: where the child ends itself.
const KILL_AT: &str = "WIKI_LIBRARY_UPGRADE_KILL";

/// The process the kill test ends; does nothing when run as a test.
#[test]
fn migration_child() {
    let (Ok(root), Ok(at)) = (std::env::var(KILL_ROOT), std::env::var(KILL_AT)) else {
        return;
    };
    let (kind, nth) = at.split_once(' ').unwrap();
    let nth: u32 = nth.parse().unwrap();
    let calls = std::cell::Cell::new(0);
    if kind == "op" {
        fault::arm_kill(nth);
    }
    let progress = |_, _| {
        if kind == "progress" && calls.replace(calls.get() + 1) == nth {
            std::process::abort();
        }
    };
    Library::open_with_progress(Path::new(&root), &keyring(), &progress).unwrap();
}

/// A process ended before each write step, and part of the way through the
/// copy, leaves a library the next open reads whole.
#[test]
fn a_migration_killed_anywhere_finishes_at_a_later_open() {
    let (base, expected) = fixture("migrate-kill");
    for kind in ["progress", "op"] {
        for nth in 0.. {
            let root = copy_of(&base, "migrate-killed");
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "library::tests::schema::migration_child"])
                .env(KILL_ROOT, &root)
                .env(KILL_AT, format!("{kind} {nth}"))
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap();
            opens_as_before(&root, &expected, &format!("killed at {kind} {nth}"));
            std::fs::remove_dir_all(&root).unwrap();
            if status.success() {
                assert!(nth > 3, "{kind}: only {nth} steps");
                break;
            }
        }
    }
}

/// The states a power loss can leave, a half-written new database included.
#[test]
fn what_an_interrupted_migration_leaves_is_finished_or_discarded() {
    let (base, expected) = fixture("migrate-states");
    let migrated = copy_of(&base, "migrate-states-new");
    drop(open(&migrated));
    let new = std::fs::read(migrated.join(DATABASE)).unwrap();
    let half = &new[..new.len() / 2];
    let old = std::fs::read(base.join(DATABASE)).unwrap();
    type Files<'a> = &'a [(&'a str, &'a [u8])];
    let states: [(&str, Files); 5] = [
        ("half written", &[(DATABASE, &old), (NEW_DATABASE, half)]),
        ("written", &[(DATABASE, &old), (NEW_DATABASE, &new)]),
        (
            "between renames",
            &[(OLD_DATABASE, &old), (NEW_DATABASE, &new)],
        ),
        ("new one lost", &[(OLD_DATABASE, &old)]),
        ("old one left", &[(DATABASE, &new), (OLD_DATABASE, &old)]),
    ];
    for (at, files) in states {
        let root = copy_of(&base, "migrate-state");
        std::fs::remove_file(root.join(DATABASE)).unwrap();
        for (name, bytes) in files {
            std::fs::write(root.join(name), bytes).unwrap();
        }
        opens_as_before(&root, &expected, at);
    }
}

#[test]
fn a_migration_without_room_is_refused_and_changes_nothing() {
    let (root, expected) = fixture("migrate-full");
    let before = std::fs::read(root.join(DATABASE)).unwrap();
    FREE_BYTES.set(Some(1 << 20));
    let refused = Library::open(&root, &keyring());
    FREE_BYTES.set(None);
    match refused {
        Err(LibraryError::NoRoomToUpgrade { needed, free }) => {
            assert_eq!(free, 1 << 20);
            assert!(needed > 64 << 20);
        }
        Err(other) => panic!("expected NoRoomToUpgrade, got {other}"),
        Ok(_) => panic!("migrated without room"),
    }
    assert_eq!(std::fs::read(root.join(DATABASE)).unwrap(), before);
    assert!(!root.join(NEW_DATABASE).exists());
    opens_as_before(&root, &expected, "with room");
}

#[test]
fn a_migration_reports_its_progress_and_only_a_migration() {
    let (root, _) = fixture("migrate-progress");
    let seen = std::cell::RefCell::new(Vec::new());
    let report = |done, total| seen.borrow_mut().push((done, total));
    drop(Library::open_with_progress(&root, &keyring(), &report).unwrap());
    let calls = seen.take();
    let (done, total) = *calls.last().unwrap();
    assert_eq!(done, total);
    // Said at once, before the rows are counted, which itself takes minutes
    // on a large library: the apps must know an upgrade is running.
    assert_eq!(calls[0], (0, 0));
    assert!(total > 0 && calls[1] == (0, total));
    assert!(calls.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    drop(Library::open_with_progress(&root, &keyring(), &report).unwrap());
    assert!(seen.borrow().is_empty());
}

/// An index too damaged to copy does not keep the library shut: everything
/// else is migrated and search asks to be rebuilt.
#[test]
fn an_unreadable_index_is_left_out_of_the_migration() {
    let (root, expected) = fixture("migrate-damaged-index");
    let database = root.join(DATABASE);
    let (page, size) = {
        let conn = Connection::open(&database).unwrap();
        let page = count(
            &conn,
            "SELECT rootpage FROM sqlite_master WHERE name='article_fts_data'",
        );
        (page as usize, count(&conn, "PRAGMA page_size") as usize)
    };
    let mut bytes = std::fs::read(&database).unwrap();
    bytes[(page - 1) * size..page * size].fill(0xA5);
    std::fs::write(&database, bytes).unwrap();
    let library = open(&root);
    assert!(matches!(
        library.search_health(),
        SearchHealth::NeedsRebuild(_)
    ));
    assert!(library.article("enwiki", 40).unwrap().is_some());
    quiet_rebuild(&library);
    assert_eq!(library.packs().unwrap().len(), 4);
    assert_eq!(every_answer(&library).len(), expected.len());
    assert_eq!(library.check_search(true), SearchHealth::Ready);
}

/// The split layout (REM-021.5): the index's file, its binding and its
/// change counter carry over, so nothing is rebuilt.
#[test]
fn a_library_with_its_index_apart_migrates_without_a_rebuild() {
    let root = temp_root("migrate-split");
    let index = temp_root("migrate-split-index");
    let split = || Library::open_with_search_dir(&root, &keyring(), &index).unwrap();
    install(&split(), &biology().bytes()).unwrap();
    let expected = every_answer(&split());
    as_version_6(&root, 0);
    let library = split();
    assert_eq!(library.search_health(), SearchHealth::Ready);
    assert_eq!(every_answer(&library), expected);
    assert_eq!(library.check_search(true), SearchHealth::Ready);
}

#[test]
fn free_pages_are_given_back_in_steps() {
    let root = temp_root("reclaim");
    used_library(&root);
    let library = open(&root);
    let expected = every_answer(&library);
    library
        .conn
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TABLE filler (bytes BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 4000)
             INSERT INTO filler SELECT randomblob(4000) FROM n;
             DROP TABLE filler;",
        )
        .unwrap();
    let pages =
        |name: &str| -> i64 { count(&library.conn.lock().unwrap(), &format!("PRAGMA {name}")) };
    let free = pages("freelist_count");
    assert!(free > 4_000);
    // Below what is worth keeping, and when stopped, nothing is released.
    library.merge_search_index(&|| false).unwrap();
    library.reclaim_beyond(0, &|| true).unwrap();
    let before = pages("page_count");
    assert!(pages("freelist_count") >= 4_000);
    library.reclaim_beyond(0, &|| false).unwrap();
    assert!(pages("freelist_count") <= pages("page_count") / 16);
    assert!(pages("page_count") < before - 3_500);
    assert_eq!(every_answer(&library), expected);
}

/// REM-022: released pages leave the file when the reclaim returns, not at
/// whatever later checkpoint: the apps may never close the library.
#[test]
fn given_back_pages_leave_the_file_at_once() {
    let root = temp_root("reclaim-file");
    used_library(&root);
    let library = open(&root);
    // Larger than what is worth keeping free, and all in the database file.
    library
        .conn
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TABLE filler (bytes BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 4000)
             INSERT INTO filler SELECT randomblob(4000) FROM n;
             DROP TABLE filler;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
    // A read just before, as an app has made: its connection is idle.
    every_answer(&library);
    let file = || {
        std::fs::metadata(root.join("library.sqlite"))
            .unwrap()
            .len()
    };
    let before = file();

    library.reclaim_beyond(0, &|| false).unwrap();

    let conn = library.conn.lock().unwrap();
    let pages = count(&conn, "PRAGMA page_count") * count(&conn, "PRAGMA page_size");
    assert!(file() < before - 3_500 * 4_096, "{before} -> {}", file());
    assert_eq!(file(), pages as u64);
}
