//! RAG-003: article-chat retrieval evaluation on real Wikipedia revisions.
//!
//! Each question is put to the evidence step the apps use for "Ask about
//! this article" (`prepare_article_context` with `APP_PASSAGE_LIMIT` and
//! `APP_CONTEXT_WORDS`; a selection is resolved with `evidence_containing`
//! as the apps do). The suite names, for each question, text that only its
//! relevant passages contain; off-topic questions must get no passages.
//!
//! Usage:
//! cargo run -p wiki-ai --example article_chat_eval --locked -- \
//!   --corpus fixtures/wikimedia/enwiki/rag003 \
//!   --suite fixtures/rag003/article_chat_suite_v1.json \
//!   --sha <40-hex commit> --output report.json \
//!   [--min-recall-per-mille N] [--min-all-found-per-mille N] \
//!   [--min-precision-per-mille N] [--max-off-topic-answers N]
//! With `--embedding-model models/all-minilm.gguf` it scores the apps'
//! hybrid retrieval (ADR 0010) instead of lexical retrieval alone.
//! Or `--dump-blocks OUT_DIR` (with --corpus) to write each article's
//! passages for label authoring, or `--suite S --check-labels` to check
//! labels and selections without retrieving or scoring, or
//! `--suite S --export-rankings OUT` to write the lexical rankings and
//! passages for comparing other rankers (RAG-004).
//!
//! Scores retrieval only. Whether a model's answer is supported by the
//! passages it cites needs human review (see the RAG-003 docs).

use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process,
};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wiki_ai::rag::{
    prepare_article_context, ArticleQuestion, APP_CONTEXT_WORDS, APP_PASSAGE_LIMIT,
};
use wiki_ai::OutboundPolicy;
use wiki_model::{Article, ArticleKey, Block, BlockContent, Section};
use wiki_search::ArticleLexicalIndex;
use wiki_source::online_article::{parse_rendered_revision_with_source, OnlineRevision};
use wiki_source::rendered_article::{assemble_article, extract_rendered_article};

const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_SUITE_BYTES: u64 = 2 * 1024 * 1024;
const KINDS: [&str; 6] = [
    "factual",
    "explanation",
    "multi_section",
    "selection",
    "ambiguity",
    "off_topic",
];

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

/// One fixture as the article the apps read. Image blocks are dropped: chat
/// never indexes them, so retrieval sees the same passages.
fn load_article(path: &Path) -> Result<Article, String> {
    let fail = |why: String| format!("{}: {why}", path.display());
    let stored = fs::read(path).map_err(|e| fail(e.to_string()))?;
    let sidecar_path = PathBuf::from(format!("{}.provenance.json", path.display()));
    let sidecar: Value =
        serde_json::from_slice(&fs::read(&sidecar_path).map_err(|e| fail(e.to_string()))?)
            .map_err(|e| fail(e.to_string()))?;
    let field = |name: &str| {
        sidecar
            .get(name)
            .ok_or_else(|| fail(format!("sidecar lacks {name}")))
    };
    if field("sha256")?.as_str() != Some(hex(&stored).as_str()) {
        return Err(fail("stored bytes do not match the sidecar".into()));
    }
    let mut body = Vec::new();
    zstd::stream::read::Decoder::new(stored.as_slice())
        .map_err(|e| fail(e.to_string()))?
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|e| fail(e.to_string()))?;
    if body.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(fail("response too large".into()));
    }
    if field("content_sha256")?.as_str() != Some(hex(&body).as_str()) {
        return Err(fail("response does not match content_sha256".into()));
    }
    let text = |name: &str| -> Result<String, String> {
        field(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| fail(format!("{name} is not text")))
    };
    let number = |name: &str| -> Result<u64, String> {
        field(name)?
            .as_u64()
            .ok_or_else(|| fail(format!("{name} is not a number")))
    };
    let pinned = OnlineRevision {
        key: ArticleKey {
            project: text("project")?,
            page_id: number("page_id")?,
        },
        title: text("title")?,
        namespace: 0,
        revision_id: number("revision_id")?,
        timestamp: text("timestamp")?,
    };
    let body = String::from_utf8(body).map_err(|_| fail("response is not UTF-8".into()))?;
    let (rendered, raw) =
        parse_rendered_revision_with_source(&body, &pinned).map_err(|e| fail(format!("{e:?}")))?;
    let mut extracted = extract_rendered_article(&raw).map_err(|e| fail(format!("{e:?}")))?;
    strip_media(&mut extracted.lead);
    strip_section_media(&mut extracted.sections);
    extracted.images.clear();
    assemble_article(&pinned, "en", extracted, rendered.html, Vec::new())
        .map_err(|e| fail(format!("{e:?}")))
}

