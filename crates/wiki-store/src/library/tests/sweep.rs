//! REM-009.5: a process-kill sweep over the write path and schema 8
//! (REM-021.3, REM-021.4). It extends the kill harness of `kill.rs`: a child
//! process (this test binary again) runs one operation on a copy of a base
//! library and is ended
//!
//! - before each write, sync, rename, directory sync, removal and commit the
//!   operation makes (`fault::arm_kill`),
//! - during the recovery at the open that follows such a kill, and
//! - at seeded random times (SIGKILL; TerminateProcess on Windows).
//!
//! The parent then opens the library as an app does, and requires its state
//! to be one of the states the operation passes through when nothing is
//! killed (never a mix), its packs to verify, its databases to pass SQLite's
//! and FTS5's integrity checks, no orphan row or file to remain, the totals
//! bm25 ranks with to be those of the entries the index holds (REM-022), and
//! the interrupted operation, repeated, to reach the same end state.
//!
//! Killing a process keeps the operating system's page cache, so these say
//! nothing about power loss. The write-ahead log test below imitates the part
//! of a power loss the design allows: the latest commits at `synchronous =
//! NORMAL` disappearing.
//!
//! An ordinary run is short (a few seconds: a sample of the steps). Set
//! `WIKI_KILL_SWEEP=long` for every step and `WIKI_KILL_ITERS` timed kills
//! per operation (default 200), `WIKI_KILL_SEED` to change the times,
//! `WIKI_KILL_OPS=a,b` to run only some operations.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use wiki_pack_format::signature::TrustedKey;
use wiki_pack_format::v2::image_volume_map::{self, IMAGE_VOLUME_MAP};

use super::kill::assert_settled;
use super::schema::as_version_6;
use super::*;
use crate::library::{PackState, SearchHealth};
use crate::search_index::query_expression_matching;

const OP_ENV: &str = "WIKI_SWEEP_OP";
const SPLIT_ENV: &str = "WIKI_SWEEP_SPLIT";
const DIR_ENV: &str = "WIKI_SWEEP_DIR";
/// Kill before the nth (from 0) write step of the operation.
const STEP_ENV: &str = "WIKI_SWEEP_STEP";
/// Kill before the nth write step of the open alone (recovery).
const OPEN_STEP_ENV: &str = "WIKI_SWEEP_OPEN_STEP";
/// Write the kind of each step of the operation to this file.
const TRACE_ENV: &str = "WIKI_SWEEP_TRACE";

const PROJECT: &str = "enwiki";

fn long() -> bool {
    std::env::var("WIKI_KILL_SWEEP").is_ok_and(|value| value == "long")
}

fn env_number(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .map(|value| value.parse().expect("a number"))
        .unwrap_or(default)
}

/// splitmix64, so the kill times follow from the seed.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

// ---- the synthetic packs ------------------------------------------------

fn page(page_id: u64, revision: u64) -> Article {
    let text = format!(
        "page {page_id} alpha{} beta{} gamma{revision} delta epsilon common words about \
         orbit{} and membrane{} energy theorem{}",
        page_id % 7,
        page_id % 13,
        page_id % 5,
        page_id % 11,
        revision % 3,
    );
    article(page_id, &format!("Page {page_id}"), revision, &text)
}

fn pack(
    lineage: &'static str,
    version: u64,
    signed: bool,
    pages: impl Iterator<Item = (u64, u64)>,
) -> ArticlePack {
    let mut pack = ArticlePack::new(
        lineage,
        pages
            .map(|(id, revision)| {
                let redirect: Vec<&'static str> = if id % 10 == 0 {
                    vec![Box::leak(format!("Redirect {id}").into_boxed_str())]
                } else {
                    vec![]
                };
                (page(id, revision), redirect)
            })
            .collect(),
    );
    pack.version = version;
    if signed {
        pack.origin = official();
    }
    pack
}

/// 300 pages: two batches of 256.
fn family(version: u64) -> Vec<u8> {
    let pages: Vec<(u64, u64)> = if version == 1 {
        (1..=300).map(|id| (id, 100)).collect()
    } else {
        // Drops 281..=300, adds 301..=320, revises every third page.
        (1..=280)
            .chain(301..=320)
            .map(|id| (id, if id % 3 == 0 { 200 } else { 100 }))
            .collect()
    };
    pack("enwiki/sweep/physics", version, true, pages.into_iter()).bytes()
}

/// Custom pack overlapping the family: newer copies of some pages, older of
/// others.
fn other() -> Vec<u8> {
    pack(
        "enwiki/sweep/other",
        1,
        false,
        (250..=330).map(|id| (id, if id % 2 == 0 { 150 } else { 50 })),
    )
    .bytes()
}

fn notes(version: u64) -> Vec<u8> {
    pack(
        "enwiki/sweep/notes",
        version,
        false,
        (600..600 + 270 + version).map(|id| (id, 100 + version)),
    )
    .bytes()
}

/// 2,100 images: two batches of 2,000.
fn images() -> Vec<(&'static str, Vec<u8>)> {
    (1..=2_100).map(|n| ("image/png", png(n, 3))).collect()
}

const VOLUME: &str = "enwiki/images/sweep";

fn sweep_volume() -> Vec<u8> {
    volume(VOLUME, 1, &images())
}

/// A pack with an image-volume map, overlapping the family and `other`.
fn mapped() -> Vec<u8> {
    let mut pack = pack(
        "enwiki/sweep/mapped",
        1,
        false,
        (200..=260).chain(400..=660).map(|id| (id, 120)),
    );
    pack.volumes = vec![VOLUME];
    let (mut manifest, mut contents) = pack.parts();
    let mut entries: Vec<([u8; 32], u16)> = (1..=40)
        .map(|n| (Sha256::digest(png(n, 3)).into(), 0))
        .collect();
    let map = image_volume_map::encode(&mut entries, 1).unwrap();
    manifest.objects.push(object(IMAGE_VOLUME_MAP, &map));
    contents.push((IMAGE_VOLUME_MAP.to_string(), map));
    write(&manifest, &contents)
}

