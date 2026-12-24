//! REM-022.1/.3: what a search returns and costs on a full library, through
//! the call both apps make.
//!
//! ```text
//! cargo run --release -p wiki-ffi --example search_probe -- <data-dir> rank
//! cargo run --release -p wiki-ffi --example search_probe -- <data-dir> cost <query> [warm-index]
//! cargo run --release -p wiki-ffi --example search_probe -- <data-dir> merge
//! ```
//!
//! `<data-dir>` is the app's data directory: the library is in its `library`
//! subdirectory. `rank` prints a fixed query set with the expected article's
//! place; `cost` runs one query twice in this process, between `MARK` lines
//! on standard error (for `strace`), and prints times and `/proc/self/io`
//! deltas; `merge` runs the search merge the apps schedule. Linux only.

use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use wiki_ffi::android::{DownloadObserver, OfflineLibrary};

/// `(query, the title a reader would expect first)`; empty where no single
/// article is expected.
const QUERIES: &[(&str, &str)] = &[
    ("DNA", "DNA"),
    ("Water", "Water"),
    ("Gravity", "Gravity"),
    ("Evolution", "Evolution"),
    ("Cell", "Cell (biology)"),
    ("Electron", "Electron"),
    ("Theory", "Theory"),
    ("Photosynthesis", "Photosynthesis"),
    ("Calculus", "Calculus"),
    ("Energy", "Energy"),
    ("Light", "Light"),
    ("Atom", "Atom"),
    ("Protein", "Protein"),
    ("Earth", "Earth"),
    ("Sun", "Sun"),
    ("Moon", "Moon"),
    ("Carbon", "Carbon"),
    ("Oxygen", "Oxygen"),
    ("Enzyme", "Enzyme"),
    ("Virus", "Virus"),
    ("Bacteria", "Bacteria"),
    ("Mathematics", "Mathematics"),
    ("Physics", "Physics"),
    ("Chemistry", "Chemistry"),
    ("Biology", "Biology"),
    ("Algorithm", "Algorithm"),
    ("Matrix", "Matrix (mathematics)"),
    ("Vector", "Vector (mathematics and physics)"),
    ("Group", "Group (mathematics)"),
    ("Field", "Field (mathematics)"),
    ("Ring", "Ring (mathematics)"),
    ("Set", "Set (mathematics)"),
    ("Function", "Function (mathematics)"),
    ("Graph", "Graph (discrete mathematics)"),
    ("Python", "Python (programming language)"),
    ("speed of light", "Speed of light"),
    ("general relativity", "General relativity"),
    ("periodic table", "Periodic table"),
    ("natural selection", "Natural selection"),
    ("black hole", "Black hole"),
    ("plate tectonics", "Plate tectonics"),
    ("Pythagorean theorem", "Pythagorean theorem"),
    ("Turing machine", "Turing machine"),
    ("citric acid cycle", "Citric acid cycle"),
    (
        "Python programming language",
        "Python (programming language)",
    ),
    ("dna", "DNA"),
    ("general_relativity", "General relativity"),
    ("schrodinger equation", "Schrödinger equation"),
    ("mobius strip", "Möbius strip"),
    ("poincare conjecture", "Poincaré conjecture"),
    ("quantum", ""),
    ("Mercury", "Mercury (element)"),
    ("Cell (disambiguation)", ""),
    ("powerhouse of the cell", "Mitochondria"),
    ("why is the sky blue", "Diffuse sky radiation"),
    ("c", ""),
    ("e", "E (mathematical constant)"),
    ("the", ""),
    ("qzxvbnq", ""),
];

struct Quiet;

impl DownloadObserver for Quiet {
    fn progress(&self, _done: u64, _total: u64) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn search(library: &OfflineLibrary, query: &str, limit: u32) -> Result<Vec<String>, String> {
    let hits = library
        .search(query.to_owned(), limit)
        .map_err(|error| format!("{query:?}: {error:?}"))?;
    Ok(hits.into_iter().map(|hit| hit.title).collect())
}

/// `(rchar, syscr, read_bytes)` of this process so far.
fn io_counts() -> (u64, u64, u64) {
    let text = std::fs::read_to_string("/proc/self/io").unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim().parse().ok())
            .unwrap_or(0)
    };
    (field("rchar:"), field("syscr:"), field("read_bytes:"))
}

fn rank(library: &OfflineLibrary) -> Result<(), String> {
    for &(query, expected) in QUERIES {
        let started = Instant::now();
        let shown = search(library, query, 20)?;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let more = search(library, query, 100)?;
        let place = |titles: &[String]| {
            titles
                .iter()
                .position(|title| title == expected)
                .map_or_else(|| "-".to_owned(), |at| (at + 1).to_string())
        };
        println!(
            "== {query:?}\texpected={expected:?}\tat20={}\tat100={}\thits={}/{}\tprefix={}\tms={ms:.0}",
            place(&shown),
            place(&more),
            shown.len(),
            more.len(),
            more.starts_with(&shown),
        );
        for (at, title) in shown.iter().enumerate() {
            println!("{}\t{title}", at + 1);
        }
    }
    Ok(())
}

/// One `write` call, so that a trace shows it as one line.
fn mark(run: &str, edge: &str) -> Result<(), String> {
    std::io::stderr()
        .write_all(format!("MARK {run} {edge}\n").as_bytes())
        .map_err(|error| error.to_string())
}

fn cost(library: &OfflineLibrary, query: &str, warm_index: bool) -> Result<(), String> {
    if warm_index {
        library
            .warm_search_index(Arc::new(Quiet))
            .map_err(|error| format!("{error:?}"))?;
    }
    let mut runs = Vec::new();
    let mut hits = 0;
    for run in ["first", "second"] {
        mark(run, "start")?;
        let before = io_counts();
        let started = Instant::now();
        hits = search(library, query, 20)?.len();
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let after = io_counts();
        mark(run, "end")?;
        runs.push(format!(
            "{run}_ms={ms:.1}\t{run}_rchar={}\t{run}_syscr={}\t{run}_disk={}",
            after.0 - before.0,
            after.1 - before.1,
            after.2 - before.2
        ));
    }
    println!("{query:?}\thits={hits}\t{}", runs.join("\t"));
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: search_probe <data-dir> rank | merge | cost <query> [warm-index]";
    let (dir, mode) = match args.as_slice() {
        [dir, mode, ..] => (dir, mode.as_str()),
        _ => return Err(usage.into()),
    };
    let dir = std::fs::canonicalize(dir).map_err(|error| error.to_string())?;
    let library = OfflineLibrary::new(dir.to_string_lossy().into_owned())
        .map_err(|error| format!("{error:?}"))?;
    match (mode, args.get(2)) {
        ("rank", _) => rank(&library),
        ("cost", Some(query)) => cost(&library, query, args.len() > 3),
        ("merge", _) => {
            let started = Instant::now();
            let report = library
                .merge_search_index(Arc::new(Quiet))
                .map_err(|error| format!("{error:?}"))?;
            println!(
                "merge {:.1} s, {} steps, segments {} -> {}, settled {}",
                started.elapsed().as_secs_f64(),
                report.steps,
                report.segments_before,
                report.segments_after,
                report.settled
            );
            Ok(())
        }
        _ => Err(usage.into()),
    }
}
