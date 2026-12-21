//! A citation of a paragraph that holds math must find that paragraph in the
//! page. The stored block text writes math as plain text (`(x^5)/(120)`);
//! the page keeps the MathML. Real enwiki Pi, revision 1388340227.

use std::io::Read;

use sha2::{Digest, Sha256};
use wiki_core::evidence::evidence_blocks;
use wiki_model::{Article, ArticleKey, Block, BlockContent, Section};
use wiki_source::online_article::{parse_rendered_revision_with_source, OnlineRevision};
use wiki_source::reader_document::{reader_document_with_citation, CitedPassage, ReaderTheme};
use wiki_source::rendered_article::{assemble_article, extract_rendered_article};

const STORED: &[u8] =
    include_bytes!("../../../fixtures/wikimedia/enwiki/rag003/pi-1388340227.parse.json.zst");
const SIDECAR: &str = include_str!(
    "../../../fixtures/wikimedia/enwiki/rag003/pi-1388340227.parse.json.zst.provenance.json"
);

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn strip_media(blocks: &mut Vec<Block>) {
    blocks.retain(|block| !matches!(block.content, BlockContent::Media { .. }));
}

fn strip_section_media(sections: &mut [Section]) {
    for section in sections {
        strip_media(&mut section.blocks);
        strip_section_media(&mut section.subsections);
    }
}

fn pi() -> Article {
    let sidecar: serde_json::Value = serde_json::from_str(SIDECAR).unwrap();
    let text = |name: &str| sidecar[name].as_str().unwrap().to_owned();
    assert_eq!(hex(STORED), text("sha256"));
    let mut body = Vec::new();
    zstd::stream::read::Decoder::new(STORED)
        .unwrap()
        .take(16 << 20)
        .read_to_end(&mut body)
        .unwrap();
    assert_eq!(hex(&body), text("content_sha256"));
    let revision = OnlineRevision {
        key: ArticleKey {
            project: text("project"),
            page_id: sidecar["page_id"].as_u64().unwrap(),
        },
        title: text("title"),
        namespace: 0,
        revision_id: sidecar["revision_id"].as_u64().unwrap(),
        timestamp: text("timestamp"),
    };
    let body = String::from_utf8(body).unwrap();
    let (rendered, raw) = parse_rendered_revision_with_source(&body, &revision).unwrap();
    let mut extracted = extract_rendered_article(&raw).unwrap();
    // As the article-chat corpus reads it: no image metadata is recorded.
    strip_media(&mut extracted.lead);
    strip_section_media(&mut extracted.sections);
    extracted.images.clear();
    assemble_article(&revision, "en", extracted, rendered.html, Vec::new()).unwrap()
}

/// The page text of the highlighted element, tags removed.
fn highlighted(document: &str) -> String {
    let start = document.find("<div id=\"foundation-cited\"").unwrap();
    let rest = &document[start..];
    let rest = &rest[rest.find('>').unwrap() + 1..];
    let rest = &rest[..rest.find("</p></div>").unwrap()];
    let mut text = String::new();
    let mut in_tag = false;
    for c in rest.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    text
}

/// Paragraphs of the page that hold what the stored text writes differently:
/// MathML (fractions, powers), inline fractions with invisible characters,
/// sub- and superscripts, and reference markers.
const PARAGRAPHS: [(&str, &str); 6] = [
    ("Transcendence", "In addition to being irrational"),
    (
        "History",
        "Surviving approximations of π prior to the 2nd century CE",
    ),
    (
        "Describing physical phenomena",
        "where m_e is the mass of the electron.",
    ),
    (
        "Number theory and Riemann zeta function",
        "Finding a simple solution for this infinite series",
    ),
    (
        "Spigot algorithms",
        "Between 1998 and 2000, the distributed computing project PiHex",
    ),
    (
        "Polygon approximation era",
        "The first recorded algorithm for rigorously calculating",
    ),
];

#[test]
fn a_cited_paragraph_holding_math_is_found_where_the_page_shows_it() {
    let article = pi();
    let blocks = evidence_blocks(&article).unwrap();
    for (heading, start) in PARAGRAPHS {
        let block = blocks
            .iter()
            .find(|b| {
                b.headings.last().map(String::as_str) == Some(heading)
                    && matches!(&b.block.content, BlockContent::Paragraph(t) if t.starts_with(start))
            })
            .unwrap_or_else(|| panic!("{heading}: {start}"));
        let (document, located) =
            reader_document_with_citation(&article, ReaderTheme::Light, &block.id).unwrap();
        assert_eq!(located, CitedPassage::Located, "{heading}: {start}");
        assert_eq!(document.matches("id=\"foundation-cited\"").count(), 1);
        let shown = highlighted(&document);
        assert!(shown.starts_with(&start[..6]), "{heading}: {shown}");
    }
}
