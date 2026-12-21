//! `verify-stdin` / `inspect-stdin` accept current-format (`FWPACK02`) packs
//! the way the file-path `verify` / `inspect` do (REM-018.1): the same
//! integrity and embedded-signature checks, the same byte budget.

use std::io::Write;
use std::process::{Command, Stdio};

fn invoke(args: &[&str], bytes: &[u8]) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(error) = child.stdin.take().unwrap().write_all(bytes) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe, "{error}");
    }
    child.wait_with_output().unwrap()
}

fn v2_pack_bytes() -> Vec<u8> {
    use wiki_model::{Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION};
    use wiki_pack_builder::v2_pack::{article_pack, PackLabel};
    use wiki_pack_builder::wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};
    let article = Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id: 3,
        },
        revision: Revision {
            revision_id: 30,
            timestamp: "2026-10-10T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: "Force".into(),
        display_title: "Force".into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph("A push or a pull.".into()),
        }],
        sections: vec![],
        references: vec![],
        links: vec![],
        media: vec![],
        rendered_html: "<p>A push or a pull.</p>".into(),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    };
    let origin = Origin::Custom {
        definition_id: "physics".into(),
    };
    let label = PackLabel {
        pack_id: "enwiki-physics-01".into(),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin,
        lineage: "enwiki/physics/01".into(),
        version: 1,
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "a".repeat(64),
        },
        definition_sha256: "b".repeat(64),
        text_spdx: "CC-BY-SA-4.0".into(),
    };
    let built = article_pack(&label, vec![(article, vec![])], vec![]).unwrap();
    built.bytes(None).unwrap()
}

#[test]
fn stdin_verifies_and_inspects_a_v2_pack_within_its_budget() {
    let bytes = v2_pack_bytes();
    let exact = bytes.len().to_string();

    let verified = invoke(&["verify-stdin", &exact], &bytes);
    let out = String::from_utf8_lossy(&verified.stdout);
    assert!(verified.status.success(), "{out} {:?}", verified.stderr);
    assert!(out.contains("Pack integrity verified (format 2)"), "{out}");
    assert!(
        out.contains("custom pack, never shown as official"),
        "{out}"
    );

    let inspected = invoke(&["inspect-stdin", "--json", &exact], &bytes);
    assert!(inspected.status.success(), "{:?}", inspected.stderr);
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout).unwrap();
    assert_eq!(json["format"], 2);
    assert_eq!(json["pack_id"], "enwiki-physics-01");
    assert_eq!(json["trust"], "custom");

    let too_small = invoke(&["verify-stdin", &(bytes.len() - 1).to_string()], &bytes);
    assert!(!too_small.status.success());

    let mut corrupted = bytes.clone();
    *corrupted.last_mut().unwrap() ^= 1;
    let invalid = invoke(&["verify-stdin", &exact], &corrupted);
    assert!(!invalid.status.success());
}
