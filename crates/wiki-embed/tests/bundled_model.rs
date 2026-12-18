//! ADR 0010 with the real bundled model. Needs `models/all-minilm.gguf`:
//! run `python3 scripts/fetch_embedding_model.py` first (CI does).

use std::path::PathBuf;
use std::sync::OnceLock;

use wiki_embed::{ArticleVectors, EmbedError, Embedder, DIMENSIONS};
use wiki_model::{
    Article, ArticleKey, Block, BlockContent, Revision, Section, ARTICLE_SCHEMA_VERSION,
};
use wiki_search::ArticleLexicalIndex;

fn model_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/all-minilm.gguf")
}

fn embedder() -> &'static Embedder {
    static EMBEDDER: OnceLock<Embedder> = OnceLock::new();
    EMBEDDER.get_or_init(|| {
        let path = model_path();
        assert!(
            path.is_file(),
            "{} is missing: run `python3 scripts/fetch_embedding_model.py`",
            path.display()
        );
        Embedder::load(&path).unwrap()
    })
}

fn paragraph(ordinal: u32, text: &str) -> Block {
    Block {
        ordinal,
        content: BlockContent::Paragraph(text.into()),
    }
}

fn article(revision_id: u64, tide_text: &str) -> Article {
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id: 2,
        },
        revision: Revision {
            revision_id,
            timestamp: "2026-11-01T00:00:00Z".into(),
            content_sha256: "c".repeat(64),
        },
        title: "Tide".into(),
        display_title: "Tide".into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![paragraph(0, tide_text)],
        sections: vec![
            Section {
                ordinal: 1,
                heading: "Measurement".into(),
                blocks: vec![paragraph(
                    0,
                    "Tide gauges record the height of the sea at a harbour.",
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
        ],
        references: vec![],
        links: vec![],
        media: vec![],
        rendered_html: "<p>Tide</p>".into(),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

#[test]
fn the_bundled_model_gives_llama_cpp_reference_vectors() {
    // Reference: llama.cpp's own llama-embedding tool, same model file.
    let vector = &embedder()
        .embed(&["Tides follow the Moon's gravity."])
        .unwrap()[0];
    assert_eq!(vector.len(), DIMENSIONS);
    let expected = [0.00308, 0.01937, 0.0854, -0.01257, -0.05498, -0.00039];
    for (got, want) in vector.iter().zip(expected) {
        assert!((got - want).abs() < 2e-4, "{got} vs {want}");
    }
    let norm: f32 = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
    assert!((norm - 1.0).abs() < 1e-4);
}

#[test]
fn packed_and_single_embedding_agree() {
    let texts = [
        "first passage about tides",
        "a second, longer passage about harbours and sailors",
        "third",
    ];
    let together = embedder().embed(&texts).unwrap();
    for (text, packed) in texts.iter().zip(&together) {
        let alone = &embedder().embed(&[text]).unwrap()[0];
        let cosine = wiki_embed::similarity(alone, packed);
        assert!(cosine > 0.9999, "{text}: {cosine}");
    }
}

#[test]
fn a_paraphrased_question_ranks_the_passage_it_means_first() {
    let index =
        ArticleLexicalIndex::build(&article(7, "Tides follow the Moon's gravity.")).unwrap();
    let vectors = ArticleVectors::build(embedder(), &index).unwrap();
    // No word of the question is in the measurement passage except "sea".
    let question = &embedder()
        .embed(&["How do people find out how high the sea is?"])
        .unwrap()[0];
    assert_eq!(vectors.ranking(question)[0], "wkb:enwiki:2:7:1:b0");
}

#[test]
fn cached_vectors_are_accepted_only_for_the_same_passages() {
    let index =
        ArticleLexicalIndex::build(&article(7, "Tides follow the Moon's gravity.")).unwrap();
    let vectors = ArticleVectors::build(embedder(), &index).unwrap();
    let bytes = vectors.encode();
    assert_eq!(ArticleVectors::decode(&bytes, &index).unwrap(), vectors);
    // Another revision, or the same revision with other text: rebuilt, not reused.
    let other_revision =
        ArticleLexicalIndex::build(&article(8, "Tides follow the Moon's gravity.")).unwrap();
    let other_text = ArticleLexicalIndex::build(&article(7, "Tides follow the Sun.")).unwrap();
    for other in [&other_revision, &other_text] {
        assert!(matches!(
            ArticleVectors::decode(&bytes, other),
            Err(EmbedError::Cache(_))
        ));
    }
    // Any damaged byte is refused.
    for position in [0, 20, bytes.len() / 2, bytes.len() - 1] {
        let mut damaged = bytes.clone();
        damaged[position] ^= 1;
        assert!(
            ArticleVectors::decode(&damaged, &index).is_err(),
            "byte {position}"
        );
    }
}

#[test]
fn only_the_bundled_model_file_loads() {
    let dir = std::env::temp_dir().join(format!("wiki-embed-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("other.gguf");
    std::fs::write(&other, b"GGUF not the bundled model").unwrap();
    assert!(matches!(Embedder::load(&other), Err(EmbedError::Model(_))));
    assert!(matches!(
        Embedder::load(&dir.join("missing.gguf")),
        Err(EmbedError::Model(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}