fn small(n: u64) -> Vec<u8> {
    pack(
        Box::leak(format!("enwiki/sweep/small{n}").into_boxed_str()),
        1,
        false,
        (1000 + n * 20..1000 + n * 20 + 30).map(|id| (id, 100 + n)),
    )
    .bytes()
}

// ---- the operations -----------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    /// Install the named synthetic pack by streaming it.
    Install(&'static str),
    /// Install it with `install_file`, from a copy that is moved in.
    Adopt(&'static str),
    /// Install notes version 2, replacing notes version 1.
    Replace,
    /// Remove every pack of this lineage.
    Remove(&'static str),
    Merge,
    Rebuild,
}

fn file_name(name: &str) -> &std::ffi::OsStr {
    Path::new(name).file_name().unwrap()
}

fn named(name: &str) -> Vec<u8> {
    if Path::new(name).is_absolute() {
        return std::fs::read(name).unwrap();
    }
    match name {
        "family1" => family(1),
        "family2" => family(2),
        "other" => other(),
        "notes2" => notes(2),
        "mapped" => mapped(),
        "volume" => sweep_volume(),
        other => panic!("unknown pack {other}"),
    }
}

struct Operation {
    name: &'static str,
    steps: Vec<Step>,
}

/// Set for the run over real packs: the packs, by role.
const REAL_BASE_ENV: &str = "WIKI_KILL_REAL_BASE";
const REAL_INSTALL_ENV: &str = "WIKI_KILL_REAL_INSTALL";
const REAL_UPDATE_ENV: &str = "WIKI_KILL_REAL_UPDATE";

fn real() -> bool {
    std::env::var_os(REAL_BASE_ENV).is_some()
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn real_pack(env: &str) -> &'static str {
    leak(std::env::var(env).unwrap_or_else(|_| panic!("{env}")))
}

fn real_base() -> Vec<PathBuf> {
    std::env::split_paths(&std::env::var_os(REAL_BASE_ENV).unwrap()).collect()
}

/// The lineage in a pack file's header.
fn lineage_of(path: &Path) -> &'static str {
    let file = std::fs::File::open(path).unwrap();
    let bytes = file.metadata().unwrap().len();
    let header =
        wiki_pack_format::v2::container::read_header(&mut std::io::BufReader::new(file), bytes)
            .unwrap();
    leak(header.manifest.lineage)
}

/// `migrate` has no steps: opening the version 6 base is the operation.
fn operations() -> Vec<Operation> {
    let op = |name, steps: &[Step]| Operation {
        name,
        steps: steps.to_vec(),
    };
    if real() {
        let install = Step::Install(real_pack(REAL_INSTALL_ENV));
        let update = Step::Install(real_pack(REAL_UPDATE_ENV));
        // The update replaces the pack of its own lineage in the base.
        let updated = lineage_of(Path::new(real_pack(REAL_UPDATE_ENV)));
        return vec![
            op("install", &[install]),
            op("adopt", &[Step::Adopt(real_pack(REAL_INSTALL_ENV))]),
            op("update", &[update]),
            op("batch", &[install, update, Step::Merge]),
            op("remove", &[Step::Remove(updated)]),
            op("merge", &[Step::Merge]),
            op("recount", &[Step::Merge]),
            op("rebuild", &[Step::Rebuild]),
            op("migrate", &[]),
        ];
    }
    vec![
        op("install", &[Step::Install("mapped")]),
        op("adopt", &[Step::Adopt("mapped")]),
        op("volume", &[Step::Install("volume")]),
        op("update", &[Step::Install("family2")]),
        op("replace", &[Step::Replace]),
        op(
            "batch",
            &[
                Step::Install("mapped"),
                Step::Install("family2"),
                Step::Install("volume"),
                Step::Merge,
            ],
        ),
        op("remove", &[Step::Remove("enwiki/sweep/physics")]),
        op("merge", &[Step::Merge]),
        // The merge's repair of totals an app without them left.
        op("recount", &[Step::Merge]),
        // REM-021.6: installs that merge in steps as they go, an update
        // deleting entries meanwhile (`build_base` makes the segments small).
        op(
            "paydown",
            &[
                Step::Install("mapped"),
                Step::Install("family2"),
                Step::Merge,
            ],
        ),
        op("rebuild", &[Step::Rebuild]),
        op("repair", &[Step::Rebuild]),
        op("restore", &[Step::Install("family1")]),
        op("migrate", &[]),
    ]
}

fn operation(name: &str) -> Operation {
    operations().into_iter().find(|op| op.name == name).unwrap()
}

/// Where a library under test lives: `dir/root`, its index in `dir/index`
/// when split (REM-021.5), and `dir/downloads` for files to adopt.
#[derive(Clone)]
struct Place {
    dir: PathBuf,
    split: bool,
}

fn keys() -> Vec<TrustedKey> {
    if real() {
        wiki_pack_format::signature::OFFICIAL_KEYS.to_vec()
    } else {
        keyring()
    }
}

impl Place {
    fn root(&self) -> PathBuf {
        self.dir.join("root")
    }

    fn open(&self) -> Library {
        if self.split {
            Library::open_with_search_dir(&self.root(), &keys(), &self.dir.join("index"))
        } else {
            Library::open(&self.root(), &keys())
        }
        .unwrap_or_else(|error| panic!("{}: does not open: {error}", self.dir.display()))
    }

    /// Packs to adopt are written before the child is exposed to a kill.
    fn prepare(&self, steps: &[Step]) {
        for step in steps {
            if let Step::Adopt(name) = step {
                let dir = self.dir.join("downloads");
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(file_name(name)), named(name)).unwrap();
            }
        }
    }

    fn run(&self, library: &Library, step: Step) {
        match step {
            Step::Install(name) => {
                install(library, &named(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
            }
            Step::Adopt(name) => {
                let file = self.dir.join("downloads").join(file_name(name));
                library
                    .install_file(&file, u64::MAX, |_| true)
                    .unwrap_or_else(|error| panic!("{name}: {error}"));
            }
            Step::Replace => {
                let old: Vec<String> = library
                    .packs()
                    .unwrap()
                    .into_iter()
                    .filter(|pack| pack.lineage == "enwiki/sweep/notes")
                    .map(|pack| pack.digest)
                    .collect();
                library
                    .install_replacing(&named("notes2")[..], u64::MAX, &old, |_| true)
                    .unwrap();
            }
            Step::Remove(lineage) => {
                for pack in library.packs().unwrap() {
                    if pack.lineage == lineage {
                        library.remove(&pack.digest).unwrap();
                    }
                }
            }
            Step::Merge => {
                library.merge_search_index(&|| false).unwrap();
            }
            Step::Rebuild => {
                library.rebuild_search(&|| false, &|_, _| {}).unwrap();
            }
        }
    }
}

/// The database file holding the search index.
fn index_file(place: &Place) -> PathBuf {
    if place.split {
        place.dir.join("index").join("search-index.sqlite")
    } else {
        place.root().join(DATABASE)
    }
}

/// The base library an operation starts from.
fn build_base(name: &str, place: &Place) {
    std::fs::create_dir_all(place.root()).unwrap();
    let library = place.open();
    if name == "paydown" {
        // A segment an article and a step of 16 KB, so that a few hundred
        // articles merge as tens of thousands do.
        let conn = crate::library::lock(&library.conn);
        for (key, value) in [("pgsz", 32), ("hashsize", 1)] {
            conn.execute(
                "INSERT INTO article_fts(article_fts, rank) VALUES(?1, ?2)",
                rusqlite::params![key, value],
            )
            .unwrap();
        }
    }
    let add = |bytes: Vec<u8>| {
        install(&library, &bytes).unwrap();
    };
    if real() {
        for path in real_base() {
            add(std::fs::read(path).unwrap());
        }
    } else {
        add(family(1));
    }
    match name {
        _ if real() => {}
        "merge" => {
            for n in 0..10 {
                add(small(n));
            }
            add(other());
        }
        "restore" => {}
        _ => {
            add(other());
            add(notes(1));
        }
    }
    // A saved article with an image: user state nothing here may touch.
    let image = png(5, 9);
    let downloads = place.dir.join("save-downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join(sha(&image)), &image).unwrap();
    library
        .save_article(&saved_with(5000, "Kept", 1, &[&image]), &downloads, 1)
        .unwrap();
    std::fs::remove_dir_all(&downloads).unwrap();
    match name {
        _ if real() => {}
        "rebuild" | "remove" => {
            // An update first, so the index holds dead entries.
            install(&library, &family(2)).unwrap();
        }
        "restore" => {
            let digest = library.packs().unwrap()[0].digest.clone();
            std::fs::remove_file(place.root().join("packs").join(format!("{digest}.wpack")))
                .unwrap();
        }
        _ => {}
    }
    drop(library);
    match name {
        // Entries lost, as a damaged index is found: search asks for repair.
        "repair" => {
            Connection::open(index_file(place))
                .unwrap()
                .execute_batch("DELETE FROM article_fts WHERE rowid % 3 = 0")
                .unwrap();
            Connection::open(place.root().join(DATABASE))
                .unwrap()
                .execute_batch(
                    "UPDATE search_meta SET value=0 WHERE key IN ('verified','split_verified')",
                )
                .unwrap();
        }
        "migrate" => as_version_6(&place.root(), 3_000),
        // Entries added and deleted with FTS5 alone, which leaves them in
        // the totals.
        "recount" => {
            let conn = Connection::open(index_file(place)).unwrap();
            for n in 0..200 {
                conn.execute(
                    "INSERT INTO article_fts (title, body) VALUES ('gone', ?1)",
                    ["alpha3 theorem1 ".repeat(50 + n)],
                )
                .unwrap();
                conn.execute(
                    "DELETE FROM article_fts WHERE rowid = ?1",
                    [conn.last_insert_rowid()],
                )
                .unwrap();
            }
        }
        _ => {}
    }
}

/// Child entry point: a no-op in ordinary test runs.
#[test]
fn sweep_child() {
    let Ok(name) = std::env::var(OP_ENV) else {
        return;
    };
    let place = Place {
        dir: PathBuf::from(std::env::var(DIR_ENV).unwrap()),
        split: std::env::var(SPLIT_ENV).is_ok(),
    };
    let number = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|value| value.parse::<u32>().unwrap())
    };
    if let Some(nth) = number(OPEN_STEP_ENV) {
        crate::fault::arm_kill(nth);
        drop(place.open());
        return;
    }
    let operation = operation(&name);
    place.prepare(&operation.steps);
    if let Ok(log) = std::env::var("WIKI_SWEEP_FLUSH_LOG") {
        let logs = vec![
            place.root().join(format!("{DATABASE}-wal")),
            place.dir.join("index").join("search-index.sqlite-wal"),
        ];
        crate::library::FLUSH_LOG
            .with(|slot| *slot.borrow_mut() = Some((logs, PathBuf::from(log))));
    }
    // The open is part of the migration; elsewhere it has nothing to do.
    let step = number(STEP_ENV);
    let at_open = operation.steps.is_empty();
    std::fs::write(place.dir.join("ready"), b"ready").unwrap();
    if at_open {
        if let Some(nth) = step {
            crate::fault::arm_kill(nth);
        }
    }
    let traced = std::env::var_os(TRACE_ENV);
    if at_open && traced.is_some() {
        crate::fault::trace();
    }
    let library = place.open();
    if !at_open && traced.is_some() {
        crate::fault::trace();
    }
    if !at_open {
        if let Some(nth) = step {
            crate::fault::arm_kill(nth);
        }
    }
    for step in &operation.steps {
        place.run(&library, *step);
    }
    if let Some(file) = traced {
        let kinds: Vec<String> = crate::fault::traced()
            .iter()
            .map(|op| format!("{op:?}"))
            .collect();
        std::fs::write(file, kinds.join("\n")).unwrap();
    }
    // Ended without closing the library, as a killed app is, so its log is
    // left for the power-loss states.
    if std::env::var_os("WIKI_SWEEP_ABORT_AT_END").is_some() {
        std::process::abort();
    }
}

fn child(name: &str, place: &Place) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "library::tests::sweep::sweep_child",
            "--test-threads=1",
        ])
        .env(OP_ENV, name)
        .env(DIR_ENV, &place.dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if place.split {
        command.env(SPLIT_ENV, "1");
    }
    command
}

