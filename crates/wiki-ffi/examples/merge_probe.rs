//! REM-017.3: merge a library's search index and time it, while searching.
//!
//! `cargo run --release -p wiki-ffi --example merge_probe -- <library-dir> <query>...`
//!
//! Opens the library as the apps do, merges its full-text index (as
//! `OfflineLibrary::merge_search_index` does) on one thread, and runs the
//! queries in a loop on another, so the worst search time during the merge
//! is seen. Prints one JSON object. It writes to the library.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use wiki_ffi::android::{DownloadObserver, OfflineLibrary};

struct Never;
impl DownloadObserver for Never {
    fn progress(&self, _: u64, _: u64) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, queries) = match args.split_first() {
        Some((dir, queries)) if !queries.is_empty() => (dir.clone(), queries.to_vec()),
        _ => return Err("usage: merge_probe <library-dir> <query>...".into()),
    };
    let library = OfflineLibrary::new(dir).map_err(|e| format!("{e:?}"))?;
    let done = Arc::new(AtomicBool::new(false));
    let searcher = {
        let (library, done) = (library.clone(), done.clone());
        std::thread::spawn(move || {
            let mut times = Vec::new();
            while !done.load(Ordering::Relaxed) {
                for query in &queries {
                    let started = Instant::now();
                    let _ = library.search(query.clone(), 20);
                    times.push(started.elapsed().as_secs_f64() * 1000.0);
                }
            }
            times
        })
    };
    let started = Instant::now();
    let result = library
        .merge_search_index(Arc::new(Never))
        .map_err(|e| format!("{e:?}"))?;
    let merge_s = started.elapsed().as_secs_f64();
    done.store(true, Ordering::Relaxed);
    let mut times = searcher.join().map_err(|_| "search thread".to_string())?;
    times.sort_by(f64::total_cmp);
    let pick = |p: f64| times[((times.len() - 1) as f64 * p) as usize];
    println!(
        "{{\"merge_s\":{merge_s:.1},\"segments_before\":{},\"segments_after\":{},\"steps\":{},\"settled\":{},\"searches_during\":{},\"search_ms_median\":{:.1},\"search_ms_p99\":{:.1},\"search_ms_max\":{:.1}}}",
        result.segments_before,
        result.segments_after,
        result.steps,
        result.settled,
        times.len(),
        pick(0.5),
        pick(0.99),
        times[times.len() - 1]
    );
    Ok(())
}
