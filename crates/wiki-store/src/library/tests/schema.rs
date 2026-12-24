//! REM-021.4: the compact schema (version 8) and the migration to it.
//!
//! A version 6 library is made by running the ordinary operations and then
//! moving every row into a database built by version 6's own statements,
//! frozen below, keeping the full-text index byte for byte.

use rusqlite::Connection;

use super::*;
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
    assert!(library.article("enwiki", 40).unwrap().is_none());
    assert_eq!(library.check_search(true), SearchHealth::Ready);
}