/// Run a child to its end; `true` if it finished, `false` if it was killed
/// by its armed step. A panic in the child fails the test.
fn finished(mut command: Command, at: &str) -> bool {
    let output = command.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked"),
        "{at}: the child panicked\n{stderr}"
    );
    output.status.success()
}

// ---- what a library answers ---------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    search_ready: bool,
    /// Each authoritative table's rows, packs named by digest.
    tables: Vec<(&'static str, Vec<String>)>,
    /// Sampled reads through the public API.
    reads: Vec<String>,
    /// Each query's hits as a set; `None` while search needs a rebuild.
    hits: Option<Vec<BTreeSet<String>>>,
    /// Each query's ranked results; `None` while search needs a rebuild.
    ranked: Option<Vec<String>>,
    /// Whether bm25 ranks with the totals of the entries the index holds;
    /// `None` while search needs a rebuild.
    totals_exact: Option<bool>,
}

/// The varints of an FTS5 record.
fn varints(record: &[u8]) -> Vec<u64> {
    let mut values = Vec::new();
    let mut value = 0;
    for byte in record {
        value = (value << 7) | u64::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            values.push(std::mem::take(&mut value));
        }
    }
    values
}

/// Whether the averages record is the count of `%_docsize` rows and the sum
/// of each column's tokens in them.
fn totals_exact(conn: &Connection) -> bool {
    let record = |sql: &str| -> Vec<Vec<u64>> {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows = stmt.query_map([], |row| row.get::<_, Vec<u8>>(0)).unwrap();
        rows.map(|row| varints(&row.unwrap())).collect()
    };
    let mut live = vec![0, 0, 0];
    for sizes in record("SELECT sz FROM article_fts_docsize") {
        live = vec![live[0] + 1, live[1] + sizes[0], live[2] + sizes[1]];
    }
    let mut averages = record("SELECT block FROM article_fts_data WHERE id = 1").remove(0);
    averages.resize(3, 0);
    averages == live
}

