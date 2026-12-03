//! QA-002 regression check: the offline library's core operations on a
//! 500-article pack (the builder's pack cap) stay within budgets.
//!
//! The budgets are deliberately loose (see
//! `docs/QA_002_PERFORMANCE_BUDGETS_2026-12-03.md`): they are set at about
//! 10 times what an unoptimised (debug) build measures on the development
//! machine, so a slower CI runner passes while a change that makes search
//! or article opening scale badly (re-verifying the pack on every call, a
//! scan instead of an index lookup) fails. Real-device numbers are in the
//! evidence document, measured with `examples/perf_probe.rs`.

mod support;

use std::time::{Duration, Instant};

use support::{article, build_pack_of, test_dir};
use wiki_ffi::android::OfflineLibrary;

/// Articles in the synthetic pack.
const ARTICLES: u64 = 500;
/// Each article's HTML, about the size of a mid-length Wikipedia article.
const PARAGRAPHS: usize = 60;

// Measured in a debug build on the development machine (2026-12-03):
// install 2.1 s, activate 0.63–0.78 s, search p95 8.8–9.4 ms, open p95
// 8.6–9.2 ms. Budgets are about ten times those.
const INSTALL_BUDGET: Duration = Duration::from_secs(20);
const ACTIVATE_BUDGET: Duration = Duration::from_secs(8);
const SEARCH_P95_BUDGET: Duration = Duration::from_millis(100);
const OPEN_P95_BUDGET: Duration = Duration::from_millis(100);

const WORDS: &[&str] = &[
    "orbit", "tide", "gravity", "planet", "energy", "light", "atom", "river", "mountain", "music",
];

fn p95(mut samples: Vec<Duration>) -> Duration {
    samples.sort();
    samples[(samples.len() - 1) * 95 / 100]
}

#[test]
fn core_library_operations_stay_within_their_budgets() {
    let dir = test_dir("performance-budgets");
    let src = dir.0.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let articles = (1..=ARTICLES)
        .map(|page_id| {
            let word = WORDS[page_id as usize % WORDS.len()];
            let title = format!("Topic {page_id} {word}");
            let lead = format!("Article {page_id} explains {word} and related ideas.");
            let mut page = article(page_id, &title, &lead);
            let mut body = String::new();
            for n in 0..PARAGRAPHS {
                use std::fmt::Write;
                write!(
                    body,
                    "<p>Paragraph {n} of {title} discusses {word} in some detail, with \
                     <a href=\"./Topic_{}\">a link</a> and <b>emphasis</b>.</p>",
                    (page_id + n as u64) % ARTICLES + 1
                )
                .unwrap();
            }
            page.rendered_html = format!("<article><h1>{title}</h1><p>{lead}</p>{body}</article>");
            page
        })
        .collect();
    let pack = build_pack_of(&src, "budget-pack", articles);
    let library =
        OfflineLibrary::new(dir.0.join("library").to_string_lossy().into_owned()).unwrap();

    let started = Instant::now();
    let installed = library
        .install_pack(pack.to_string_lossy().into_owned(), true)
        .unwrap();
    let install = started.elapsed();
    assert_eq!(installed.articles, ARTICLES);

    let started = Instant::now();
    library.activate(installed.snapshot_id).unwrap();
    let activate = started.elapsed();

    let mut searches = Vec::new();
    let mut opens = Vec::new();
    for round in 0..5 {
        for word in WORDS {
            let started = Instant::now();
            let hits = library.search((*word).to_owned(), 20).unwrap();
            searches.push(started.elapsed());
            assert!(!hits.is_empty(), "{word}");
            let hit = &hits[round % hits.len()];
            let started = Instant::now();
            let page = library.open_page(hit.project.clone(), hit.page_id).unwrap();
            opens.push(started.elapsed());
            assert!(page.unwrap().html.contains("Paragraph 59"));
        }
    }
    let (search, open) = (p95(searches), p95(opens));
    println!(
        "install {install:?}, activate {activate:?}, search p95 {search:?}, open p95 {open:?}"
    );
    assert!(install < INSTALL_BUDGET, "install took {install:?}");
    assert!(activate < ACTIVATE_BUDGET, "activate took {activate:?}");
    assert!(search < SEARCH_P95_BUDGET, "search p95 {search:?}");
    assert!(open < OPEN_P95_BUDGET, "article open p95 {open:?}");
}