fn load_corpus(dir: &Path) -> Result<BTreeMap<String, Article>, String> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.to_string_lossy().ends_with(".parse.json.zst"))
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(format!("{}: no .parse.json.zst fixtures", dir.display()));
    }
    let mut corpus = BTreeMap::new();
    for path in paths {
        let article = load_article(&path)?;
        if corpus.insert(article.title.clone(), article).is_some() {
            return Err(format!("{}: duplicate article title", path.display()));
        }
    }
    Ok(corpus)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Case {
    id: String,
    kind: String,
    article: String,
    question: String,
    selection: Option<String>,
    relevant: Vec<String>,
}

fn parse_suite(text: &str) -> Result<(String, Vec<Case>), String> {
    let suite: Value = serde_json::from_str(text).map_err(|e| format!("suite: {e}"))?;
    if suite.get("schema_version").and_then(Value::as_u64) != Some(1) {
        return Err("suite: schema_version must be 1".into());
    }
    let suite_id = suite
        .get("suite_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or("suite: missing suite_id")?
        .to_owned();
    let mut cases = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for raw in suite
        .get("cases")
        .and_then(Value::as_array)
        .ok_or("suite: missing cases")?
    {
        let text = |name: &str| -> Result<String, String> {
            raw.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("case {raw}: missing {name}"))
        };
        let case = Case {
            id: text("id")?,
            kind: text("kind")?,
            article: text("article")?,
            question: text("question")?,
            selection: match raw.get("selection") {
                None | Some(Value::Null) => None,
                Some(_) => Some(text("selection")?),
            },
            relevant: raw
                .get("relevant")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("case {}: missing relevant", raw))?
                .iter()
                .map(|item| {
                    item.as_str()
                        .map(str::to_owned)
                        .ok_or("relevant must be text")
                })
                .collect::<Result<_, _>>()?,
        };
        if !KINDS.contains(&case.kind.as_str()) {
            return Err(format!("case {}: unknown kind {}", case.id, case.kind));
        }
        if (case.kind == "off_topic") != case.relevant.is_empty() {
            return Err(format!(
                "case {}: only off-topic cases have no relevant text",
                case.id
            ));
        }
        if (case.kind == "selection") != case.selection.is_some() {
            return Err(format!(
                "case {}: only selection cases have a selection",
                case.id
            ));
        }
        if !ids.insert(case.id.clone()) {
            return Err(format!("case {}: duplicate id", case.id));
        }
        cases.push(case);
    }
    if cases.is_empty() {
        return Err("suite: no cases".into());
    }
    Ok((suite_id, cases))
}

/// What one question got, scored against its labels.
#[derive(Debug, Clone, PartialEq)]
struct Outcome {
    sent: Vec<String>,
    relevant: Vec<String>,
    found: usize,
    first_relevant_rank: Option<usize>,
}

impl Outcome {
    fn recall(&self) -> f64 {
        if self.relevant.is_empty() {
            return f64::from(u8::from(self.sent.is_empty()));
        }
        self.found as f64 / self.relevant.len() as f64
    }
    fn precision(&self) -> Option<f64> {
        (!self.relevant.is_empty() && !self.sent.is_empty())
            .then(|| self.found as f64 / self.sent.len() as f64)
    }
    fn passed(&self) -> bool {
        if self.relevant.is_empty() {
            self.sent.is_empty()
        } else {
            self.found == self.relevant.len()
        }
    }
}

/// The bundled embedding model and every article's passage vectors, for
/// scoring hybrid retrieval (ADR 0010).
type Semantic<'a> = Option<(
    &'a wiki_embed::Embedder,
    &'a BTreeMap<String, wiki_embed::ArticleVectors>,
)>;

