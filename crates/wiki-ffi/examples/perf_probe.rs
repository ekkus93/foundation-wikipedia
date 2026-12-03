//! QA-002: time the offline library's core operations on this machine, as
//! the apps call them: install a `.wpack` (full verification), activate it
//! (verified open), search, and open articles for display.
//!
//! `cargo run --release -p wiki-ffi --example perf_probe -- <pack.wpack> <empty-dir> [rounds]`
//!
//! Prints one JSON object. Nothing is downloaded; `<empty-dir>` becomes a
//! fresh library and may be deleted afterwards.

use std::time::{Duration, Instant};

use wiki_ffi::android::OfflineLibrary;

const QUERIES: &[&str] = &[
    "Moon", "Earth", "water", "light", "gravity", "tide", "sun", "planet", "energy", "Einstein",
];

fn ms(duration: Duration) -> f64 {
    (duration.as_secs_f64() * 1000.0 * 100.0).round() / 100.0
}

fn percentile(sorted: &[Duration], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    ms(sorted[index])
}

/// Peak resident memory of this process so far (Linux and Android), in KiB.
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (pack, dir) = match args.as_slice() {
        [pack, dir, ..] => (pack.clone(), dir.clone()),
        _ => return Err("usage: perf_probe <pack.wpack> <empty-dir> [rounds]".into()),
    };
    let rounds: usize = args
        .get(2)
        .map_or(Ok(20), |n| n.parse())
        .map_err(|_| "rounds must be a number")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dir = std::fs::canonicalize(&dir).map_err(|e| e.to_string())?;
    if std::fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err(format!("{} must be empty", dir.display()));
    }
    let pack = std::fs::canonicalize(&pack)
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();
    let pack_bytes = std::fs::metadata(&pack).map_err(|e| e.to_string())?.len();

    let started = Instant::now();
    let library =
        OfflineLibrary::new(dir.to_string_lossy().into_owned()).map_err(|e| format!("{e:?}"))?;
    let library_open = started.elapsed();

    let started = Instant::now();
    let installed = library
        .install_pack(pack.clone(), true)
        .map_err(|e| format!("install: {e:?}"))?;
    let install = started.elapsed();

    let started = Instant::now();
    library
        .activate(installed.snapshot_id.clone())
        .map_err(|e| format!("activate: {e:?}"))?;
    let activate = started.elapsed();

    let mut searches = Vec::new();
    let mut opens = Vec::new();
    let mut html_bytes = 0usize;
    let mut first_open = None;
    for _ in 0..rounds {
        for query in QUERIES {
            let started = Instant::now();
            let hits = library
                .search((*query).to_owned(), 20)
                .map_err(|e| format!("search: {e:?}"))?;
            searches.push(started.elapsed());
            if let Some(hit) = hits.first() {
                let started = Instant::now();
                let page = library
                    .open_page(hit.project.clone(), hit.page_id)
                    .map_err(|e| format!("open: {e:?}"))?;
                let took = started.elapsed();
                first_open.get_or_insert(took);
                opens.push(took);
                html_bytes = html_bytes.max(page.map_or(0, |p| p.html.len()));
            }
        }
    }
    searches.sort();
    opens.sort();
    let disk: u64 = walk(&dir);
    let fields: Vec<(&str, String)> = vec![
        ("pack", format!("{:?}", installed.snapshot_id)),
        ("articles", installed.articles.to_string()),
        ("pack_bytes", pack_bytes.to_string()),
        ("installed_bytes", disk.to_string()),
        ("library_open_ms", ms(library_open).to_string()),
        ("install_ms", ms(install).to_string()),
        ("activate_ms", ms(activate).to_string()),
        ("searches", searches.len().to_string()),
        ("search_p50_ms", percentile(&searches, 0.5).to_string()),
        ("search_p95_ms", percentile(&searches, 0.95).to_string()),
        ("search_max_ms", percentile(&searches, 1.0).to_string()),
        ("article_opens", opens.len().to_string()),
        (
            "first_article_open_ms",
            first_open.map_or(0.0, ms).to_string(),
        ),
        ("article_open_p50_ms", percentile(&opens, 0.5).to_string()),
        ("article_open_p95_ms", percentile(&opens, 0.95).to_string()),
        ("largest_article_html_bytes", html_bytes.to_string()),
        (
            "peak_rss_kib",
            peak_rss_kib().map_or("null".into(), |k| k.to_string()),
        ),
    ];
    let body: Vec<String> = fields
        .iter()
        .map(|(key, value)| format!("  \"{key}\": {value}"))
        .collect();
    println!("{{\n{}\n}}", body.join(",\n"));
    Ok(())
}

fn walk(path: &std::path::Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        std::fs::read_dir(path)
            .map(|entries| entries.flatten().map(|e| walk(&e.path())).sum())
            .unwrap_or(0)
    } else {
        meta.len()
    }
}
