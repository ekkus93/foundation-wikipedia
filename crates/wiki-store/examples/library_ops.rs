//! REM-021.6 / REM-022.5: what updates and removals cost on a full library,
//! what the library answers afterwards, and how long readers wait meanwhile.
//! Linux (and Android) only: the counts come from `/proc/self/io`.
//!
//! ```text
//! cargo run --release -p wiki-store --example library_ops -- <root> batch <op>...
//! cargo run --release -p wiki-store --example library_ops -- <root> dump <out-dir>
//! cargo run --release -p wiki-store --example library_ops -- <root> read <phase>...
//! cargo run --release -p wiki-store --example library_ops -- <root> rebuild
//! ```
//!
//! `batch` runs the operations as one batch, then the search merge once, as
//! the Android app does (`SearchMergeSchedule`). Meanwhile another thread
//! looks up a title every 10 ms: `wait_ms` is the longest it waited during
//! the operation (about the longest hold of the database), and `db_peak`,
//! `wal_peak` and `both_peak` the largest the database, its log and the two
//! together were seen. An op is a pack file to
//! install (streamed in, never moved) or `-<pack_id>` to remove that pack.
//! Each op is preceded by a `statx` of `/library-ops-mark/<n>`, so that
//! `strace -f --seccomp-bpf -e trace=fsync,fdatasync,statx` can count syncs
//! per op. `rchar` and `wchar` are the bytes passed to read and write calls;
//! `read_bytes` and `write_bytes` are what reached the block layer.
//!
//! `dump` writes `state.txt` (every installed pack, article and title row,
//! and what bm25 ranks with) and `answers.txt` (searches made the way the apps make them, and opened
//! articles), so two libraries can be compared with `cmp`.
//!
//! `read` issues a stream of article opens, title lookups, image reads and
//! rare-word searches from one thread while each phase runs in another, and
//! prints their latency per phase. A phase is `idle:<seconds>`,
//! `search:<seconds>[:<query>]` (limit 100, over and over; "the" unless given),
//! `install:<pack file>`, `remove:<pack_id>` or `merge`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use wiki_pack_format::signature::OFFICIAL_KEYS;
use wiki_store::library::Library;
use wiki_store::search_index::{SearchHit, TermMatch};

const PROJECT: &str = "enwiki";

/// Queries of `dump`: common and rare words, phrases, redirects, accents.
const QUERIES: &[&str] = &[
    "DNA",
    "Water",
    "Gravity",
    "Evolution",
    "Cell",
    "Electron",
    "Theory",
    "Photosynthesis",
    "Calculus",
    "Energy",
    "Light",
    "Atom",
    "Protein",
    "Earth",
    "Sun",
    "Moon",
    "Carbon",
    "Oxygen",
    "Enzyme",
    "Virus",
    "Bacteria",
    "Mathematics",
    "Physics",
    "Chemistry",
    "Biology",
    "Algorithm",
    "Matrix",
    "Vector",
    "Group",
    "Field",
    "Ring",
    "Set",
    "Function",
    "Graph",
    "Python",
    "speed of light",
    "general relativity",
    "periodic table",
    "natural selection",
    "black hole",
    "plate tectonics",
    "Pythagorean theorem",
    "Turing machine",
    "citric acid cycle",
    "Python programming language",
    "dna",
    "general_relativity",
    "schrodinger equation",
    "mobius strip",
    "poincare conjecture",
    "quantum",
    "Mercury",
    "Cell (disambiguation)",
    "powerhouse of the cell",
    "why is the sky blue",
    "c",
    "e",
    "the",
    "qzxvbnq",
    "volcanic eruption",
    "prime number",
    "neural network",
    "hydrogen bond",
    "ice age",
    "immune system",
    "sorting algorithm",
    "ocean current",
    "radioactive decay",
    "chemical reaction",
];

/// Cheap searches of the `read` stream.
const RARE: &[&str] = &[
    "Turing machine",
    "citric acid cycle",
    "mobius strip",
    "poincare conjecture",
    "Pythagorean theorem",
    "qzxvbnq",
];

