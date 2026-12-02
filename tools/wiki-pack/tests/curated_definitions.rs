//! PACK-005: each curated topic (Mathematics, Physics, Computer Science) is
//! kept as an editable Simple English pack definition, with the page-ID
//! manifest its categories resolve to beside it.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use wiki_pack_builder::curated::INITIAL_TOPICS;
use wiki_pack_builder::pack_build::PackDefinition;

fn definitions() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("definitions")
}

#[test]
fn every_curated_topic_has_an_editable_definition_and_its_page_ids() {
    for topic in INITIAL_TOPICS {
        let path = definitions().join(format!("simplewiki-{}.json", topic.id));
        let definition = PackDefinition::read(&path).unwrap();
        assert_eq!(definition.definition_id, format!("simplewiki-{}", topic.id));
        assert_eq!(definition.project, "simplewiki");
        let categories = definition.categories.as_ref().expect("chosen by category");
        // The Simple English edition starts from the seed's own roots.
        for root in topic.roots {
            assert!(categories.roots.iter().any(|r| r == root), "{root}");
        }
        let manifest = std::fs::read_to_string(
            path.with_file_name(format!("simplewiki-{}.pages.tsv", topic.id)),
        )
        .unwrap();
        let mut ids = Vec::new();
        for line in manifest.lines() {
            let (id, title) = line.split_once('\t').expect("page_id<TAB>title");
            assert!(!title.trim().is_empty() && !title.contains('\t'));
            ids.push(id.parse::<u64>().unwrap());
        }
        assert!(ids.windows(2).all(|w| w[0] < w[1]), "ascending and unique");
        assert!(!ids.is_empty() && ids.len() <= categories.page_limit);
    }
    let files: BTreeSet<_> = std::fs::read_dir(definitions())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(files.contains("simplewiki-science-sample.json"));
}

/// Re-resolve each definition against the real simplewiki 2026-11-01
/// tables and compare with the committed manifest:
/// `FOUNDATION_SIMPLEWIKI_TABLES=<dir> cargo test -- --ignored`.
#[test]
#[ignore = "needs the simplewiki 2026-11-01 category tables: FOUNDATION_SIMPLEWIKI_TABLES=<dir>"]
fn curated_definitions_resolve_to_their_committed_page_ids() {
    let tables = std::env::var("FOUNDATION_SIMPLEWIKI_TABLES").expect("tables directory");
    for topic in INITIAL_TOPICS {
        let path = definitions().join(format!("simplewiki-{}.json", topic.id));
        let out = Command::new(env!("CARGO_BIN_EXE_wiki-pack"))
            .args(["resolve-definition", "--manifest"])
            .arg(&path)
            .arg(&tables)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let committed = std::fs::read_to_string(
            path.with_file_name(format!("simplewiki-{}.pages.tsv", topic.id)),
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            committed,
            "{}",
            topic.id
        );
    }
}