const TABLES: &[(&str, &str)] = &[
    (
        "packs",
        "SELECT quote(digest)||kind||pack_id||lineage||version||quote(publisher)||quote(key_id)
            ||articles||','||images||','||bytes||image_volumes||state||authority
         FROM packs",
    ),
    (
        "articles",
        "SELECT p.digest||a.project||','||a.page_id||','||a.revision_id||a.title||','
            ||a.frame_offset||','||a.frame_bytes||hex(a.frame_sha256)
            ||','||(a.fts_rowid IS NOT NULL)
         FROM articles a JOIN packs p ON p.id=a.pack",
    ),
    (
        "titles",
        "SELECT p.digest||t.project||t.normalized||','||t.page_id
         FROM titles t JOIN packs p ON p.id=t.pack",
    ),
    (
        "images",
        "SELECT p.digest||hex(i.sha256)||i.mime||i.offset||','||i.bytes
         FROM images i JOIN packs p ON p.id=i.pack",
    ),
    (
        "image_volume_of",
        "SELECT p.digest||hex(m.sha256)||m.volume
         FROM image_volume_of m JOIN packs p ON p.id=m.pack",
    ),
    (
        "replacements",
        "SELECT n.digest||o.digest FROM replacements r
         JOIN packs n ON n.id=r.new JOIN packs o ON o.id=r.old",
    ),
    (
        "saved",
        "SELECT project||page_id||','||revision_id||title||saved_at||hex(record_sha256) FROM saved",
    ),
    (
        "saved_objects",
        "SELECT hex(sha256)||bytes FROM saved_objects",
    ),
    (
        "saved_images",
        "SELECT page_id||hex(sha256) FROM saved_images",
    ),
];

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut stmt = conn.prepare(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    let rows = stmt.query_map([], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn scalar(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn queries() -> &'static [&'static str] {
    if real() {
        return &[
            "theorem",
            "integral calculus",
            "binary tree",
            "cell membrane",
            "entropy",
            "covalent bond",
        ];
    }
    &[
        "alpha3",
        "beta5 orbit2",
        "gamma200",
        "gamma150",
        "membrane4 energy",
        "theorem1",
        "Page 250",
        "Redirect 260",
    ]
}

/// Read the closed library's databases directly, check them, and return
/// their authoritative rows.
fn check_databases(
    place: &Place,
    at: &str,
    search_ready: bool,
) -> (Vec<(&'static str, Vec<String>)>, Option<bool>) {
    let conn = Connection::open(place.root().join(DATABASE)).unwrap();
    if place.split {
        let file = place.dir.join("index").join("search-index.sqlite");
        conn.execute("ATTACH DATABASE ?1 AS idx", [file.to_str().unwrap()])
            .unwrap();
    }
    assert_eq!(
        strings(&conn, "PRAGMA integrity_check"),
        ["ok"],
        "{at}: integrity_check"
    );
    assert_eq!(
        strings(&conn, "SELECT \"table\" FROM pragma_foreign_key_check"),
        Vec::<String>::new(),
        "{at}: orphan rows"
    );
    conn.execute(
        "INSERT INTO article_fts(article_fts) VALUES('integrity-check')",
        [],
    )
    .unwrap_or_else(|error| panic!("{at}: FTS5 integrity-check: {error}"));
    assert_eq!(scalar(&conn, "PRAGMA user_version"), SCHEMA_VERSION, "{at}");
    assert_eq!(
        scalar(&conn, "SELECT count(*) FROM packs WHERE state='staging'"),
        0,
        "{at}: a staging pack survived"
    );
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM sqlite_master
             WHERE name IN ('article_fts_rebuild','search_rebuild')"
        ),
        0,
        "{at}: a rebuild's tables survived"
    );
    // Every entry belongs to an article and every claim has its entry.
    let entries = scalar(&conn, "SELECT count(*) FROM article_fts");
    let claimed = scalar(
        &conn,
        "SELECT count(*) FROM articles WHERE fts_rowid IS NOT NULL",
    );
    let matched = scalar(
        &conn,
        "SELECT count(*) FROM articles a JOIN article_fts f ON f.rowid=a.fts_rowid",
    );
    let tables = TABLES
        .iter()
        .map(|(name, sql)| {
            let mut rows = strings(&conn, sql);
            rows.sort();
            (*name, rows)
        })
        .collect();
    // A library waiting for repair may have lost entries, never gained any.
    let ready = scalar(
        &conn,
        "SELECT count(*) FROM (SELECT DISTINCT a.project, a.page_id FROM articles a
         JOIN packs p ON p.id=a.pack WHERE p.state='ready')",
    );
    if search_ready && claimed == ready {
        assert_eq!((entries, matched), (claimed, claimed), "{at}: search rows");
    }
    (tables, search_ready.then(|| totals_exact(&conn)))
}