#[derive(Clone, Copy, Default)]
struct Io {
    rchar: u64,
    wchar: u64,
    syscr: u64,
    syscw: u64,
    read_bytes: u64,
    write_bytes: u64,
}

fn io_counts() -> Io {
    let text = std::fs::read_to_string("/proc/self/io").unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim().parse().ok())
            .unwrap_or(0)
    };
    Io {
        rchar: field("rchar:"),
        wchar: field("wchar:"),
        syscr: field("syscr:"),
        syscw: field("syscw:"),
        read_bytes: field("read_bytes:"),
        write_bytes: field("write_bytes:"),
    }
}

/// Bytes of every file under `dir`.
fn tree_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => tree_bytes(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

fn file_bytes(path: PathBuf) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

/// Sizes on disk; `pages` also asks the database, which needs it closed
/// (the library holds it exclusively).
fn sizes(root: &Path, pages: bool) -> String {
    let database = root.join("library.sqlite");
    let mut out = format!(
        "db={} wal={} tree={}",
        file_bytes(database.clone()),
        file_bytes(root.join("library.sqlite-wal")),
        tree_bytes(root)
    );
    if pages && database.exists() {
        let conn = Connection::open(&database).expect("database");
        for pragma in ["page_count", "freelist_count"] {
            let value: i64 = conn
                .pragma_query_value(None, pragma, |row| row.get(0))
                .expect("pragma");
            write!(out, " {pragma}={value}").expect("string");
        }
    }
    out
}

fn open(root: &Path) -> Library {
    std::fs::create_dir_all(root).expect("root");
    Library::open(root, OFFICIAL_KEYS).expect("open")
}

fn mark(n: usize) {
    let _ = std::fs::metadata(format!("/library-ops-mark/{n}"));
}

fn install(library: &Library, path: &Path) {
    let input = BufReader::with_capacity(1 << 20, File::open(path).expect("pack"));
    library
        .install(input, u64::MAX, |_| true)
        .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
}

fn remove(library: &Library, pack_id: &str) {
    let pack = library
        .packs()
        .expect("packs")
        .into_iter()
        .find(|pack| pack.pack_id == pack_id)
        .unwrap_or_else(|| panic!("{pack_id} is not installed"));
    library.remove(&pack.digest).expect("remove");
}

/// What the probe of `batch` saw since it was last taken.
#[derive(Default)]
struct Seen {
    wait_ms: f64,
    db_peak: u64,
    wal_peak: u64,
    both_peak: u64,
}

fn probe(library: &Library, root: &Path, seen: &Mutex<Seen>, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let started = Instant::now();
        library.lookup_title(PROJECT, "DNA").expect("title");
        let wait_ms = started.elapsed().as_secs_f64() * 1000.0;
        let db = file_bytes(root.join("library.sqlite"));
        let wal = file_bytes(root.join("library.sqlite-wal"));
        {
            let mut seen = seen.lock().expect("probe");
            seen.wait_ms = seen.wait_ms.max(wait_ms);
            seen.db_peak = seen.db_peak.max(db);
            seen.wal_peak = seen.wal_peak.max(wal);
            seen.both_peak = seen.both_peak.max(db + wal);
        }
        std::thread::sleep(READ_PAUSE);
    }
}

fn taken(seen: &Mutex<Seen>) -> String {
    let seen = std::mem::take(&mut *seen.lock().expect("probe"));
    format!(
        "wait_ms={:.0} db_peak={} wal_peak={} both_peak={}",
        seen.wait_ms, seen.db_peak, seen.wal_peak, seen.both_peak
    )
}

/// Run `work` and describe what it cost.
fn measured(root: &Path, work: impl FnOnce()) -> String {
    let before = io_counts();
    let started = Instant::now();
    work();
    let seconds = started.elapsed().as_secs_f64();
    let after = io_counts();
    format!(
        "seconds={seconds:.2} rchar={} wchar={} syscr={} syscw={} read_bytes={} write_bytes={} {}",
        after.rchar - before.rchar,
        after.wchar - before.wchar,
        after.syscr - before.syscr,
        after.syscw - before.syscw,
        after.read_bytes - before.read_bytes,
        after.write_bytes - before.write_bytes,
        sizes(root, false)
    )
}

