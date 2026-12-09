//! ADR 0010 through the exported library API: the bundled embedding model,
//! background preparation of an article's passage vectors, and hybrid chat
//! previews. Needs `models/all-minilm.gguf` (`python3
//! scripts/fetch_embedding_model.py`; CI does).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wiki_ffi::android::{
    ArticleChat, HostedAiProvider, HostedChatRequest, LibraryError, OfflineLibrary,
};
use wiki_model::{Block, BlockContent, Section};

mod support;
use support::*;

fn model_path() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/all-minilm.gguf");
    assert!(
        path.is_file(),
        "{} is missing: run `python3 scripts/fetch_embedding_model.py`",
        path.display()
    );
    fs::canonicalize(path).unwrap()
}

fn paragraph(ordinal: u32, text: &str) -> Block {
    Block {
        ordinal,
        content: BlockContent::Paragraph(text.into()),
    }
}

/// Tide with three passages; only the lead says "tides".
fn library_with_tide(dir: &Path) -> Arc<OfflineLibrary> {
    let mut tide = article(2, "Tide", "Tides follow the Moon's gravity.");
    tide.sections = vec![
        Section {
            ordinal: 1,
            heading: "Measurement".into(),
            blocks: vec![paragraph(
                0,
                "Gauges record the height of the sea at a harbour.",
            )],
            subsections: vec![],
        },
        Section {
            ordinal: 2,
            heading: "History".into(),
            blocks: vec![paragraph(
                0,
                "Ancient sailors kept tables of high water for each port.",
            )],
            subsections: vec![],
        },
    ];
    let pack = build_pack_of(dir, "tide-pack", vec![tide]);
    let library = library(dir);
    library
        .install_pack(pack.to_string_lossy().into_owned(), true)
        .unwrap();
    library.activate("tide-pack".into()).unwrap();
    library
}

fn prepare(library: &OfflineLibrary, question: &str) -> Arc<ArticleChat> {
    library
        .prepare_hosted_chat(
            HostedChatRequest {
                project: "enwiki".into(),
                page_id: 2,
                question: question.into(),
                provider: HostedAiProvider::Anthropic,
                model: "claude-haiku-5-5".into(),
                thread_id: None,
                selection: None,
                compact_history: false,
            },
            "sk-ant-hybrid-test".into(),
            None,
        )
        .unwrap()
}

fn passage_ids(chat: &ArticleChat) -> Vec<String> {
    chat.passages().into_iter().map(|p| p.block_id).collect()
}

fn listing(root: &Path) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push((path.clone(), fs::metadata(&path).unwrap().len()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn prepared_vectors_turn_on_hybrid_retrieval_for_that_article() {
    let dir = test_dir("hybrid-on");
    let library = library_with_tide(&dir.0);
    let question = "Why do tides happen?";
    // Lexical alone: only the lead says "tides".
    assert_eq!(
        passage_ids(&prepare(&library, question)),
        ["wkb:enwiki:2:7002:b0"]
    );
    // No model yet: nothing to prepare.
    assert!(!library.prepare_article_vectors("enwiki".into(), 2).unwrap());
    library
        .set_embedding_model(model_path().to_string_lossy().into_owned())
        .unwrap();
    // Model loaded but this article not prepared: still lexical, never waits.
    assert_eq!(
        passage_ids(&prepare(&library, question)),
        ["wkb:enwiki:2:7002:b0"]
    );
    assert!(library.prepare_article_vectors("enwiki".into(), 2).unwrap());
    let hybrid = passage_ids(&prepare(&library, question));
    assert_eq!(hybrid[0], "wkb:enwiki:2:7002:b0", "{hybrid:?}");
    assert_eq!(
        hybrid.len(),
        3,
        "passages only the semantic ranking found join: {hybrid:?}"
    );
    // An off-topic question still gets no passages.
    assert!(matches!(
        library.prepare_hosted_chat(
            HostedChatRequest {
                project: "enwiki".into(),
                page_id: 2,
                question: "How do I change a flat bicycle tyre?".into(),
                provider: HostedAiProvider::Anthropic,
                model: "claude-haiku-5-5".into(),
                thread_id: None,
                selection: None,
                compact_history: false,
            },
            "sk-ant-hybrid-test".into(),
            None,
        ),
        Err(wiki_ffi::android::ChatError::NoEvidence)
    ));
}

#[test]
fn preparing_vectors_writes_nothing_to_disk() {
    let dir = test_dir("hybrid-disk");
    let library = library_with_tide(&dir.0);
    library
        .set_embedding_model(model_path().to_string_lossy().into_owned())
        .unwrap();
    let before = listing(&dir.0);
    assert!(library.prepare_article_vectors("enwiki".into(), 2).unwrap());
    prepare(&library, "Why do tides happen?");
    assert_eq!(listing(&dir.0), before);
}

#[test]
fn only_the_bundled_model_is_accepted_and_missing_articles_are_reported() {
    let dir = test_dir("hybrid-model");
    let library = library_with_tide(&dir.0);
    assert!(matches!(
        library.set_embedding_model("models/all-minilm.gguf".into()),
        Err(LibraryError::InvalidInput)
    ));
    let other = dir.0.join("other.gguf");
    fs::write(&other, b"GGUF but not the bundled model").unwrap();
    assert!(matches!(
        library.set_embedding_model(other.to_string_lossy().into_owned()),
        Err(LibraryError::VerificationFailed)
    ));
    library
        .set_embedding_model(model_path().to_string_lossy().into_owned())
        .unwrap();
    assert!(matches!(
        library.prepare_article_vectors("enwiki".into(), 99),
        Err(LibraryError::NotInstalled)
    ));
}
