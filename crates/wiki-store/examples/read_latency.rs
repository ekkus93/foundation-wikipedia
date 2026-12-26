//! REM-022 measurement: how long a reader's search, article open and pack
//! listing take while a batch of packs installs, while the search index is
//! then merged, and afterwards with nothing writing.
//!
//! ```text
//! cargo run --release -p wiki-store --example read_latency -- \
//!     <library-root> <pack.wpack>...
//! ```
//!
//! One thread installs the packs (streamed, as the app streams a picked
//! file) and then merges. Another reads meanwhile, as the app does: it
//! searches one query of a fixed set, opens the first hit's article and
//! lists the packs, pausing [`PAUSE`] before each. It prints every read and then
//! p50, p95 and the longest of each kind in each phase, the batch and merge
//! times, the largest database and log, and the process's peak memory and
//! bytes written (the last two on Linux). With `NO_READS` set nothing
//! reads, for the writes alone.

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use wiki_pack_format::signature::OFFICIAL_KEYS;
use wiki_store::library::Library;

const PAUSE: Duration = Duration::from_millis(200);
/// How long reads go on after the merge.
const IDLE: Duration = Duration::from_secs(30);
const PHASES: [&str; 3] = ["install", "merge", "idle"];
const KINDS: [&str; 3] = ["search", "open", "list"];
const QUERIES: [&str; 12] = [
    "speed of light",
    "photosynthesis",
    "cell",
    "quantum mechanics",
    "prime number",
    "DNA replication",
    "black hole",
    "periodic table",
    "why is the sky blue",
    "Newton's laws of motion",
    "enzyme",
    "plate tectonics",
];

struct Sample {
    phase: usize,
    kind: usize,
    took: Duration,
    waited: Duration,
}

/// Time this thread spent waiting for a connection since the last call.
/// The library does not say; a measuring build replaces this.
fn waited() -> Duration {
    Duration::ZERO
}

fn timed<T>(samples: &mut Vec<Sample>, phase: usize, kind: usize, work: impl FnOnce() -> T) -> T {
    waited();
    let started = Instant::now();
    let result = work();
    samples.push(Sample {
        phase,
        kind,
        took: started.elapsed(),
        waited: waited(),
    });
    result
}

fn read_once(library: &Library, samples: &mut Vec<Sample>, phase: usize, query: &str) {
    // As `OfflineLibrary::search` does: the search, then each hit's pack.
    let hits = timed(samples, phase, 0, || {
        let hits = library.search_with_saved(query, 20, &[]).expect("search");
        for hit in &hits {
            library
                .article_pack(&hit.key.project, hit.key.page_id)
                .expect("pack of a hit");
        }
        hits
    });
    // Each read at a time of its own, so none rides on the last one's turn.
    std::thread::sleep(PAUSE);
    if let Some(hit) = hits.first() {
        timed(samples, phase, 1, || {
            library
                .article_with_source(&hit.key.project, hit.key.page_id)
                .expect("open")
        });
    }
    std::thread::sleep(PAUSE);
    timed(samples, phase, 2, || library.packs().expect("list"));
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

fn proc_field(file: &str, name: &str) -> String {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix(name).map(|rest| rest.trim().to_owned()))
        })
        .unwrap_or_default()
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1e3
}

fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    let at = (sorted.len() * percent).div_ceil(100);
    sorted[at.saturating_sub(1).min(sorted.len() - 1)]
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("library root"));
    let packs: Vec<PathBuf> = args.map(PathBuf::from).collect();
    std::fs::create_dir_all(&root).expect("root");
    let library = Library::open(&root, OFFICIAL_KEYS).expect("open");
    let quiet = std::env::var_os("NO_READS").is_some();
    let phase = AtomicUsize::new(0);
    let done = AtomicBool::new(false);
    let mut samples = Vec::new();
    let (mut most_database, mut most_log) = (0, 0);
    let (mut batch, mut merge) = (Duration::ZERO, Duration::ZERO);
    std::thread::scope(|scope| {
        let (library, phase, done) = (&library, &phase, &done);
        let reads = scope.spawn(move || {
            let mut samples = Vec::new();
            let mut queries = QUERIES.iter().cycle();
            while !quiet && !done.load(Ordering::SeqCst) {
                let query = queries.next().expect("cycle");
                read_once(library, &mut samples, phase.load(Ordering::SeqCst), query);
                std::thread::sleep(PAUSE);
            }
            samples
        });
        let writes = scope.spawn(move || {
            let started = Instant::now();
            for path in &packs {
                let input = BufReader::with_capacity(1 << 20, File::open(path).expect("pack"));
                library
                    .install(input, u64::MAX, |_| true)
                    .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
            }
            let batch = started.elapsed();
            phase.store(1, Ordering::SeqCst);
            let started = Instant::now();
            library.merge_search_index(&|| false).expect("merge");
            let merge = started.elapsed();
            phase.store(2, Ordering::SeqCst);
            std::thread::sleep(if quiet { Duration::ZERO } else { IDLE });
            done.store(true, Ordering::SeqCst);
            (batch, merge)
        });
        while !done.load(Ordering::SeqCst) {
            most_database = most_database.max(size(&root.join("library.sqlite")));
            most_log = most_log.max(size(&root.join("library.sqlite-wal")));
            std::thread::sleep(Duration::from_millis(50));
            if writes.is_finished() {
                done.store(true, Ordering::SeqCst);
            }
        }
        (batch, merge) = writes.join().expect("installs");
        samples = reads.join().expect("reads");
    });
    println!("phase\tkind\ttook_ms\twaited_ms");
    for sample in &samples {
        println!(
            "{}\t{}\t{:.3}\t{:.3}",
            PHASES[sample.phase],
            KINDS[sample.kind],
            millis(sample.took),
            millis(sample.waited)
        );
    }
    println!("\nphase\tkind\tn\ttook_p50\tp95\tmax\twaited_p50\tp95\tmax (ms)");
    for (p, phase) in PHASES.iter().enumerate() {
        for (k, kind) in KINDS.iter().enumerate() {
            let of = |field: fn(&Sample) -> Duration| {
                let mut all: Vec<Duration> = samples
                    .iter()
                    .filter(|sample| sample.phase == p && sample.kind == k)
                    .map(field)
                    .collect();
                all.sort();
                all
            };
            let (took, waited) = (of(|s| s.took), of(|s| s.waited));
            if took.is_empty() {
                continue;
            }
            println!(
                "{phase}\t{kind}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}",
                took.len(),
                millis(percentile(&took, 50)),
                millis(percentile(&took, 95)),
                millis(took[took.len() - 1]),
                millis(percentile(&waited, 50)),
                millis(percentile(&waited, 95)),
                millis(waited[waited.len() - 1]),
            );
        }
    }
    println!("batch_s\t{:.1}", batch.as_secs_f64());
    println!("merge_s\t{:.1}", merge.as_secs_f64());
    println!("peak_database_bytes\t{most_database}");
    println!("peak_log_bytes\t{most_log}");
    println!("peak_rss\t{}", proc_field("/proc/self/status", "VmHWM:"));
    println!(
        "write_bytes\t{}",
        proc_field("/proc/self/io", "write_bytes:")
    );
}
