//! REM-022.4 measurement: every article title of the given v2 article packs
//! and every internal link target in their rendered HTML.
//!
//! ```text
//! cargo run --release -p wiki-store --example link_census -- <out-dir> <pack.wpack>...
//! ```
//!
//! Writes `titles.tsv` (title key, page ID, aliases) and `links.tsv` (target
//! title key, occurrences, linking articles). Link targets are `./Title` or
//! `/wiki/Title` hrefs, fragment removed, percent-decoded, keyed like the
//! library's title lookup.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

use wiki_model::{wikipedia_title_key, PageRecord};
use wiki_pack_format::v2::container::{read_header, read_objects};
use wiki_pack_format::v2::manifest::ARTICLE_SHARD;
use wiki_store::record_codec::decode_record_at;

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[at + 1]), hex(bytes[at + 2])) {
                out.push((high * 16 + low) as u8);
                at += 3;
                continue;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn link_targets(html: &str, mut found: impl FnMut(String)) {
    let mut rest = html;
    while let Some(at) = rest.find("href=\"") {
        rest = &rest[at + 6..];
        let Some(end) = rest.find('"') else { break };
        let url = &rest[..end];
        rest = &rest[end..];
        let Some(title) = url
            .strip_prefix("./")
            .or_else(|| url.strip_prefix("/wiki/"))
        else {
            continue;
        };
        let title = title.split('#').next().unwrap_or_default();
        let title = title.split('?').next().unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let title = percent_decode(&title.replace("&amp;", "&"));
        found(wikipedia_title_key(&title));
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("output directory"));
    std::fs::create_dir_all(&out).expect("output directory");
    let mut titles = BufWriter::new(File::create(out.join("titles.tsv")).expect("titles"));
    let mut links: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut articles = 0_u64;
    for path in args.map(PathBuf::from) {
        let mut input = BufReader::new(File::open(&path).expect("pack"));
        let header = read_header(&mut input, u64::MAX).expect("header");
        let mut shard = Vec::new();
        read_objects(&mut input, &header, |object, _, reader| {
            if object.path == ARTICLE_SHARD {
                reader.read_to_end(&mut shard)?;
            }
            Ok(())
        })
        .expect("objects");
        let mut at = 0_usize;
        while at < shard.len() {
            let length = u64::from_le_bytes(shard[at..at + 8].try_into().expect("length")) as usize;
            let end = at + 8 + length;
            let decoded = decode_record_at(&shard[at..end], 0).expect("record");
            at = end;
            let PageRecord::Article(article) = decoded.record else {
                continue;
            };
            articles += 1;
            writeln!(
                titles,
                "{}\t{}\t{}",
                wikipedia_title_key(&article.title),
                article.key.page_id,
                article.aliases.len()
            )
            .expect("write");
            let mut own: BTreeMap<String, u64> = BTreeMap::new();
            link_targets(&article.rendered_html, |target| {
                *own.entry(target).or_default() += 1;
            });
            for (target, count) in own {
                let entry = links.entry(target).or_default();
                entry.0 += count;
                entry.1 += 1;
            }
        }
        eprintln!("{}: {articles} articles so far", path.display());
    }
    let mut file = BufWriter::new(File::create(out.join("links.tsv")).expect("links"));
    for (target, (occurrences, from)) in links {
        writeln!(file, "{target}\t{occurrences}\t{from}").expect("write");
    }
}