fn batch(root: &Path, ops: &[String]) {
    println!("before {}", sizes(root, true));
    let started = Instant::now();
    let library = open(root);
    println!("open seconds={:.2}", started.elapsed().as_secs_f64());
    let total = Instant::now();
    let seen = Mutex::new(Seen::default());
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| probe(&library, root, &seen, &stop));
        for (n, op) in ops.iter().enumerate() {
            mark(n);
            let (name, cost) = match op.strip_prefix('-') {
                Some(pack_id) => (
                    format!("remove {pack_id}"),
                    measured(root, || remove(&library, pack_id)),
                ),
                None => {
                    let path = Path::new(op);
                    let name = path.file_name().expect("file name").to_string_lossy();
                    (
                        format!("install {name}"),
                        measured(root, || install(&library, path)),
                    )
                }
            };
            let segments = library.search_segments().expect("segments");
            println!(
                "op {n} {name} {cost} {} segments={segments:?}",
                taken(&seen)
            );
        }
        println!("ops seconds={:.2}", total.elapsed().as_secs_f64());
        mark(ops.len());
        let mut report = None;
        let cost = measured(root, || {
            report = Some(library.merge_search_index(&|| false).expect("merge"));
        });
        mark(ops.len() + 1);
        println!("merge {cost} {} report={report:?}", taken(&seen));
        stop.store(true, Ordering::Relaxed);
    });
    println!("batch seconds={:.2}", total.elapsed().as_secs_f64());
    drop(library);
    println!("after {}", sizes(root, true));
}

/// The search of both apps (`OfflineLibrary::search`, without saves).
fn app_search(library: &Library, query: &str, limit: usize) -> Vec<(SearchHit, String)> {
    let mut ranked = library
        .search_bounded(query, limit, TermMatch::All)
        .expect("search");
    if ranked.is_empty() {
        ranked = library
            .search_bounded(query, limit, TermMatch::Any)
            .expect("search");
    }
    ranked
        .into_iter()
        .map(|(hit, _)| {
            let pack = library
                .article_pack(&hit.key.project, hit.key.page_id)
                .expect("pack")
                .unwrap_or_default();
            (hit, pack)
        })
        .collect()
}