/// Every article a query matches, however far down the ranking.
fn every_match(library: &Library, query: &str) -> BTreeSet<String> {
    let expression = query_expression_matching(query, TermMatch::All).unwrap();
    let conn = crate::library::lock(&library.conn);
    let mut stmt = conn
        .prepare(
            "SELECT a.page_id||' '||a.revision_id||' '||a.title FROM article_fts
             JOIN articles a ON a.fts_rowid=article_fts.rowid
             JOIN packs p ON p.id=a.pack
             WHERE article_fts MATCH ?1 AND p.state='ready'",
        )
        .unwrap();
    let rows = stmt.query_map([expression], |row| row.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

/// Every 500th article of each pack.
fn sample_pages(library: &Library) -> Vec<u64> {
    let conn = crate::library::lock(&library.conn);
    let mut stmt = conn
        .prepare(
            "SELECT page_id FROM (SELECT page_id, row_number() OVER
             (PARTITION BY pack ORDER BY page_id) AS n FROM articles) WHERE n % 500 = 1
             ORDER BY page_id",
        )
        .unwrap();
    let rows = stmt.query_map([], |row| row.get::<_, i64>(0)).unwrap();
    rows.map(|page| page.unwrap() as u64).collect()
}

fn check_files(place: &Place, library: &Library, at: &str) {
    let root = place.root();
    let packs = library.packs().unwrap();
    for (dir, kind) in [("packs", PackKind::Articles), ("images", PackKind::Images)] {
        let mut listed: Vec<String> = packs
            .iter()
            .filter(|pack| pack.kind == kind && pack.state != PackState::Missing)
            .map(|pack| format!("{}.wpack", pack.digest))
            .collect();
        listed.sort();
        assert_eq!(files_in(&root.join(dir)), listed, "{at}: files in {dir}");
    }
    assert_settled(library, &root);
    let stray: Vec<String> = files_in(&root)
        .into_iter()
        .filter(|name| name.ends_with(".new") || name.ends_with(".old") || name.contains(".new-"))
        .collect();
    assert!(stray.is_empty(), "{at}: left {stray:?}");
}

/// Open, check everything that must hold after any kill, and say what the
/// library answers. A search index in its own file may need repair after a
/// kill between the two files' commits (REM-021.5); it is then repaired.
fn observe(place: &Place, at: &str, repairs: &mut u32, may_need_repair: bool) -> State {
    let library = place.open();
    let mut health = library.search_health();
    if health != SearchHealth::Ready && !may_need_repair {
        assert!(place.split, "{at}: search is {health:?}");
        *repairs += 1;
        library.rebuild_search(&|| false, &|_, _| {}).unwrap();
        health = library.search_health();
        assert_eq!(health, SearchHealth::Ready, "{at}: after repair");
    }
    let search_ready = health == SearchHealth::Ready;
    if search_ready {
        assert_eq!(library.check_search(true), SearchHealth::Ready, "{at}");
    }
    for (digest, outcome) in library.verify_files().unwrap() {
        let pack = library.pack(&digest).unwrap().unwrap();
        if pack.state == PackState::Ready {
            outcome.unwrap_or_else(|error| panic!("{at}: {pack:?}: {error}"));
        }
    }
    check_files(place, &library, at);
    let mut reads = Vec::new();
    // Real packs: the rows (below) and `verify_files` cover every article;
    // these are read through the public API too.
    let sampled: Vec<u64> = if real() {
        sample_pages(&library)
    } else {
        (1..=340)
            .chain(398..=410)
            .chain(596..=605)
            .chain(860..=875)
            .collect()
    };
    for page in sampled {
        let found = library
            .article_with_source(PROJECT, page)
            .unwrap_or_else(|error| panic!("{at}: page {page}: {error}"));
        if let Some(found) = found {
            reads.push(format!(
                "{page} r{} {} {}",
                found.article.revision.revision_id, found.pack, found.article.rendered_html
            ));
        }
        if page % 10 == 0 {
            for title in [format!("Page {page}"), format!("Redirect {page}")] {
                reads.push(format!(
                    "{title} {:?}",
                    library.lookup_title(PROJECT, &title).unwrap()
                ));
            }
        }
    }
    for n in [1, 40, 2_000, 2_100] {
        reads.push(format!(
            "image {n} {}",
            library.image(&sha(&png(n, 3))).unwrap().is_some()
        ));
    }
    for saved in library.saved_articles().unwrap() {
        let article = library.open_saved_article(&saved.key()).unwrap().unwrap();
        for media in &article.media {
            let sha = media.sha256.as_ref().unwrap();
            assert!(library.image(sha).unwrap().is_some(), "{at}: saved image");
        }
        reads.push(format!("{saved:?}"));
    }
    let hits = search_ready.then(|| {
        queries()
            .iter()
            .map(|query| {
                let hits = library.search(query, 100, TermMatch::All).unwrap();
                let matches = every_match(&library, query);
                assert!(hits.len() == matches.len().min(100), "{at}: {query}");
                matches
            })
            .collect()
    });
    let ranked = search_ready.then(|| {
        queries()
            .iter()
            .flat_map(|query| {
                [TermMatch::All, TermMatch::Any]
                    .map(|terms| format!("{:?}", library.search(query, 100, terms).unwrap()))
            })
            .collect()
    });
    drop(library);
    let (tables, totals_exact) = check_databases(place, at, search_ready);
    State {
        search_ready,
        tables,
        reads,
        hits,
        ranked,
        totals_exact,
    }
}

/// The ordered results, with ranks, of a freshly rebuilt index: equal only
/// if the underlying rows are.
fn rebuilt_order(place: &Place) -> Vec<String> {
    let library = place.open();
    library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    queries()
        .iter()
        .map(|query| format!("{:?}", library.search(query, 100, TermMatch::Any).unwrap()))
        .collect()
}

fn difference(a: &State, b: &State) -> String {
    let mut out = String::new();
    if a.search_ready != b.search_ready {
        out += &format!("search ready {} / {}\n", a.search_ready, b.search_ready);
    }
    for ((name, left), (_, right)) in a.tables.iter().zip(&b.tables) {
        if left != right {
            let l: BTreeSet<_> = left.iter().collect();
            let r: BTreeSet<_> = right.iter().collect();
            out += &format!(
                "table {name}: {} extra (e.g. {:?}), {} lacking (e.g. {:?})\n",
                l.difference(&r).count(),
                l.difference(&r).next(),
                r.difference(&l).count(),
                r.difference(&l).next()
            );
        }
    }
    if a.reads != b.reads {
        out += "reads differ\n";
    }
    if a.hits != b.hits {
        out += "search hits differ\n";
    }
    if a.ranked != b.ranked {
        out += "ranked results differ\n";
    }
    if a.totals_exact != b.totals_exact {
        out += &format!("totals {:?} / {:?}\n", a.totals_exact, b.totals_exact);
    }
    out
}

// ---- the sweep ----------------------------------------------------------

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// At most `count` of `steps`, evenly, the first and last included.
fn spread(steps: &[u32], count: usize) -> Vec<u32> {
    if steps.len() <= count {
        return steps.to_vec();
    }
    (0..count)
        .map(|n| steps[n * (steps.len() - 1) / (count - 1).max(1)])
        .collect()
}

struct Sweep {
    operation: Operation,
    base: Place,
    work: PathBuf,
    /// The states the operation passes through, unkilled.
    states: Vec<State>,
    order: Vec<String>,
    repairs: u32,
    total_steps: u32,
    /// Kills that left the library in each of those states.
    landed: Vec<u32>,
    /// How long the unkilled operation takes in a child.
    takes: Duration,
}

impl Sweep {
    fn new(name: &str, split: bool) -> Self {
        let operation = operation(name);
        let work = temp_root(&format!("sweep-{name}-{split}"));
        let base = Place {
            dir: work.join("base"),
            split,
        };
        build_base(name, &base);
        let reference = Place {
            dir: work.join("reference"),
            split,
        };
        copy_dir(&base.dir, &reference.dir);
        reference.prepare(&operation.steps);
        let mut repairs = 0;
        let mut states = Vec::new();
        // The base of a migration cannot be looked at without migrating it,
        // and one of a repair is meant to need repair.
        let repair = name == "repair";
        if !operation.steps.is_empty() {
            let copy = Place {
                dir: work.join("before"),
                split,
            };
            copy_dir(&base.dir, &copy.dir);
            states.push(observe(&copy, "base", &mut repairs, repair));
            std::fs::remove_dir_all(&copy.dir).unwrap();
        }
        for (n, step) in operation.steps.iter().enumerate() {
            let library = reference.open();
            reference.run(&library, *step);
            drop(library);
            states.push(observe(
                &reference,
                &format!("reference step {n}"),
                &mut repairs,
                false,
            ));
        }
        if operation.steps.is_empty() {
            states.push(observe(&reference, "reference", &mut repairs, false));
        }
        assert_eq!(repairs, 0, "the unkilled operation needed repair");
        // Only the repair of wrong totals starts with them.
        for (n, state) in states.iter().enumerate() {
            let wrong = name == "recount" && n == 0;
            assert_eq!(
                state.totals_exact,
                state.search_ready.then_some(!wrong),
                "{name}: totals in state {n}"
            );
        }
        let order = rebuilt_order(&reference);
        std::fs::remove_dir_all(&reference.dir).unwrap();
        let mut sweep = Self {
            operation,
            base,
            work,
            landed: vec![0; states.len()],
            states,
            order,
            repairs: 0,
            total_steps: 0,
            takes: Duration::ZERO,
        };
        let place = sweep.fresh("timing");
        let mut command = child(name, &place);
        let mut running = command.spawn().unwrap();
        while !place.dir.join("ready").exists() {
            assert!(running.try_wait().unwrap().is_none(), "{name}: child ended");
            std::thread::sleep(Duration::from_micros(200));
        }
        let started = Instant::now();
        assert!(running.wait().unwrap().success(), "{name}: child failed");
        sweep.takes = started.elapsed();
        std::fs::remove_dir_all(&place.dir).unwrap();
        sweep
    }

    fn fresh(&self, name: &str) -> Place {
        let place = Place {
            dir: self.work.join(name),
            split: self.base.split,
        };
        copy_dir(&self.base.dir, &place.dir);
        place
    }

    /// After a kill: the library is in one of the operation's states, and
    /// finishing the operation reaches the last.
    fn audit(&mut self, place: &Place, at: &str) {
        let at = format!(
            "{}{} {at}",
            self.operation.name,
            if place.split { " (split)" } else { "" }
        );
        // A repair not yet done is one of the repair's own states. With the
        // index apart, a kill between the two files' commits empties it
        // instead, and it is then repaired like any other.
        let repair = self.operation.name == "repair" && !place.split;
        let state = observe(place, &at, &mut self.repairs, repair);
        let Some(reached) = self.states.iter().position(|s| *s == state) else {
            let near: Vec<String> = self.states.iter().map(|s| difference(&state, s)).collect();
            panic!("{at}: a state the operation never passes through: {near:#?}");
        };
        self.landed[reached] += 1;
        // Repeat what was interrupted.
        let rest = self.operation.steps[reached.min(self.operation.steps.len())..].to_vec();
        place.prepare(&rest);
        if !rest.is_empty() {
            let library = place.open();
            for step in &rest {
                place.run(&library, *step);
            }
        }
        let end = observe(place, &format!("{at}, repeated"), &mut self.repairs, false);
        let last = self.states.last().unwrap();
        assert!(
            end == *last,
            "{at}: repeating did not finish: {}",
            difference(&end, last)
        );
        // Rebuilding a real library takes too long for every kill; its rows
        // and hits are compared above.
        if !real() {
            assert_eq!(rebuilt_order(place), self.order, "{at}: ranked results");
        }
    }

    /// The kind of each step the operation takes, in order.
    fn kinds(&self) -> Vec<String> {
        let place = self.fresh("count");
        let trace = place.dir.join("trace");
        let mut command = child(self.operation.name, &place);
        command.env(TRACE_ENV, &trace);
        assert!(finished(command, "trace"), "the unkilled child failed");
        let kinds = std::fs::read_to_string(&trace)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        std::fs::remove_dir_all(&place.dir).unwrap();
        kinds
    }

    /// Kill before the operation's steps. A long run takes every step that
    /// is not a write (at most `cap` of them, spread evenly) and a spread of
    /// the writes, which are alike, and also kills during the recovery that
    /// follows; a short run takes a few steps.
    fn steps(&mut self, cap: usize) -> (u32, u32) {
        let name = self.operation.name;
        let kinds = self.kinds();
        self.total_steps = kinds.len() as u32;
        let total = self.total_steps;
        let of = |write: bool| -> Vec<u32> {
            (0..total)
                .filter(|step| (kinds[*step as usize] == "Write") == write)
                .collect()
        };
        let writes = if long() {
            env_number("WIKI_KILL_WRITE_STEPS", 40) as usize
        } else {
            1
        };
        let mut picked = spread(&of(false), cap);
        picked.extend(spread(&of(true), writes));
        picked.sort_unstable();
        picked.dedup();
        let mut recovery_kills = 0;
        for step in &picked {
            let place = self.fresh("step");
            let mut command = child(name, &place);
            command.env(STEP_ENV, step.to_string());
            finished(command, &format!("{name} step {step}"));
            if long() && !real() {
                recovery_kills += self.during_recovery(&place, *step);
            }
            self.audit(&place, &format!("killed before step {step} of {total}"));
            std::fs::remove_dir_all(&place.dir).unwrap();
        }
        (picked.len() as u32, recovery_kills)
    }

    /// Kill the open that recovers `killed`, before each of its write steps.
    fn during_recovery(&mut self, killed: &Place, step: u32) -> u32 {
        let name = self.operation.name;
        for nth in 0.. {
            let place = Place {
                dir: self.work.join("recovery"),
                split: killed.split,
            };
            copy_dir(&killed.dir, &place.dir);
            let mut command = child(name, &place);
            command.env(OPEN_STEP_ENV, nth.to_string());
            let done = finished(command, &format!("{name} recovery of step {step}"));
            if !done {
                self.audit(
                    &place,
                    &format!("killed before step {step}, then in recovery step {nth}"),
                );
            }
            std::fs::remove_dir_all(&place.dir).unwrap();
            if done {
                return nth;
            }
        }
        unreachable!()
    }

    /// Kill at `count` random times. Returns how many landed before the
    /// child finished.
    fn timed(&mut self, count: u64, seed: u64) -> u64 {
        let mut random = Random(seed ^ self.operation.name.len() as u64);
        for byte in self.operation.name.bytes() {
            random.0 = random.0.wrapping_mul(31).wrapping_add(u64::from(byte));
        }
        let name = self.operation.name;
        let window = self.takes.as_micros() as u64 * 11 / 10 + 1;
        let mut mid = 0;
        for n in 0..count {
            let place = self.fresh("timed");
            let mut running = child(name, &place).spawn().unwrap();
            while !place.dir.join("ready").exists() && running.try_wait().unwrap().is_none() {
                std::thread::sleep(Duration::from_micros(100));
            }
            let delay = random.next() % window;
            std::thread::sleep(Duration::from_micros(delay));
            let _ = running.kill();
            let output = running.wait_with_output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!stderr.contains("panicked"), "{name} timed {n}: {stderr}");
            mid += u64::from(!output.status.success());
            self.audit(
                &place,
                &format!("timed kill {n} (seed {seed}) at {delay} us"),
            );
            std::fs::remove_dir_all(&place.dir).unwrap();
        }
        mid
    }
}

