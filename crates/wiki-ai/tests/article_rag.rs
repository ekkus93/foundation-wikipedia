use std::sync::atomic::{AtomicUsize, Ordering};
use wiki_ai::rag::{answer_article, ArticleQuestion, RagError};
use wiki_ai::{
    CancellationToken, GenerateRequest, LlmProvider, Locality, ModelInfo, OutboundPolicy,
    ProviderCapabilities, ProviderError, StreamEvent,
};
use wiki_model::{
    Article, ArticleKey, Block, BlockContent, Revision, Section, ARTICLE_SCHEMA_VERSION,
};
use wiki_search::{ArticleLexicalIndex, CitationError, GroundedAnswer};

struct FixtureProvider<'a> {
    output: &'a str,
    locality: Locality,
    calls: &'a AtomicUsize,
}

impl LlmProvider for FixtureProvider<'_> {
    fn locality(&self) -> Locality {
        self.locality
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            discover_models: false,
            streaming: true,
            cancellable: true,
        }
    }

    fn list_models(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        Ok(vec![])
    }

    fn test_connection(&self) -> Result<(), ProviderError> {
        Ok(())
    }

    fn stream(
        &self,
        request: &GenerateRequest,
        _: &CancellationToken,
        on_event: &mut dyn FnMut(StreamEvent) -> Result<(), ProviderError>,
    ) -> Result<(), ProviderError> {
        assert!(request.messages[1].content.contains("revision: 12"));
        assert!(request.messages[1].content.contains("\nPassage [1]\n"));
        self.calls.fetch_add(1, Ordering::Relaxed);
        on_event(StreamEvent::TextDelta(self.output.to_string()))?;
        on_event(StreamEvent::Completed {
            input_tokens: Some(20),
            output_tokens: Some(8),
        })
    }
}

fn sample() -> Article {
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id: 9,
        },
        revision: Revision {
            revision_id: 12,
            timestamp: "2026-10-09T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: "Physics".into(),
        display_title: "Physics".into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph("Physics studies matter.".into()),
        }],
        sections: vec![Section {
            ordinal: 1,
            heading: "Gravitation".into(),
            blocks: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph("Gravity bends spacetime.".into()),
            }],
            subsections: vec![],
        }],
        references: vec![],
        links: vec![],
        media: vec![],
        rendered_html: "<article>Physics</article>".into(),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

fn question<'a>() -> ArticleQuestion<'a> {
    ArticleQuestion {
        question: "How does gravity affect spacetime?",
        model: "fixture-model",
        passage_limit: 2,
        context_word_budget: 32,
        selected_evidence: None,
        max_output_tokens: 80,
        outbound_policy: OutboundPolicy::OnDeviceOnly,
        prior_turns: &[],
        semantic_ranking: None,
        summary: None,
        compact_history: false,
    }
}