fn read_only(root: &Path) -> Connection {
    Connection::open_with_flags(
        root.join("library.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .expect("database")
}

/// One line per row of `sql`, whose single column is text.
fn rows(conn: &Connection, sql: &str, out: &mut impl std::io::Write) {
    let mut statement = conn.prepare(sql).expect("prepare");
    let mut rows = statement.query([]).expect("query");
    while let Some(row) = rows.next().expect("row") {
        writeln!(out, "{}", row.get::<_, String>(0).expect("text")).expect("write");
    }
}

fn dump(root: &Path, out: &Path) {
    std::fs::create_dir_all(out).expect("out");
    let create =
        |name: &str| std::io::BufWriter::new(File::create(out.join(name)).expect("output file"));
    let library = open(root);
    let mut answers = create("answers.txt");
    writeln!(answers, "search_health {:?}", library.search_health()).expect("write");
    for query in QUERIES {
        for limit in [20, 100] {
            writeln!(answers, "== {query:?} limit {limit}").expect("write");
            for (hit, pack) in app_search(&library, query, limit) {
                writeln!(
                    answers,
                    "{}\t{}\t{pack}\t{}",
                    hit.key.page_id, hit.revision_id, hit.title
                )
                .expect("write");
            }
        }
    }
    drop(library);
    let conn = read_only(root);
    let mut state = create("state.txt");
    rows(
        &conn,
        "SELECT 'pack ' || pack_id || ' ' || version || ' ' || digest || ' ' || kind || ' ' || state
         FROM packs ORDER BY pack_id, digest",
        &mut state,
    );
    rows(
        &conn,
        "SELECT 'article ' || p.digest || ' ' || a.page_id || ' ' || a.revision_id || ' '
                || hex(a.frame_sha256) || ' ' || (a.fts_rowid IS NOT NULL) || ' ' || a.title
         FROM articles a JOIN packs p ON p.id=a.pack ORDER BY p.digest, a.page_id",
        &mut state,
    );
    // What bm25 ranks with (REM-022): the number of entries and each column's
    // tokens, and each searched article's own lengths.
    rows(
        &conn,
        "SELECT 'totals ' || hex(block) FROM article_fts_data WHERE id=1",
        &mut state,
    );
    rows(
        &conn,
        "SELECT 'length ' || p.digest || ' ' || a.page_id || ' ' || hex(d.sz)
         FROM articles a JOIN packs p ON p.id=a.pack
         JOIN article_fts_docsize d ON d.id=a.fts_rowid ORDER BY p.digest, a.page_id",
        &mut state,
    );
    rows(
        &conn,
        "SELECT 'title ' || t.project || ' ' || t.normalized || ' ' || p.digest || ' ' || t.page_id
         FROM titles t JOIN packs p ON p.id=t.pack ORDER BY t.project, t.normalized, p.digest",
        &mut state,
    );
    let sample: Vec<i64> = conn
        .prepare("SELECT DISTINCT page_id FROM articles ORDER BY page_id")
        .expect("prepare")
        .query_map([], |row| row.get(0))
        .expect("query")
        .map(|page| page.expect("page"))
        .step_by(53)
        .collect();
    drop(conn);
    let library = open(root);
    for page in sample {
        let found = library
            .article_with_source(PROJECT, page as u64)
            .expect("article")
            .expect("listed article");
        writeln!(
            answers,
            "article {page} {} {:x}",
            found.pack,
            Sha256::digest(format!("{:?}", found.article).as_bytes())
        )
        .expect("write");
    }
    state.flush().expect("flush");
    answers.flush().expect("flush");
}

/// What the `read` stream asks for, chosen before the library opens.
struct Targets {
    pages: Vec<(i64, String)>,
    images: Vec<String>,
}

fn targets(root: &Path) -> Targets {
    let conn = read_only(root);
    let pages = conn
        .prepare("SELECT page_id, title FROM articles ORDER BY random() LIMIT 3000")
        .expect("prepare")
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query")
        .map(|row| row.expect("row"))
        .collect();
    let images = conn
        .prepare("SELECT lower(hex(sha256)) FROM images ORDER BY random() LIMIT 1000")
        .expect("prepare")
        .query_map([], |row| row.get(0))
        .expect("query")
        .map(|row| row.expect("row"))
        .collect();
    Targets { pages, images }
}

const KINDS: [&str; 4] = ["open", "title", "image", "search"];

/// The pause between two reads of the stream.
const READ_PAUSE: Duration = Duration::from_millis(10);

/// Read until `stop`, returning `(kind, milliseconds)` of each read.
fn read_stream(library: &Library, targets: &Targets, stop: &AtomicBool) -> Vec<(usize, f64)> {
    let mut done = Vec::new();
    let mut n = 0usize;
    while !stop.load(Ordering::Relaxed) {
        let (page, title) = &targets.pages[n % targets.pages.len()];
        let mut kind = n % KINDS.len();
        if kind == 2 && targets.images.is_empty() {
            kind = 0;
        }
        let started = Instant::now();
        match kind {
            0 => {
                library.article(PROJECT, *page as u64).expect("article");
            }
            1 => {
                library.lookup_title(PROJECT, title).expect("title");
            }
            2 => {
                let image = &targets.images[n % targets.images.len()];
                library.image(image).expect("image");
            }
            _ => {
                app_search(library, RARE[(n / KINDS.len()) % RARE.len()], 20);
            }
        }
        done.push((kind, started.elapsed().as_secs_f64() * 1000.0));
        n += 1;
        std::thread::sleep(READ_PAUSE);
    }
    done
}

fn percentiles(mut ms: Vec<f64>) -> String {
    if ms.is_empty() {
        return "n=0".into();
    }
    ms.sort_by(f64::total_cmp);
    let at = |share: f64| ms[((ms.len() - 1) as f64 * share).round() as usize];
    format!(
        "n={} p50={:.2} p95={:.2} p99={:.2} max={:.1} over100ms={}",
        ms.len(),
        at(0.50),
        at(0.95),
        at(0.99),
        at(1.0),
        ms.iter().filter(|&&ms| ms >= 100.0).count()
    )
}

fn run_phase(library: &Library, phase: &str) {
    let (name, argument) = phase.split_once(':').unwrap_or((phase, ""));
    let seconds = || Duration::from_secs(argument.parse().expect("seconds"));
    match name {
        "idle" => std::thread::sleep(seconds()),
        "search" => {
            // `search:<seconds>[:<query>]`.
            let (seconds, query) = argument.split_once(':').unwrap_or((argument, "the"));
            let until = Instant::now() + Duration::from_secs(seconds.parse().expect("seconds"));
            let mut times = Vec::new();
            while Instant::now() < until {
                let started = Instant::now();
                app_search(library, query, 100);
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                // A reader typing again, not a loop that never lets go.
                std::thread::sleep(Duration::from_millis(100));
            }
            println!("phase {phase} expensive-search {}", percentiles(times));
        }
        "install" => install(library, Path::new(argument)),
        "remove" => remove(library, argument),
        "merge" => {
            let report = library.merge_search_index(&|| false).expect("merge");
            println!("phase {phase} {report:?}");
        }
        other => panic!("unknown phase {other}"),
    }
}

fn read(root: &Path, phases: &[String]) {
    let targets = targets(root);
    let library = open(root);
    // Every phase starts with the same pages in the system's cache.
    for (page, _) in &targets.pages {
        library.article(PROJECT, *page as u64).expect("article");
    }
    for query in RARE.iter().chain(&["the"]) {
        app_search(&library, query, 100);
    }
    // The reads of every phase of one name (`install`, `idle`, …) together.
    let mut together: BTreeMap<&str, Vec<(usize, f64)>> = BTreeMap::new();
    for phase in phases {
        let stop = AtomicBool::new(false);
        let (done, seconds) = std::thread::scope(|scope| {
            let reader = scope.spawn(|| read_stream(&library, &targets, &stop));
            std::thread::sleep(Duration::from_millis(500));
            let started = Instant::now();
            run_phase(&library, phase);
            let seconds = started.elapsed().as_secs_f64();
            stop.store(true, Ordering::Relaxed);
            (reader.join().expect("reader"), seconds)
        });
        println!("phase {phase} seconds={seconds:.2}");
        for &(kind, ms) in done.iter().filter(|read| read.1 >= 100.0) {
            println!("phase {phase} slow {} {ms:.0}", KINDS[kind]);
        }
        report(&format!("phase {phase}"), &done);
        let name = phase.split(':').next().unwrap_or(phase);
        together.entry(name).or_default().extend(done);
    }
    for (name, done) in &together {
        report(&format!("all {name}"), done);
    }
}

fn report(label: &str, done: &[(usize, f64)]) {
    for (kind, name) in KINDS.iter().enumerate() {
        let ms = done
            .iter()
            .filter(|read| read.0 == kind)
            .map(|read| read.1)
            .collect();
        println!("{label} {name} {}", percentiles(ms));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, mode, rest @ ..] = args.as_slice() else {
        panic!(
            "usage: library_ops <root> batch <op>... | dump <out-dir> | read <phase>... | rebuild"
        );
    };
    let root = Path::new(root);
    match mode.as_str() {
        "batch" => batch(root, rest),
        "dump" => dump(root, Path::new(rest.first().expect("out dir"))),
        "read" => read(root, rest),
        "rebuild" => {
            let library = open(root);
            let cost = measured(root, || {
                library
                    .rebuild_search(&|| false, &|_, _| {})
                    .expect("rebuild");
            });
            println!("rebuild {cost}");
        }
        other => panic!("unknown mode {other}"),
    }
}
