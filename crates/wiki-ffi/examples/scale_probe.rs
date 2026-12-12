//! ARCH-001 / ADR 0012 scale test: a library of 100,000 synthetic images and
//! 500 article packs. Lookups, listing and start time must not grow with
//! pack count beyond index depth.
//!
//! `cargo run --release -p wiki-ffi --example scale_probe -- <empty-dir> [packs] [articles-per-pack] [images]`
//!
//! Defaults: 500 packs of 100 articles, 100,000 images in 50 volumes. Each
//! article shows two images. The image volumes are installed first; article
//! packs are then built and installed one by one, and at 10, 50, 100, 250
//! and 500 packs the library is closed, reopened and timed. Prints one JSON
//! object per checkpoint. Nothing is downloaded; `<empty-dir>` holds the
//! source packs and the library, and may be deleted afterwards.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use wiki_model::{
    Article, ArticleKey, Block, BlockContent, MediaAsset, Revision, ARTICLE_SCHEMA_VERSION,
};
use wiki_pack_builder::v2_pack::{article_pack, image_volume, PackLabel};
use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};
use wiki_store::library::Library;
use wiki_store::search_index::TermMatch;

const VOLUMES: u64 = 50;
const SAMPLES: usize = 200;
const SEARCHES: usize = 50;
const MAX_BYTES: u64 = 1 << 34;

/// A small deterministic generator, so every run builds the same library.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn label(pack_id: &str, lineage: String) -> PackLabel {
    PackLabel {
        pack_id: pack_id.into(),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin: Origin::Custom {
            definition_id: "scale".into(),
        },
        lineage,
        version: 1,
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "0".repeat(64),
        },
        definition_sha256: "0".repeat(64),
        text_spdx: "CC-BY-SA-4.0".into(),
    }
}

/// Image `n`: a PNG header (signature and IHDR, its size distinct per
/// image) padded with distinct bytes to 300 bytes.
fn image(n: u64) -> Vec<u8> {
    let width = 1 + (n % 4_000) as u32;
    let height = 1 + (n / 4_000) as u32;
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
    bytes.extend_from_slice(&n.to_le_bytes());
    bytes.resize(300, (n % 251) as u8);
    bytes
}

fn image_sha(n: u64) -> String {
    format!("{:x}", Sha256::digest(image(n)))
}

fn word(n: u64) -> String {
    format!("w{n:04}")
}

fn title(pack: u64, index: u64) -> String {
    format!("Synthetic {pack} {index}")
}

fn page_id(pack: u64, index: u64) -> u64 {
    pack * 100_000 + index + 1
}

fn media(n: u64) -> MediaAsset {
    MediaAsset {
        source_url: format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/Image_{n}.png"),
        mime_type: "image/png".into(),
        sha256: Some(image_sha(n)),
        license: "CC0".into(),
        creator: "Synthetic test image".into(),
        attribution: "Synthetic test image, CC0".into(),
        is_av_preview: false,
        derivation: None,
    }
}

fn article(pack: u64, index: u64, images: u64, rng: &mut Lcg) -> Article {
    let words: Vec<String> = (0..60).map(|_| word(rng.below(5_000))).collect();
    let text = words.join(" ");
    let title = title(pack, index);
    let shown = [rng.below(images), rng.below(images)];
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id: page_id(pack, index),
        },
        revision: Revision {
            revision_id: 1_000_000 + page_id(pack, index),
            timestamp: "2026-11-01T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: title.clone(),
        display_title: title.clone(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph(text.clone()),
        }],
        sections: vec![],
        references: vec![],
        links: vec![],
        media: shown.iter().map(|n| media(*n)).collect(),
        rendered_html: format!("<article><h1>{title}</h1><p>{text}</p></article>"),
        is_disambiguation: false,
    }
}

fn volume_lineage(volume: u64) -> String {
    format!("enwiki/images/scale/{volume:02}")
}

fn write(path: &Path, bytes: Vec<u8>) -> PathBuf {
    fs::write(path, bytes).unwrap();
    path.to_owned()
}

