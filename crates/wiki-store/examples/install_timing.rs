//! REM-017 measurement: time each pack of a batch install, with or without
//! the search-index merge the Android app schedules after every install.
//!
//! ```text
//! cargo run --release -p wiki-store --example install_timing -- \
//!     <library-root> <none|after-each> <pack.wpack>...
//! ```
//!
//! `after-each` copies the app (`RustOfflineLibrary.scheduleSearchMerge`):
//! 5 s after an install, a merge starts on another thread; the next install's
//! completion stops a merge still running and schedules a new one. Packs are
//! streamed in (never moved), as the app streams a picked file.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use wiki_pack_format::signature::OFFICIAL_KEYS;
use wiki_store::library::Library;

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("library root"));
    let mode = args.next().expect("none or after-each");
    let merge = match mode.as_str() {
        "none" => false,
        "after-each" => true,
        other => panic!("unknown mode {other}"),
    };
    let packs: Vec<PathBuf> = args.map(PathBuf::from).collect();
    std::fs::create_dir_all(&root).expect("root");
    let library = Arc::new(Library::open(&root, OFFICIAL_KEYS).expect("open"));
    let generation = Arc::new(AtomicU64::new(0));
    let mut merges = Vec::new();
    let batch = Instant::now();
    println!("pack\tseconds\tsegments_after");
    for path in &packs {
        let started = Instant::now();
        let input = BufReader::with_capacity(1 << 20, File::open(path).expect("pack"));
        library
            .install(input, u64::MAX, |_| true)
            .unwrap_or_else(|error| panic!("{}: {error:?}", path.display()));
        let seconds = started.elapsed().as_secs_f64();
        let segments = library.search_segments().expect("segments");
        println!(
            "{}\t{seconds:.1}\t{segments:?}",
            path.file_name().unwrap().to_string_lossy()
        );
        if merge {
            let mine = generation.fetch_add(1, Ordering::SeqCst) + 1;
            let library = Arc::clone(&library);
            let generation = Arc::clone(&generation);
            merges.push(std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(5));
                if generation.load(Ordering::SeqCst) != mine {
                    return;
                }
                let started = Instant::now();
                let stopped = || generation.load(Ordering::SeqCst) != mine;
                let report = library.merge_search_index(&stopped).expect("merge");
                eprintln!(
                    "merge after install {mine}: {:.1} s, {} steps, segments {:?} -> {:?}, settled {}",
                    started.elapsed().as_secs_f64(),
                    report.steps,
                    report.segments_before,
                    report.segments_after,
                    report.settled
                );
            }));
        }
    }
    println!("batch\t{:.1}", batch.elapsed().as_secs_f64());
    for handle in merges {
        handle.join().expect("merge thread");
    }
}