#[test]
fn exact_retrieved_revision_can_be_cited() {
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "Gravity bends spacetime. [[cite:wkb:enwiki:9:12:1:b0]]",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    let answer = answer_article(
        &sample(),
        &provider,
        &question(),
        &CancellationToken::default(),
    )
    .unwrap();
    match answer {
        GroundedAnswer::Supported { citations, text } => {
            assert_eq!(citations.len(), 1);
            assert_eq!(citations[0].block_id, "wkb:enwiki:9:12:1:b0");
            assert!(text.contains("Gravity bends"));
        }
        GroundedAnswer::InsufficientEvidence => panic!("expected supported result"),
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn a_cited_passage_label_is_checked_as_the_exact_evidence_id() {
    // ADR 0011: the prompt labels passages [1], [2], ...; the answer keeps
    // the exact marker of the labelled passage, and validation is as strict.
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "Gravity bends spacetime [1].",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    let answer = answer_article(
        &sample(),
        &provider,
        &question(),
        &CancellationToken::default(),
    )
    .unwrap();
    let GroundedAnswer::Supported { citations, text } = answer else {
        panic!("expected supported result");
    };
    assert_eq!(citations.len(), 1);
    assert_eq!(citations[0].block_id, "wkb:enwiki:9:12:1:b0");
    assert_eq!(
        text,
        "Gravity bends spacetime [[cite:wkb:enwiki:9:12:1:b0]]."
    );

    // A label no passage had is an unretrieved citation, not dropped.
    let provider = FixtureProvider {
        output: "Gravity bends spacetime [1][5].",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    assert_eq!(
        answer_article(
            &sample(),
            &provider,
            &question(),
            &CancellationToken::default()
        ),
        Err(RagError::Citation(CitationError::UnretrievedCitation(
            "[5]".into()
        )))
    );
}

#[test]
fn invented_and_old_revision_citations_are_rejected() {
    for claim in ["invented", "wkb:enwiki:9:11:1:b0", "wkb:frwiki:9:12:1:b0"] {
        let calls = AtomicUsize::new(0);
        let output = format!("Unsupported [[cite:{claim}]]");
        let provider = FixtureProvider {
            output: &output,
            locality: Locality::OnDevice,
            calls: &calls,
        };
        let error = answer_article(
            &sample(),
            &provider,
            &question(),
            &CancellationToken::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            RagError::Citation(CitationError::UnretrievedCitation(claim.into()))
        );
    }
}

#[test]
fn missing_evidence_blocks_dispatch_and_hosted_fallback() {
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "Result without citations",
        locality: Locality::Cloud,
        calls: &calls,
    };
    let mut absent = question();
    absent.question = "nonexistent quantumflibber";
    assert_eq!(
        answer_article(&sample(), &provider, &absent, &CancellationToken::default()),
        Ok(GroundedAnswer::InsufficientEvidence)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        answer_article(
            &sample(),
            &provider,
            &question(),
            &CancellationToken::default()
        ),
        Err(RagError::Provider(ProviderError::DestinationNotAllowed))
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}

#[test]
fn no_claims_or_unclosed_claims_cannot_be_displayed_as_grounded() {
    for (output, error) in [
        (
            "Factual-looking prose with no supporting references.",
            RagError::Citation(CitationError::UnsupportedAnswer),
        ),
        ("Malformed [[cite:incomplete", RagError::MalformedCitation),
    ] {
        let calls = AtomicUsize::new(0);
        let provider = FixtureProvider {
            output,
            locality: Locality::OnDevice,
            calls: &calls,
        };
        assert_eq!(
            answer_article(
                &sample(),
                &provider,
                &question(),
                &CancellationToken::default()
            ),
            Err(error)
        );
    }
}

#[test]
fn provider_abstention_has_explicit_insufficient_evidence_state() {
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "[NO_EVIDENCE]",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    assert_eq!(
        answer_article(
            &sample(),
            &provider,
            &question(),
            &CancellationToken::default()
        ),
        Ok(GroundedAnswer::InsufficientEvidence)
    );
}

#[test]
fn an_explained_abstention_is_an_abstention_and_its_text_is_not_shown() {
    let calls = AtomicUsize::new(0);
    let abstains = |output| {
        answer_article(
            &sample(),
            &FixtureProvider {
                output,
                locality: Locality::OnDevice,
                calls: &calls,
            },
            &question(),
            &CancellationToken::default(),
        )
    };
    assert_eq!(
        abstains("The passages do not say who proved it.\n\n[NO_EVIDENCE]"),
        Ok(GroundedAnswer::InsufficientEvidence)
    );
    // An abstention that quotes a passage on the way (as the 0.8B model did
    // on a Galaxy A54) is still the model saying the passages do not answer:
    // an abstention, its text not shown, even with a label that matches no
    // passage sent.
    assert_eq!(
        abstains("Gravity bends spacetime [1]. [NO_EVIDENCE]"),
        Ok(GroundedAnswer::InsufficientEvidence)
    );
    assert_eq!(
        abstains("There is insufficient information [3][9].\n\n[NO_EVIDENCE]"),
        Ok(GroundedAnswer::InsufficientEvidence)
    );
}

#[test]
fn validated_text_selection_is_kept_even_without_keyword_overlap() {
    let article = sample();
    let index = ArticleLexicalIndex::build(&article).unwrap();
    let selected = index.search("spacetime", 1).remove(0);
    let mut requested = question();
    requested.question = "Please explain the selected text";
    requested.selected_evidence = Some(&selected);
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "Gravity bends spacetime. [[cite:wkb:enwiki:9:12:1:b0]]",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    assert!(matches!(
        answer_article(
            &article,
            &provider,
            &requested,
            &CancellationToken::default()
        ),
        Ok(GroundedAnswer::Supported { .. })
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn selected_block_must_match_exact_article_revision_and_word_budget() {
    let article = sample();
    let index = ArticleLexicalIndex::build(&article).unwrap();
    let original = index.search("spacetime", 1).remove(0);
    let calls = AtomicUsize::new(0);
    let provider = FixtureProvider {
        output: "Unsupported [[cite:wkb:enwiki:9:12:1:b0]]",
        locality: Locality::OnDevice,
        calls: &calls,
    };
    let mut question = question();
    let mut tampered = original.clone();
    tampered.revision_id += 1;
    question.selected_evidence = Some(&tampered);
    assert_eq!(
        answer_article(
            &article,
            &provider,
            &question,
            &CancellationToken::default()
        ),
        Err(RagError::InvalidSelection)
    );
    question.selected_evidence = Some(&original);
    question.context_word_budget = 1;
    assert_eq!(
        answer_article(
            &article,
            &provider,
            &question,
            &CancellationToken::default()
        ),
        Err(RagError::SelectionTooLarge)
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
}
