use std::path::PathBuf;

use wiki_model::{Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION};
use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};
use wiki_pack_format::signature::TrustedKey;
use wiki_store::library::Library;

use super::{article_pack, image_volume, ArticleNames, PackLabel, TitleTable};

const SECRET: [u8; 32] = [7; 32];

fn keyring() -> Vec<TrustedKey> {
    vec![TrustedKey {
        publisher: "test-publisher",
        public_key: wiki_pack_format::signature::public_key(&SECRET),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }]
}

static NEXT_TEMP_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // The counter keeps two tests of one process apart when their clock
    // readings are equal, as they can be where the clock is coarse.
    let dir = std::env::temp_dir().join(format!(
        "wiki-v2-pack-{name}-{}-{stamp}-{}",
        std::process::id(),
        NEXT_TEMP_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn label(lineage: &str, origin: Origin) -> PackLabel {
    PackLabel {
        pack_id: lineage.replace('/', "-"),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin,
        lineage: lineage.into(),
        version: 1,
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "a".repeat(64),
        },
        definition_sha256: "b".repeat(64),
        text_spdx: "CC-BY-SA-4.0".into(),
    }
}

fn custom() -> Origin {
    Origin::Custom {
        definition_id: "science".into(),
    }
}

fn article(page_id: u64, title: &str, text: &str) -> Article {
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id,
        },
        revision: Revision {
            revision_id: 1000 + page_id,
            timestamp: "2026-10-10T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: title.into(),
        display_title: title.into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph(text.into()),
        }],
        sections: vec![],
        references: vec![],
        links: vec![],
        media: vec![],
        rendered_html: format!("<p>{text}</p>"),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

fn png(seed: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10".to_vec();
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, seed]);
    bytes
}

#[test]
fn built_packs_install_and_read_back() {
    let pack = article_pack(
        &label("enwiki/biology/01", custom()),
        vec![
            (
                article(12, "Cell", "The cell is the unit of life."),
                vec!["Cells".into()],
            ),
            (article(7, "Mitosis", "Mitosis divides a cell."), vec![]),
        ],
        vec!["enwiki/images/biology/01".into()],
    )
    .unwrap();
    let image = png(1);
    let volume = image_volume(
        &label("enwiki/images/biology/01", custom()),
        vec![
            ("image/png".into(), image.clone()),
            ("image/png".into(), image.clone()),
        ],
    )
    .unwrap();
    assert_eq!(volume.manifest.counts.images, 1);

    let root = temp_dir("install");
    let library = Library::open(&root, &keyring()).unwrap();
    for built in [&pack, &volume] {
        let bytes = built.bytes(None).unwrap();
        let installed = library
            .install(&bytes[..], bytes.len() as u64, |_| true)
            .unwrap();
        assert_eq!(installed.digest, built.digest());
    }
    assert_eq!(
        library.article("enwiki", 7).unwrap().unwrap().title,
        "Mitosis"
    );
    assert_eq!(
        library
            .lookup_title("enwiki", "cells")
            .unwrap()
            .unwrap()
            .page_id,
        12
    );
    let sha = format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(&image));
    assert_eq!(library.image(&sha).unwrap().unwrap().1, image);
    // Best effort: Windows keeps the open library's files.
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_signed_pack_installs_as_official() {
    let pack = article_pack(
        &label(
            "enwiki/physics/01",
            Origin::Official {
                publisher: "test-publisher".into(),
            },
        ),
        vec![(article(3, "Force", "A push or a pull."), vec![])],
        vec![],
    )
    .unwrap();
    let bytes = pack.bytes(Some(&SECRET)).unwrap();
    let root = temp_dir("signed");
    let library = Library::open(&root, &keyring()).unwrap();
    let installed = library
        .install(&bytes[..], bytes.len() as u64, |_| true)
        .unwrap();
    assert_eq!(installed.publisher.as_deref(), Some("test-publisher"));
    // Best effort: Windows keeps the open library's files.
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn own_titles_win_then_aliases_then_redirects() {
    let mut table = TitleTable::default();
    let aliases = vec!["Shared".to_string()];
    table.add(ArticleNames {
        page_id: 9,
        title: "Nine",
        aliases: &[],
        redirects: &["Shared".into(), "Two".into()],
    });
    table.add(ArticleNames {
        page_id: 2,
        title: "Two",
        aliases: &aliases,
        redirects: &[],
    });
    let entries: Vec<_> = table
        .finish()
        .into_iter()
        .map(|entry| (entry.normalized, entry.page_id))
        .collect();
    assert_eq!(
        entries,
        vec![("Nine".into(), 9), ("Shared".into(), 2), ("Two".into(), 2)]
    );
}

#[test]
fn an_empty_or_repeated_pack_is_refused() {
    let label = label("enwiki/biology/01", custom());
    assert!(article_pack(&label, vec![], vec![]).is_err());
    assert!(article_pack(
        &label,
        vec![
            (article(1, "A", "a"), vec![]),
            (article(1, "B", "b"), vec![]),
        ],
        vec![],
    )
    .is_err());
    assert!(image_volume(&label, vec![]).is_err());
}