fn selected() -> Vec<&'static str> {
    let only = std::env::var("WIKI_KILL_OPS").ok();
    operations()
        .iter()
        .map(|op| op.name)
        .filter(|name| {
            only.as_ref()
                .is_none_or(|only| only.split(',').any(|o| o == *name))
        })
        .collect()
}

/// The operations an ordinary run covers; a long run covers them all.
const SHORT: &[&str] = &["update", "remove"];

fn sweep(name: &str, split: bool) {
    let seed = env_number("WIKI_KILL_SEED", 0x5eed);
    let mut sweep = Sweep::new(name, split);
    let cap = if long() {
        env_number("WIKI_KILL_STEPS", u64::MAX) as usize
    } else {
        4
    };
    let (steps, recovery) = sweep.steps(cap);
    let timed = if long() {
        env_number("WIKI_KILL_ITERS", 200)
    } else {
        1
    };
    let mid = sweep.timed(timed, seed);
    eprintln!(
        "sweep {name}{}: {steps} of {} step kills, {recovery} recovery kills, {timed} timed \
         ({mid} mid-operation, seed {seed}), states reached {:?}, repairs {}, unkilled {:?}",
        if split { " split" } else { "" },
        sweep.total_steps,
        sweep.landed,
        sweep.repairs,
        sweep.takes,
    );
    let _ = std::fs::remove_dir_all(&sweep.work);
}

