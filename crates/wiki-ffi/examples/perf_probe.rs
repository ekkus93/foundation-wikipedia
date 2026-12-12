//! QA-002: time the offline library's core operations on this machine, as
//! the apps call them: install `.wpack` files (full verification and
//! indexing into the library), search, and open articles for display.
//!
//! `cargo run --release -p wiki-ffi --example perf_probe -- <pack.wpack>[:<more.wpack>...] <empty-dir> [rounds]`
//!
//! Image volumes go before the article packs that use them. The packs are
//! streamed, never moved. Prints one JSON object. Nothing is downloaded;
//! `<empty-dir>` becomes a fresh library and may be deleted afterwards.

use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wiki_ffi::android::{InstallReviewer, LibraryError, OfflineLibrary, PackReview, PackSource};

struct FileSource(Mutex<std::fs::File>);

impl PackSource for FileSource {
    fn read(&self, max_bytes: u32) -> Result<Vec<u8>, LibraryError> {
        let mut buffer = vec![0; max_bytes as usize];
        let count = self
            .0
            .lock()
            .unwrap()
            .read(&mut buffer)
            .map_err(|_| LibraryError::SourceFailed)?;
        buffer.truncate(count);
        Ok(buffer)
    }
}

struct Approve;

impl InstallReviewer for Approve {
    fn approve(&self, _review: PackReview) -> bool {
        true
    }
}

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
    let packs: Vec<String> = pack
        .split(':')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    let mut pack_bytes = 0;
    for pack in &packs {
        pack_bytes += std::fs::metadata(pack).map_err(|e| e.to_string())?.len();
    }

    let started = Instant::now();
    let library =
        OfflineLibrary::new(dir.to_string_lossy().into_owned()).map_err(|e| format!("{e:?}"))?;
    let library_open = started.elapsed();

    let started = Instant::now();
    let mut articles = 0;
    let mut images = 0;
    for pack in &packs {
        let file = std::fs::File::open(pack).map_err(|e| format!("{pack}: {e}"))?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        let installed = library
            .install_pack_stream(
                Arc::new(FileSource(Mutex::new(file))),
                Arc::new(Approve),
                size,
            )
            .map_err(|e| format!("install {pack}: {e:?}"))?;
        articles += installed.articles;
        images += installed.images;
    }
    let install = started.elapsed();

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
        ("packs", packs.len().to_string()),
        ("articles", articles.to_string()),
        ("images", images.to_string()),
        ("pack_bytes", pack_bytes.to_string()),
        ("installed_bytes", disk.to_string()),
        ("library_open_ms", ms(library_open).to_string()),
        ("install_ms", ms(install).to_string()),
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