/// Median and 95th percentile in microseconds.
fn spread(mut times: Vec<Duration>) -> (u128, u128) {
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize].as_micros();
    (at(0.5), at(0.95))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = PathBuf::from(
        args.get(1)
            .expect("usage: scale_probe <empty-dir> [packs] [articles] [images]"),
    );
    let packs: u64 = args.get(2).map_or(500, |a| a.parse().unwrap());
    let per_pack: u64 = args.get(3).map_or(100, |a| a.parse().unwrap());
    let images: u64 = args.get(4).map_or(100_000, |a| a.parse().unwrap());
    let checkpoints: Vec<u64> = [10, 50, 100, 250, 500, 1000]
        .into_iter()
        .filter(|c| *c <= packs)
        .collect();
    let source = root.join("source");
    let library_dir = root.join("library");
    fs::create_dir_all(&source).unwrap();
    let approve = |_: &_| true;

    let mut library = Library::open(&library_dir, &[]).unwrap();
    let started = Instant::now();
    let per_volume = images.div_ceil(VOLUMES);
    for volume in 0..VOLUMES {
        let first = volume * per_volume;
        let last = (first + per_volume).min(images);
        let contents = (first..last)
            .map(|n| ("image/png".to_owned(), image(n)))
            .collect();
        let built = image_volume(
            &label(&format!("scale-images-{volume:02}"), volume_lineage(volume)),
            contents,
        )
        .unwrap();
        let path = write(
            &source.join(format!("images-{volume:02}.wpack")),
            built.bytes(None).unwrap(),
        );
        library.install_file(&path, MAX_BYTES, approve).unwrap();
    }
    eprintln!(
        "{VOLUMES} image volumes ({images} images) installed in {:.1} s",
        started.elapsed().as_secs_f64()
    );

    let mut rng = Lcg(12_345);
    let mut install_times = Vec::new();
    for pack in 0..packs {
        let articles = (0..per_pack)
            .map(|index| (article(pack, index, images, &mut rng), vec![]))
            .collect();
        let volumes = (0..VOLUMES).map(volume_lineage).collect();
        let pack_id = format!("scale-{pack:03}");
        let built = article_pack(
            &label(&pack_id, format!("enwiki/scale/{pack:03}")),
            articles,
            volumes,
        )
        .unwrap();
        let path = write(
            &source.join(format!("{pack_id}.wpack")),
            built.bytes(None).unwrap(),
        );
        let installing = Instant::now();
        library.install_file(&path, MAX_BYTES, approve).unwrap();
        install_times.push(installing.elapsed());

        let count = pack + 1;
        if !checkpoints.contains(&count) {
            continue;
        }
        // Start: close, then reopen as the app does at launch.
        drop(library);
        let opening = Instant::now();
        library = Library::open(&library_dir, &[]).unwrap();
        let open = opening.elapsed();

        let listing = Instant::now();
        let listed = library.packs().unwrap();
        let list = listing.elapsed();
        assert_eq!(listed.len() as u64, count + VOLUMES);

        let mut probe = Lcg(count);
        let mut titles = Vec::new();
        let mut opens = Vec::new();
        let mut reads = Vec::new();
        for _ in 0..SAMPLES {
            let (p, i) = (probe.below(count), probe.below(per_pack));
            let t = Instant::now();
            let key = library
                .lookup_title("enwiki", &title(p, i))
                .unwrap()
                .expect("title found");
            titles.push(t.elapsed());
            let t = Instant::now();
            let page = library.article("enwiki", key.page_id).unwrap().unwrap();
            opens.push(t.elapsed());
            let sha = page.media[0].sha256.clone().unwrap();
            let t = Instant::now();
            let (mime, bytes) = library.image(&sha).unwrap().expect("image found");
            reads.push(t.elapsed());
            assert_eq!((mime.as_str(), bytes.len()), ("image/png", 300));
        }
        let mut searches = Vec::new();
        let mut hits = 0;
        for _ in 0..SEARCHES {
            let query = format!("{} {}", word(probe.below(5_000)), word(probe.below(5_000)));
            let t = Instant::now();
            let found = library.search(&query, 20, TermMatch::All).unwrap();
            let found = if found.is_empty() {
                library.search(&query, 20, TermMatch::Any).unwrap()
            } else {
                found
            };
            searches.push(t.elapsed());
            hits += found.len();
        }
        let recent = &install_times[install_times.len().saturating_sub(10)..];
        let install = recent.iter().sum::<Duration>() / recent.len() as u32;
        let bytes: u64 = fs::read_dir(library_dir.join("library.sqlite").parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("library.sqlite")
            })
            .map(|e| e.metadata().unwrap().len())
            .sum();
        let (t50, t95) = spread(titles);
        let (o50, o95) = spread(opens);
        let (r50, r95) = spread(reads);
        let (s50, s95) = spread(searches);
        println!(
            "{{\"packs\":{count},\"articles\":{},\"images\":{images},\
             \"open_ms\":{},\"list_ms\":{},\"install_ms_recent\":{},\
             \"title_us\":[{t50},{t95}],\"article_us\":[{o50},{o95}],\
             \"image_us\":[{r50},{r95}],\"search_us\":[{s50},{s95}],\
             \"search_hits\":{hits},\"index_bytes\":{bytes}}}",
            count * per_pack,
            open.as_millis(),
            list.as_millis(),
            install.as_millis(),
        );
    }
}
