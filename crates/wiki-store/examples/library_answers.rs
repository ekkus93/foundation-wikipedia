//! REM-021.4: print what a library answers, so two builds (or a library
//! before and after a migration) can be compared with `diff`.
//!
//! ```text
//! cargo run --release -p wiki-store --example library_answers -- <library-root>
//! ```
//!
//! Lines: the installed packs; for every article of every article pack its
//! hash and the pack it is read from; title lookups; image lookups and
//! missing images; searches with their ranks; the saved articles. Opening a
//! library of an older schema migrates it (timed on stderr).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use sha2::{Digest, Sha256};
use wiki_pack_format::signature::OFFICIAL_KEYS;
use wiki_pack_format::v2::manifest::PackKind;
use wiki_store::library::{Library, LibraryError};
use wiki_store::search_index::TermMatch;

/// Every `n`th article title is searched for.
const SEARCH_EVERY: usize = 97;
/// Every `n`th image an article uses is read back.
const IMAGE_EVERY: usize = 11;

fn main() {
    let root = PathBuf::from(std::env::args().nth(1).expect("library root"));
    let started = Instant::now();
    let library = Library::open(&root, OFFICIAL_KEYS).expect("open");
    eprintln!("open: {:.2} s", started.elapsed().as_secs_f64());
    println!("search_health {:?}", library.search_health());
    let packs = library.packs().expect("packs");
    for pack in &packs {
        println!("pack {pack:?}");
    }
    let mut titles = Vec::new();
    let mut image_count = 0usize;
    for pack in packs.iter().filter(|pack| pack.kind == PackKind::Articles) {
        let mut images = Vec::new();
        library
            .visit_articles(&pack.digest, |article| {
                let key = &article.key;
                let hash = Sha256::digest(format!("{article:?}").as_bytes());
                println!(
                    "article {} {hash:x} {:?} {:?}",
                    key.page_id,
                    library.article_pack(&key.project, key.page_id)?,
                    library
                        .lookup_title(&key.project, &article.title)?
                        .map(|found| found.page_id),
                );
                for alias in &article.aliases {
                    let found = library.lookup_title(&key.project, alias)?;
                    println!("alias {alias} {:?}", found.map(|found| found.page_id));
                }
                titles.push(article.title.clone());
                images.extend(
                    article
                        .media
                        .iter()
                        .filter_map(|media| media.sha256.clone()),
                );
                Ok::<_, LibraryError>(())
            })
            .expect("articles");
        println!(
            "missing {} {:?}",
            pack.digest,
            library
                .missing_images(&pack.digest, &images)
                .expect("missing images")
        );
        for sha in images.iter().collect::<BTreeSet<_>>() {
            image_count += 1;
            if image_count % IMAGE_EVERY == 0 {
                let found = library.image(sha).expect("image");
                println!(
                    "image {sha} {:?}",
                    found.map(|(mime, bytes)| (mime, format!("{:x}", Sha256::digest(bytes))))
                );
            }
        }
    }
    for title in titles.iter().step_by(SEARCH_EVERY) {
        let word = title.split_whitespace().next().unwrap_or(title);
        for query in [title.as_str(), word] {
            for terms in [TermMatch::All, TermMatch::Any] {
                let hits = |found: Vec<(wiki_store::search_index::SearchHit, f64)>| {
                    found
                        .into_iter()
                        .map(|(hit, rank)| {
                            (hit.key.page_id, hit.revision_id, hit.title, rank.to_bits())
                        })
                        .collect::<Vec<_>>()
                };
                println!(
                    "search {query:?} {terms:?} {:?}",
                    hits(library.search(query, 20, terms).expect("search"))
                );
                println!(
                    "bounded {query:?} {terms:?} {:?}",
                    hits(library.search_bounded(query, 20, terms).expect("bounded"))
                );
            }
        }
    }
    println!("saved {:?}", library.saved_articles().expect("saved"));
}