#[test]
fn a_kill_at_any_point_leaves_a_state_the_operation_passes_through() {
    if std::env::var_os(OP_ENV).is_some() || real() {
        return;
    }
    for name in selected() {
        if long() || SHORT.contains(&name) {
            sweep(name, false);
        }
    }
}

#[test]
fn the_same_with_the_search_index_in_its_own_file() {
    if std::env::var_os(OP_ENV).is_some() || real() {
        return;
    }
    for name in selected() {
        // The version 6 base of a migration is covered by the sweep above.
        if name != "migrate" && (long() || name == "update") {
            sweep(name, true);
        }
    }
}

/// The same over real signed packs: set `WIKI_KILL_REAL_BASE` (a path list),
/// `WIKI_KILL_REAL_INSTALL`, `WIKI_KILL_REAL_UPDATE` (a newer version of a
/// base pack), `WIKI_KILL_SWEEP=long`, `WIKI_KILL_STEPS` (a sample: a real
/// pack has thousands of steps) and `WIKI_KILL_ITERS`.
#[test]
#[ignore = "needs real packs"]
fn a_kill_over_real_packs_leaves_a_state_the_operation_passes_through() {
    if std::env::var_os(OP_ENV).is_some() {
        return;
    }
    assert!(real() && long(), "see the test's documentation");
    for name in selected() {
        sweep(name, false);
    }
}