fn run_case(
    case: &Case,
    corpus: &BTreeMap<String, Article>,
    semantic: Semantic<'_>,
) -> Result<Outcome, String> {
    let fail = |why: String| format!("case {}: {why}", case.id);
    let article = corpus
        .get(&case.article)
        .ok_or_else(|| fail(format!("article {:?} is not in the corpus", case.article)))?;
    let index = ArticleLexicalIndex::build(article).map_err(|e| fail(format!("{e:?}")))?;
    let mut relevant = Vec::new();
    for label in &case.relevant {
        let hit = index
            .evidence_containing(label)
            .ok_or_else(|| fail(format!("label {label:?} does not name exactly one passage")))?;
        if relevant.contains(&hit.block_id) {
            return Err(fail(format!("label {label:?} names a passage twice")));
        }
        relevant.push(hit.block_id);
    }
    let selected = match &case.selection {
        Some(text) => Some(
            index
                .evidence_containing(text)
                .ok_or_else(|| fail("selection does not resolve to one passage".into()))?,
        ),
        None => None,
    };
    let ranking = match semantic {
        Some((embedder, vectors)) => {
            let query = embedder
                .embed(&[case.question.as_str()])
                .map_err(|e| fail(e.to_string()))?;
            Some(vectors[&case.article].ranking(&query[0]))
        }
        None => None,
    };
    let question = ArticleQuestion {
        question: &case.question,
        model: "evaluation",
        passage_limit: APP_PASSAGE_LIMIT,
        context_word_budget: APP_CONTEXT_WORDS,
        selected_evidence: selected.as_ref(),
        max_output_tokens: 1024,
        outbound_policy: OutboundPolicy::OnDeviceOnly,
        prior_turns: &[],
        semantic_ranking: ranking.as_deref(),
    };
    let sent: Vec<String> = match prepare_article_context(article, &question) {
        Ok(Some(context)) => context
            .evidence
            .into_iter()
            .map(|hit| hit.block_id)
            .collect(),
        Ok(None) => Vec::new(),
        Err(error) => return Err(fail(format!("{error:?}"))),
    };
    let found = relevant.iter().filter(|id| sent.contains(id)).count();
    let first_relevant_rank = sent
        .iter()
        .position(|id| relevant.contains(id))
        .map(|index| index + 1);
    Ok(Outcome {
        sent,
        relevant,
        found,
        first_relevant_rank,
    })
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Totals {
    cases: usize,
    passed: usize,
    recall: f64,
    precision: f64,
    precision_cases: usize,
}

impl Totals {
    fn add(&mut self, outcome: &Outcome) {
        self.cases += 1;
        self.passed += usize::from(outcome.passed());
        self.recall += outcome.recall();
        if let Some(precision) = outcome.precision() {
            self.precision += precision;
            self.precision_cases += 1;
        }
    }
    fn per_mille(sum: f64, count: usize) -> u64 {
        if count == 0 {
            return 0;
        }
        (sum * 1000.0 / count as f64).floor() as u64
    }
    fn json(&self) -> Value {
        json!({
            "cases": self.cases,
            "passed": self.passed,
            "mean_recall_per_mille": Self::per_mille(self.recall, self.cases),
            "all_found_per_mille": Self::per_mille(self.passed as f64, self.cases),
            "mean_precision_per_mille": Self::per_mille(self.precision, self.precision_cases),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Floors {
    recall: u64,
    all_found: u64,
    precision: u64,
    off_topic_answers: usize,
}

/// Score every case; any malformed label or unresolved selection is an
/// error, never a silent zero.
fn evaluate(
    suite_id: &str,
    cases: &[Case],
    corpus: &BTreeMap<String, Article>,
    sha: &str,
    floors: Floors,
    semantic: Semantic<'_>,
) -> Result<(Value, Vec<String>), String> {
    let mut answered = Totals::default();
    let mut by_kind: BTreeMap<&str, Totals> = BTreeMap::new();
    let mut off_topic_answers = 0;
    let mut results = Vec::new();
    for case in cases {
        let outcome = run_case(case, corpus, semantic)?;
        if case.kind == "off_topic" {
            off_topic_answers += usize::from(!outcome.sent.is_empty());
        } else {
            answered.add(&outcome);
        }
        by_kind.entry(case.kind.as_str()).or_default().add(&outcome);
        results.push(json!({
            "id": case.id,
            "kind": case.kind,
            "article": case.article,
            "passed": outcome.passed(),
            "relevant": outcome.relevant,
            "sent": outcome.sent,
            "found": outcome.found,
            "first_relevant_rank": outcome.first_relevant_rank,
        }));
    }
    let mut failures = Vec::new();
    let summary = answered.json();
    let check = |name: &str, floor: u64, failures: &mut Vec<String>| {
        let value = summary[name].as_u64().unwrap_or(0);
        if value < floor {
            failures.push(format!("{name} {value} is below the floor {floor}"));
        }
    };
    check("mean_recall_per_mille", floors.recall, &mut failures);
    check("all_found_per_mille", floors.all_found, &mut failures);
    check("mean_precision_per_mille", floors.precision, &mut failures);
    if off_topic_answers > floors.off_topic_answers {
        failures.push(format!(
            "{off_topic_answers} off-topic questions got passages (at most {} allowed)",
            floors.off_topic_answers
        ));
    }
    let articles: BTreeMap<&str, Value> = corpus
        .values()
        .map(|a| {
            (
                a.title.as_str(),
                json!({"page_id": a.key.page_id, "revision_id": a.revision.revision_id}),
            )
        })
        .collect();
    let report = json!({
        "report_version": 1,
        "item": "RAG-003",
        "suite_id": suite_id,
        "tested_commit": sha,
        "settings": {"passage_limit": APP_PASSAGE_LIMIT, "context_words": APP_CONTEXT_WORDS},
        "retrieval": if semantic.is_some() {
            json!({"kind": "hybrid", "embedding_model_sha256": wiki_embed::MODEL_SHA256})
        } else {
            json!({"kind": "lexical"})
        },
        "articles": articles,
        "answerable": summary,
        "off_topic_answers": off_topic_answers,
        "by_kind": by_kind.iter().map(|(k, t)| (k.to_string(), t.json())).collect::<BTreeMap<_, _>>(),
        "floors": {
            "mean_recall_per_mille": floors.recall,
            "all_found_per_mille": floors.all_found,
            "mean_precision_per_mille": floors.precision,
            "max_off_topic_answers": floors.off_topic_answers,
        },
        "failures": failures,
        "cases": results,
    });
    Ok((report, failures))
}

fn dump_blocks(corpus: &BTreeMap<String, Article>, out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    for article in corpus.values() {
        let index = ArticleLexicalIndex::build(article).map_err(|e| format!("{e:?}"))?;
        let mut text = format!(
            "# {} (revision {})\n",
            article.title, article.revision.revision_id
        );
        for hit in index.evidence() {
            text.push_str(&format!(
                "\n[{}] {}\n{}\n",
                hit.block_id,
                hit.heading_path.join(" / "),
                hit.excerpt
            ));
        }
        let name: String = article
            .title
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        fs::write(out.join(format!("{name}.txt")), text).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Resolve every label and selection without retrieving anything, so
/// question authors can fix labels without seeing scores.
fn check_labels(cases: &[Case], corpus: &BTreeMap<String, Article>) -> Vec<String> {
    let mut problems = Vec::new();
    for case in cases {
        let Some(article) = corpus.get(&case.article) else {
            problems.push(format!(
                "case {}: article {:?} is not in the corpus",
                case.id, case.article
            ));
            continue;
        };
        let Ok(index) = ArticleLexicalIndex::build(article) else {
            problems.push(format!("case {}: article does not index", case.id));
            continue;
        };
        let mut seen = Vec::new();
        for label in &case.relevant {
            match index.evidence_containing(label) {
                None => problems.push(format!(
                    "case {}: label {label:?} does not name exactly one passage",
                    case.id
                )),
                Some(hit) if seen.contains(&hit.block_id) => problems.push(format!(
                    "case {}: label {label:?} names a passage already labelled",
                    case.id
                )),
                Some(hit) => seen.push(hit.block_id),
            }
        }
        if let Some(text) = &case.selection {
            if index.evidence_containing(text).is_none() {
                problems.push(format!(
                    "case {}: selection does not resolve to one passage",
                    case.id
                ));
            }
        }
    }
    problems
}

fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
}

/// RAG-004: write, for each case, the full lexical ranking chat uses
/// (before the passage and word limits) and every passage with its word
/// cost, so other rankers can be scored under the same selection rules.
fn export_rankings(
    cases: &[Case],
    corpus: &BTreeMap<String, Article>,
    out: &Path,
) -> Result<(), String> {
    use wiki_search::retrieval::{Retrieval, RetrievalRequest, MAX_RETRIEVED_BLOCKS};
    let mut articles = BTreeMap::new();
    for article in corpus.values() {
        let index = ArticleLexicalIndex::build(article).map_err(|e| format!("{e:?}"))?;
        let passages: Vec<Value> = index
            .evidence()
            .iter()
            .map(|hit| {
                json!({
                    "id": hit.block_id,
                    "headings": hit.heading_path,
                    "text": hit.excerpt,
                    "words": wiki_search::evidence_word_cost(&hit.excerpt),
                })
            })
            .collect();
        articles.insert(
            article.title.clone(),
            json!({
                "project": article.key.project,
                "page_id": article.key.page_id,
                "revision_id": article.revision.revision_id,
                "passages": passages,
            }),
        );
    }
    let mut rows = Vec::new();
    for case in cases {
        let article = &corpus[&case.article];
        let index = ArticleLexicalIndex::build(article).map_err(|e| format!("{e:?}"))?;
        let selected = case
            .selection
            .as_deref()
            .and_then(|text| index.evidence_containing(text));
        let relevant: Vec<String> = case
            .relevant
            .iter()
            .filter_map(|label| index.evidence_containing(label).map(|hit| hit.block_id))
            .collect();
        let lexical = match index.retrieve(&RetrievalRequest {
            query: case.question.clone(),
            expected_revision: article.revision.revision_id,
            current_block_id: None,
            selected_text: selected.as_ref().map(|hit| hit.excerpt.clone()),
            limit: MAX_RETRIEVED_BLOCKS,
            max_context_tokens: usize::MAX,
        }) {
            Retrieval::Evidence { blocks, .. } => {
                blocks.into_iter().map(|block| block.hit.block_id).collect()
            }
            _ => Vec::new(),
        };
        rows.push(json!({
            "id": case.id,
            "kind": case.kind,
            "article": case.article,
            "question": case.question,
            "selected": selected.map(|hit| hit.block_id),
            "relevant": relevant,
            "lexical_ranking": lexical,
        }));
    }
    let export = json!({
        "passage_limit": APP_PASSAGE_LIMIT,
        "context_words": APP_CONTEXT_WORDS,
        "articles": articles,
        "cases": rows,
    });
    fs::write(
        out,
        serde_json::to_string(&export).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("{}: {e}", out.display()))
}

fn run(args: &[String]) -> Result<bool, String> {
    let corpus_dir = flag_value(args, "--corpus").ok_or("missing --corpus")?;
    let corpus = load_corpus(Path::new(&corpus_dir))?;
    if let Some(out) = flag_value(args, "--dump-blocks") {
        dump_blocks(&corpus, Path::new(&out))?;
        return Ok(true);
    }
    let suite_path = flag_value(args, "--suite").ok_or("missing --suite")?;
    if args.iter().any(|arg| arg == "--check-labels") {
        let text = fs::read_to_string(&suite_path).map_err(|e| format!("{suite_path}: {e}"))?;
        let (_, cases) = parse_suite(&text)?;
        let problems = check_labels(&cases, &corpus);
        for problem in &problems {
            eprintln!("{problem}");
        }
        println!("{} cases, {} label problems", cases.len(), problems.len());
        return Ok(problems.is_empty());
    }
    if let Some(out) = flag_value(args, "--export-rankings") {
        let text = fs::read_to_string(&suite_path).map_err(|e| format!("{suite_path}: {e}"))?;
        let (_, cases) = parse_suite(&text)?;
        if !check_labels(&cases, &corpus).is_empty() {
            return Err("fix the labels first (--check-labels)".into());
        }
        export_rankings(&cases, &corpus, Path::new(&out))?;
        return Ok(true);
    }
    let sha = flag_value(args, "--sha").ok_or("missing --sha")?;
    if sha.len() != 40
        || !sha
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("--sha must be a 40-character lowercase commit".into());
    }
    let output = flag_value(args, "--output").ok_or("missing --output")?;
    let per_mille = |name: &str| -> Result<u64, String> {
        match flag_value(args, name) {
            None => Ok(0),
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|v| *v <= 1000)
                .ok_or_else(|| format!("{name} must be 0..=1000")),
        }
    };
    let floors = Floors {
        recall: per_mille("--min-recall-per-mille")?,
        all_found: per_mille("--min-all-found-per-mille")?,
        precision: per_mille("--min-precision-per-mille")?,
        off_topic_answers: match flag_value(args, "--max-off-topic-answers") {
            None => 0,
            Some(value) => value
                .parse()
                .map_err(|_| "invalid --max-off-topic-answers")?,
        },
    };
    let mut suite_bytes = Vec::new();
    fs::File::open(&suite_path)
        .map_err(|e| format!("{suite_path}: {e}"))?
        .take(MAX_SUITE_BYTES + 1)
        .read_to_end(&mut suite_bytes)
        .map_err(|e| e.to_string())?;
    if suite_bytes.len() as u64 > MAX_SUITE_BYTES {
        return Err("suite too large".into());
    }
    let suite_text = String::from_utf8(suite_bytes).map_err(|_| "suite is not UTF-8")?;
    let (suite_id, cases) = parse_suite(&suite_text)?;
    let model = flag_value(args, "--embedding-model");
    let embedder = match &model {
        Some(path) => Some(wiki_embed::Embedder::load(Path::new(path)).map_err(|e| e.to_string())?),
        None => None,
    };
    let mut vectors = BTreeMap::new();
    if let Some(embedder) = &embedder {
        for (title, article) in &corpus {
            let index = ArticleLexicalIndex::build(article).map_err(|e| format!("{e:?}"))?;
            let built =
                wiki_embed::ArticleVectors::build(embedder, &index).map_err(|e| e.to_string())?;
            vectors.insert(title.clone(), built);
        }
    }
    let semantic = embedder.as_ref().map(|embedder| (embedder, &vectors));
    let (mut report, failures) = evaluate(&suite_id, &cases, &corpus, &sha, floors, semantic)?;
    report["suite_sha256"] = json!(hex(suite_text.as_bytes()));
    let pretty = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    fs::write(&output, pretty + "\n").map_err(|e| format!("{output}: {e}"))?;
    println!(
        "RAG-003 {suite_id} at {sha}: answerable {} · by kind {} · off-topic answered {}",
        report["answerable"], report["by_kind"], report["off_topic_answers"]
    );
    for failure in &failures {
        eprintln!("FAIL: {failure}");
    }
    Ok(failures.is_empty())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => {}
        Ok(false) => process::exit(1),
        Err(error) => {
            eprintln!("error: {error}");
            process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORPUS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/wikimedia/enwiki/rag003"
    );

    fn corpus() -> BTreeMap<String, Article> {
        load_corpus(Path::new(CORPUS)).unwrap()
    }

    fn case(kind: &str, question: &str, relevant: &[&str]) -> Case {
        Case {
            id: "t".into(),
            kind: kind.into(),
            article: "Tide".into(),
            question: question.into(),
            selection: None,
            relevant: relevant.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn every_fixture_loads_as_a_verified_article() {
        let corpus = corpus();
        assert_eq!(corpus.len(), 25);
        assert!(corpus
            .values()
            .all(|a| a.media.is_empty() && !a.sections.is_empty()));
    }

    #[test]
    fn a_label_must_name_exactly_one_passage() {
        let corpus = corpus();
        // "the" occurs in many passages: never guessed.
        let error = run_case(
            &case("factual", "What causes tides?", &["the"]),
            &corpus,
            None,
        )
        .unwrap_err();
        assert!(
            error.contains("does not name exactly one passage"),
            "{error}"
        );
        let error = run_case(
            &case("factual", "What causes tides?", &["no such text anywhere"]),
            &corpus,
            None,
        )
        .unwrap_err();
        assert!(
            error.contains("does not name exactly one passage"),
            "{error}"
        );
    }

    #[test]
    fn suite_rules_are_enforced() {
        let base = |extra: &str| {
            format!(
                r#"{{"schema_version":1,"suite_id":"s","cases":[{{"id":"a","kind":"factual","article":"Tide","question":"q","relevant":["x"]{extra}}}]}}"#
            )
        };
        assert!(parse_suite(&base("")).is_ok());
        assert!(parse_suite(&base(r#","selection":"x""#)).is_err());
        assert!(parse_suite(&base("").replace("factual", "guess")).is_err());
        assert!(parse_suite(&base("").replace(r#"["x"]"#, "[]")).is_err());
        let off_topic = base("")
            .replace("factual", "off_topic")
            .replace(r#"["x"]"#, "[]");
        assert!(parse_suite(&off_topic).is_ok());
        assert!(parse_suite(r#"{"schema_version":2,"suite_id":"s","cases":[]}"#).is_err());
    }

    #[test]
    fn scores_count_found_passages_and_off_topic_answers() {
        let outcome = Outcome {
            sent: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            relevant: vec!["b".into(), "z".into()],
            found: 1,
            first_relevant_rank: Some(2),
        };
        assert_eq!(outcome.recall(), 0.5);
        assert_eq!(outcome.precision(), Some(0.25));
        assert!(!outcome.passed());
        let abstained = Outcome {
            sent: vec![],
            relevant: vec![],
            found: 0,
            first_relevant_rank: None,
        };
        assert!(abstained.passed());
        let mut totals = Totals::default();
        totals.add(&outcome);
        assert_eq!(totals.json()["mean_recall_per_mille"], 500);
        assert_eq!(totals.json()["all_found_per_mille"], 0);
    }
}
