//! REM-017.3: time the first search after opening a library in a fresh
//! process, against repeat searches.
//!
//! `cargo run --release -p wiki-ffi --example first_search_probe -- <library-dir> <query> [more queries...]`
//!
//! Prints one JSON object: open time, then each query's first-run time and
//! its second-run time. The library at `<library-dir>` is opened as the apps
//! open it; nothing is downloaded or written outside it.

use std::time::Instant;

use wiki_ffi::android::OfflineLibrary;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (dir, queries) = match args.split_first() {
        Some((dir, queries)) if !queries.is_empty() => (dir.clone(), queries.to_vec()),
        _ => return Err("usage: first_search_probe <library-dir> <query>...".into()),
    };
    let started = Instant::now();
    let library = OfflineLibrary::new(dir).map_err(|e| format!("{e:?}"))?;
    let open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut runs = Vec::new();
    for query in queries {
        let mut times = Vec::new();
        let mut hits = 0;
        for _ in 0..2 {
            let started = Instant::now();
            hits = library
                .search(query.clone(), 20)
                .map_err(|e| format!("{e:?}"))?
                .len();
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        runs.push(format!(
            "{{\"query\":{query:?},\"hits\":{hits},\"first_ms\":{:.2},\"second_ms\":{:.2}}}",
            times[0], times[1]
        ));
    }
    println!(
        "{{\"open_ms\":{open_ms:.2},\"searches\":[{}]}}",
        runs.join(",")
    );
    Ok(())
}