// ---- what a power cut may lose ------------------------------------------

/// The end of each committed transaction in a write-ahead log, as offsets.
fn commit_boundaries(wal: &[u8]) -> Vec<usize> {
    if wal.len() < 32 {
        return Vec::new();
    }
    let number = |at: usize| u32::from_be_bytes(wal[at..at + 4].try_into().unwrap()) as usize;
    let page = number(8);
    let salts = &wal[16..24];
    let mut at = 32;
    let mut ends = Vec::new();
    while at + 24 + page <= wal.len() && &wal[at + 8..at + 16] == salts {
        at += 24 + page;
        if number(at - 24 - page + 4) != 0 {
            ends.push(at);
        }
    }
    ends
}

/// Run an operation, end the process without closing the library, then cut
/// its log back to each commit boundary (and drop it), with and without the
/// files in `incoming/`, which no one has synced.
///
/// A cut can only lose what was not yet flushed, so the states from the last
/// flushed (`FULL`) commit on are the ones a disk could hold: they must be
/// states the operation passes through. Cuts further back cannot happen on a
/// disk that honours flushes (files already renamed or removed would
/// disagree with the database); the library must still open and be sound.
#[test]
fn a_log_cut_back_to_any_commit_leaves_a_sound_library() {
    if std::env::var_os(OP_ENV).is_some() || real() {
        return;
    }
    let names: Vec<&str> = if long() {
        selected()
            .into_iter()
            .filter(|name| *name != "migrate")
            .collect()
    } else {
        vec!["update"]
    };
    for name in names {
        for split in [false, true] {
            if split && !long() {
                continue;
            }
            cut_logs(name, split);
        }
    }
}

fn cut_logs(name: &str, split: bool) {
    let mut sweep = Sweep::new(name, split);
    // Kill at the end, and before a spread of earlier steps.
    let kills: Vec<Option<u32>> = if long() {
        std::iter::once(None)
            .chain((0..80).step_by(3).map(Some))
            .collect()
    } else {
        vec![None]
    };
    let (mut possible, mut further) = (0, 0);
    for kill in kills {
        let place = sweep.fresh("cut-source");
        let flushed = place.dir.join("flushed");
        let mut command = child(name, &place);
        command
            .env("WIKI_SWEEP_FLUSH_LOG", &flushed)
            .env("WIKI_SWEEP_ABORT_AT_END", "1");
        if let Some(step) = kill {
            command.env(STEP_ENV, step.to_string());
        }
        finished(command, "cut source");
        let floors: Vec<usize> = std::fs::read_to_string(&flushed)
            .unwrap_or_default()
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect();
        let logs = [
            ("root", format!("{DATABASE}-wal")),
            ("index", "search-index.sqlite-wal".to_string()),
        ];
        for (which, (dir, file)) in logs.iter().enumerate() {
            let Ok(wal) = std::fs::read(place.dir.join(dir).join(file)) else {
                continue;
            };
            let floor = floors.get(which).copied().unwrap_or(0);
            let ends = commit_boundaries(&wal);
            // No log, each commit, and a torn last frame.
            let mut cuts: Vec<usize> = std::iter::once(0).chain(ends.iter().copied()).collect();
            cuts.extend(ends.last().map(|end| end - 7));
            for cut in cuts {
                for lose_incoming in [false, true] {
                    let copy = Place {
                        dir: sweep.work.join("cut"),
                        split,
                    };
                    copy_dir(&place.dir, &copy.dir);
                    let log = copy.dir.join(dir).join(file);
                    if cut == 0 {
                        std::fs::remove_file(&log).unwrap();
                    } else {
                        std::fs::write(&log, &wal[..cut]).unwrap();
                    }
                    if lose_incoming {
                        for part in files_in(&copy.root().join("incoming")) {
                            let _ = std::fs::remove_file(copy.root().join("incoming").join(part));
                        }
                    }
                    let at = format!(
                        "{name}{}: {file} cut to {cut} of {} (flushed {floor}), killed at {kill:?}",
                        if split { " (split)" } else { "" },
                        wal.len()
                    );
                    // A torn frame is a lost commit.
                    let kept = ends.iter().copied().filter(|end| *end <= cut).max();
                    if kept.unwrap_or(0) >= floor {
                        sweep.audit(&copy, &at);
                        possible += 1;
                    } else {
                        sound(&copy, &at);
                        further += 1;
                    }
                    std::fs::remove_dir_all(&copy.dir).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(&place.dir).unwrap();
    }
    eprintln!(
        "cut logs {name}{}: {possible} states a disk could hold, {further} further back, \
         repairs {}",
        if split { " split" } else { "" },
        sweep.repairs
    );
    let _ = std::fs::remove_dir_all(&sweep.work);
}

/// The weaker requirement for states a flushing disk cannot produce: the
/// library opens, its databases are sound and nothing staged remains; what
/// it lists as ready reads.
fn sound(place: &Place, at: &str) {
    let library = place.open();
    for pack in library.packs().unwrap() {
        if pack.state == PackState::Ready && pack.kind == PackKind::Articles {
            library
                .visit_articles::<LibraryError>(&pack.digest, |_| Ok(()))
                .unwrap_or_else(|error| panic!("{at}: {error}"));
        }
    }
    if library.search_health() != SearchHealth::Ready {
        library.rebuild_search(&|| false, &|_, _| {}).unwrap();
    }
    assert_eq!(library.check_search(true), SearchHealth::Ready, "{at}");
    drop(library);
    check_databases(place, at, true);
}
