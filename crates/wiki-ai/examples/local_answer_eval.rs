//! LOCAL-001/LOCAL-003 and RAG-003: put the RAG-003 questions to a local
//! model server through the apps' own article-chat pipeline
//! (`SelectedLocalModel::answer_article`, the apps' passage limit and word
//! budget, citation validation) and record what came back.
//!
//! Usage:
//! cargo run -p wiki-ai --example local_answer_eval --locked -- \
//!   --corpus fixtures/wikimedia/enwiki/rag003 \
//!   --suite fixtures/rag003/article_chat_suite_v1.json \
//!   --endpoint http://127.0.0.1:11434 --protocol ollama --model qwen3.5:0.8b \
//!   --output answers.json [--embedding-model models/all-minilm.gguf] [--limit N]
//!
//! or, for the apps' on-device runtime (LOCAL-002/003) instead of a server:
//!   --on-device-model Qwen3.5-0.8B-Q4_0.gguf (a catalog model; no --endpoint)
//!
//! or, to ask one question about one article of an app library (as the
//! apps read it: official keys, ready packs only), instead of --corpus and
//! --suite; close the app first, as a library has one user at a time:
//!   --library <library dir> --article <title> --question <text> [--project enwiki]
//!
//! It records outcomes (a cited answer, an abstention, or an answer the
//! pipeline rejected) and whether a cited passage is one labelled relevant.
//! It does NOT judge whether an answer is correct or supported: that is the
//! owner's RAG-003 review. Outputs are model text; keep them out of git.

use std::{collections::BTreeMap, env, fs, path::Path, process, time::Instant};

use serde_json::{json, Value};
use wiki_ai::local_selection::{discover_local_models, LocalProtocol};
use wiki_ai::rag::{ArticleQuestion, APP_CONTEXT_WORDS, APP_PASSAGE_LIMIT};
use wiki_ai::{CancellationToken, OutboundPolicy};
use wiki_search::{ArticleLexicalIndex, GroundedAnswer};

mod rag003_corpus;
use rag003_corpus::*;

/// Where questions go: a model server, or the apps' on-device runtime.
enum Answerer {
    Server(wiki_ai::local_selection::SelectedLocalModel),
    OnDevice(wiki_local_model::runtime::OnDeviceModel),
}

impl Answerer {
    fn answer(
        &self,
        article: &wiki_model::Article,
        question: &ArticleQuestion<'_>,
    ) -> Result<GroundedAnswer, String> {
        let cancel = CancellationToken::default();
        match self {
            Self::Server(selected) => selected
                .answer_article(article, question, true, &cancel)
                .map_err(|e| format!("{e:?}")),
            Self::OnDevice(model) => {
                let recording = Recording {
                    inner: model,
                    text: std::sync::Mutex::default(),
                };
                wiki_ai::rag::answer_article(article, &recording, question, &cancel).map_err(|e| {
                    // What the model wrote, so a refusal can be explained.
                    format!("{e:?} | model wrote: {:?}", recording.text.lock().unwrap())
                })
            }
        }
    }
}

/// Passes a request to the on-device model and keeps what it wrote.
struct Recording<'a> {
    inner: &'a wiki_local_model::runtime::OnDeviceModel,
    text: std::sync::Mutex<String>,
}

impl wiki_ai::LlmProvider for Recording<'_> {
    fn locality(&self) -> wiki_ai::Locality {
        self.inner.locality()
    }
    fn capabilities(&self) -> wiki_ai::ProviderCapabilities {
        self.inner.capabilities()
    }
    fn list_models(&self) -> Result<Vec<wiki_ai::ModelInfo>, wiki_ai::ProviderError> {
        self.inner.list_models()
    }
    fn test_connection(&self) -> Result<(), wiki_ai::ProviderError> {
        self.inner.test_connection()
    }
    fn stream(
        &self,
        request: &wiki_ai::GenerateRequest,
        cancellation: &CancellationToken,
        on_event: &mut dyn FnMut(wiki_ai::StreamEvent) -> Result<(), wiki_ai::ProviderError>,
    ) -> Result<(), wiki_ai::ProviderError> {
        self.text.lock().unwrap().clear();
        self.inner.stream(request, cancellation, &mut |event| {
            if let wiki_ai::StreamEvent::TextDelta(delta) = &event {
                self.text.lock().unwrap().push_str(delta);
            }
            on_event(event)
        })
    }
}

/// The catalog model a file is, by its SHA-256.
fn on_device_spec(path: &Path) -> Result<&'static wiki_local_model::catalog::ModelSpec, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let digest = hex(&bytes);
    wiki_local_model::catalog::MODELS
        .iter()
        .find(|spec| spec.sha256 == digest)
        .ok_or_else(|| format!("{} is not a catalog model", path.display()))
}

/// What one question got back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    /// The retriever found nothing, so the apps would not ask the model.
    NoPassages,
    Supported {
        text: String,
        cited: Vec<String>,
    },
    Abstained,
    Rejected(String),
}

impl Outcome {
    fn label(&self) -> &'static str {
        match self {
            Self::NoPassages => "no_passages",
            Self::Supported { .. } => "supported",
            Self::Abstained => "abstained",
            Self::Rejected(_) => "rejected",
        }
    }
}

/// Counts per outcome and how often a cited passage was a labelled one.
fn summarize(rows: &[(Case, Vec<String>, Outcome)]) -> Value {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut answered_relevant, mut answered) = (0, 0);
    for (case, relevant, outcome) in rows {
        *counts.entry(outcome.label()).or_default() += 1;
        if let Outcome::Supported { cited, .. } = outcome {
            if case.kind != "off_topic" {
                answered += 1;
                answered_relevant += usize::from(cited.iter().any(|id| relevant.contains(id)));
            }
        }
    }
    json!({
        "questions": rows.len(),
        "outcomes": counts,
        "answers_citing_a_labelled_passage": answered_relevant,
        "answers": answered,
    })
}

/// Articles by title.
type Corpus = BTreeMap<String, wiki_model::Article>;

/// One question about one article of an app library, read through
/// `Library` with the official keys exactly as the apps read it.
fn library_case(
    root: &Path,
    project: &str,
    title: &str,
    question: &str,
) -> Result<(Corpus, String, Vec<Case>), String> {
    let library =
        wiki_store::library::Library::open(root, wiki_pack_format::signature::OFFICIAL_KEYS)
            .map_err(|e| format!("{e}"))?;
    let key = library
        .lookup_title(project, title)
        .map_err(|e| format!("{e}"))?
        .ok_or(format!("{title} is not in the library"))?;
    let article = library
        .article(&key.project, key.page_id)
        .map_err(|e| format!("{e}"))?
        .ok_or(format!("{title} is not readable in the library"))?;
    let case = Case {
        id: "library-1".into(),
        kind: "library".into(),
        article: title.into(),
        question: question.into(),
        selection: None,
        relevant: Vec::new(),
    };
    Ok((
        BTreeMap::from([(title.to_owned(), article)]),
        "library".into(),
        vec![case],
    ))
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn run(args: &[String]) -> Result<(), String> {
    let need = |name: &str| flag(args, name).ok_or(format!("missing {name}"));
    let (corpus, suite_id, mut cases) = match flag(args, "--library") {
        Some(root) => library_case(
            Path::new(&root),
            &flag(args, "--project").unwrap_or_else(|| "enwiki".into()),
            &need("--article")?,
            &need("--question")?,
        )?,
        None => {
            let corpus = load_corpus(Path::new(&need("--corpus")?))?;
            let (suite_id, cases) =
                parse_suite(&fs::read_to_string(need("--suite")?).map_err(|e| e.to_string())?)?;
            (corpus, suite_id, cases)
        }
    };
    if let Some(limit) = flag(args, "--limit") {
        cases.truncate(limit.parse().map_err(|_| "invalid --limit")?);
    }
    let (answerer, endpoint, model) = match flag(args, "--on-device-model") {
        Some(path) => {
            let spec = on_device_spec(Path::new(&path))?;
            let loaded = wiki_local_model::runtime::OnDeviceModel::open(
                Path::new(&path),
                spec.id,
                wiki_local_model::runtime::RuntimeSettings::for_spec(spec),
            )
            .map_err(|e| e.to_string())?;
            (
                Answerer::OnDevice(loaded),
                "on-device".to_owned(),
                spec.id.to_owned(),
            )
        }
        None => {
            let protocol = match need("--protocol")?.as_str() {
                "ollama" => LocalProtocol::Ollama,
                "openai" => LocalProtocol::OpenAiCompatible,
                other => return Err(format!("unknown protocol {other}")),
            };
            let endpoint = need("--endpoint")?;
            let model = need("--model")?;
            let selected = discover_local_models(protocol, &endpoint)
                .map_err(|e| format!("discovery: {e:?}"))?
                .select(&model)
                .map_err(|e| format!("model: {e:?}"))?;
            (Answerer::Server(selected), endpoint, model)
        }
    };
    let embedder = match flag(args, "--embedding-model") {
        Some(path) => {
            Some(wiki_embed::Embedder::load(Path::new(&path)).map_err(|e| e.to_string())?)
        }
        None => None,
    };
    let mut vectors = BTreeMap::new();
    let mut rows = Vec::new();
    let mut report_rows = Vec::new();
    for case in &cases {
        let article = &corpus[&case.article];
        let index = ArticleLexicalIndex::build(article).map_err(|e| format!("{e:?}"))?;
        let relevant: Vec<String> = case
            .relevant
            .iter()
            .filter_map(|label| index.evidence_containing(label).map(|hit| hit.block_id))
            .collect();
        let selected_hit = case
            .selection
            .as_deref()
            .and_then(|t| index.evidence_containing(t));
        let ranking = match &embedder {
            Some(embedder) => {
                if !vectors.contains_key(&case.article) {
                    let built = wiki_embed::ArticleVectors::build(embedder, &index)
                        .map_err(|e| e.to_string())?;
                    vectors.insert(case.article.clone(), built);
                }
                let query = embedder
                    .embed(&[case.question.as_str()])
                    .map_err(|e| e.to_string())?;
                Some(vectors[&case.article].ranking(&query[0]))
            }
            None => None,
        };
        let question = ArticleQuestion {
            question: &case.question,
            model: &model,
            passage_limit: APP_PASSAGE_LIMIT,
            context_word_budget: APP_CONTEXT_WORDS,
            selected_evidence: selected_hit.as_ref(),
            max_output_tokens: 1024,
            outbound_policy: match answerer {
                Answerer::OnDevice(_) => OutboundPolicy::OnDeviceOnly,
                Answerer::Server(_) => OutboundPolicy::AllowLocalEndpoints,
            },
            prior_turns: &[],
            semantic_ranking: ranking.as_deref(),
            summary: None,
            compact_history: false,
        };
        let started = Instant::now();
        let outcome = match wiki_ai::rag::prepare_article_context(article, &question) {
            Ok(None) => Outcome::NoPassages,
            Err(error) => Outcome::Rejected(format!("{error:?}")),
            Ok(Some(_)) => match answerer.answer(article, &question) {
                // The apps then place each citation in the article for
                // display; an answer they cannot place is not shown.
                Ok(supported @ GroundedAnswer::Supported { .. }) => {
                    let placed = wiki_ai::rag::answer_navigation_parts(article, &supported);
                    let GroundedAnswer::Supported { text, citations } = supported else {
                        unreachable!()
                    };
                    match placed {
                        Ok(_) => Outcome::Supported {
                            text,
                            cited: citations.into_iter().map(|hit| hit.block_id).collect(),
                        },
                        Err(error) => {
                            Outcome::Rejected(format!("display: {error:?} | model wrote: {text:?}"))
                        }
                    }
                }
                Ok(GroundedAnswer::InsufficientEvidence) => Outcome::Abstained,
                Err(error) => Outcome::Rejected(error),
            },
        };
        let seconds = started.elapsed().as_secs_f64();
        eprintln!("{} {} {:.1}s", case.id, outcome.label(), seconds);
        report_rows.push(json!({
            "id": case.id, "kind": case.kind, "article": case.article,
            "question": case.question, "outcome": outcome.label(),
            "answer": match &outcome { Outcome::Supported { text, .. } => json!(text), _ => Value::Null },
            "cited": match &outcome { Outcome::Supported { cited, .. } => json!(cited), _ => json!([]) },
            "relevant": relevant,
            "rejected_because": match &outcome { Outcome::Rejected(why) => json!(why), _ => Value::Null },
            "seconds": (seconds * 10.0).round() / 10.0,
        }));
        rows.push((case.clone(), relevant, outcome));
    }
    let report = json!({
        "suite_id": suite_id,
        "endpoint": endpoint,
        "model": model,
        "retrieval": if embedder.is_some() { "hybrid" } else { "lexical" },
        "summary": summarize(&rows),
        "cases": report_rows,
    });
    println!("{}", report["summary"]);
    fs::write(
        need("--output")?,
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n",
    )
    .map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Err(error) = run(&args) {
        eprintln!("error: {error}");
        process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(id: &str, kind: &str) -> Case {
        Case {
            id: id.into(),
            kind: kind.into(),
            article: "Tide".into(),
            question: "q".into(),
            selection: None,
            relevant: vec![],
        }
    }

    #[test]
    fn the_summary_counts_outcomes_and_answers_citing_a_labelled_passage() {
        let rows = vec![
            (
                case("a", "factual"),
                vec!["b1".into()],
                Outcome::Supported {
                    text: "t".into(),
                    cited: vec!["b1".into()],
                },
            ),
            (
                case("b", "factual"),
                vec!["b2".into()],
                Outcome::Supported {
                    text: "t".into(),
                    cited: vec!["b9".into()],
                },
            ),
            (case("c", "factual"), vec![], Outcome::Abstained),
            (case("d", "off_topic"), vec![], Outcome::NoPassages),
            (
                case("e", "factual"),
                vec![],
                Outcome::Rejected("MalformedCitation".into()),
            ),
        ];
        let summary = summarize(&rows);
        assert_eq!(summary["answers"], 2);
        assert_eq!(summary["answers_citing_a_labelled_passage"], 1);
        assert_eq!(summary["outcomes"]["supported"], 2);
        assert_eq!(summary["outcomes"]["rejected"], 1);
        assert_eq!(summary["outcomes"]["no_passages"], 1);
    }
}
