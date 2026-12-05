//! RAG-003: the owner's review of answer support (owner decision
//! 2026-11-30: a single reviewer, on a smaller sample).
//!
//! `local_answer_eval` records model answers to the RAG-003 questions with
//! the passages they cite, by ID. This example joins a sample of those
//! answers to the exact passage text they cite, for a person to judge, and
//! scores the judgements afterwards.
//!
//! 1. Make the sheet:
//!
//! cargo run -p wiki-ai --example answer_review_sheet --locked -- sheet \
//!   --corpus fixtures/wikimedia/enwiki/rag003 \
//!   --answers answers.json --sample 30 --output-dir review/
//!
//!    It writes `review.md` (each answer split into sentences, with every
//!    passage each sentence cites, quoted in full) and `marks.json`, in
//!    which every citation has `"supports": null` and every uncited
//!    sentence `"needs_source": null`.
//!
//! 2. The reviewer sets each `supports` to `true` (the passage backs the
//!    sentence) or `false`; each `needs_source` to `true` (it states
//!    something that needs a source) or `false` (framing only, not
//!    counted); and may set a claim's `note`.
//!
//! 3. Score it:
//!
//! cargo run -p wiki-ai --example answer_review_sheet --locked -- score \
//!   --marks review/marks.json [--answers answers.json]
//!
//!    - **Answer support:** claims backed by at least one passage they cite,
//!      out of all counted claims (an uncited one that needs a source
//!      counts as unbacked; framing is not counted).
//!    - **Citation precision:** citations whose passage backs their claim,
//!      out of all citations.
//!
//!    With `--answers`, the marks must belong to that exact answers file.
//!
//! The sample is the answers the pipeline accepted (cited answers), chosen
//! deterministically: ordered by SHA-256 of suite and case ID, then taken
//! round-robin over the question kinds. Answers are model text; keep the
//! sheet and marks out of git.

use std::{collections::BTreeMap, env, fs, path::Path, process};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use wiki_search::ArticleLexicalIndex;

mod rag003_corpus;
use rag003_corpus::*;

const CITE_OPEN: &str = "[[cite:";
const CITE_CLOSE: &str = "]]";

/// One sentence of an answer and the passages it cites.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Claim {
    text: String,
    citations: Vec<String>,
}

/// Split an answer into sentences (ending at `.`, `!` or `?` before
/// whitespace, or at a line break), each with the citation markers inside
/// it. Models put markers either after a statement ("Tides repeat. [1]") or
/// inside it ("Passage [1] says that …"), so a marker that only has
/// whitespace before it in its sentence belongs to the previous sentence.
/// Sentences without a letter or digit (list bullets, rules) are dropped.
fn split_claims(answer: &str) -> Vec<Claim> {
    let mut plain = String::new();
    let mut markers: Vec<(usize, String)> = Vec::new();
    let mut rest = answer;
    while let Some(start) = rest.find(CITE_OPEN) {
        let after = &rest[start + CITE_OPEN.len()..];
        let Some(end) = after.find(CITE_CLOSE) else {
            break;
        };
        plain.push_str(&rest[..start]);
        markers.push((plain.len(), after[..end].trim().to_owned()));
        rest = &after[end + CITE_CLOSE.len()..];
    }
    plain.push_str(rest);

    let mut spans = Vec::new();
    let mut start = 0;
    let mut chars = plain.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next_is_space = chars.peek().is_none_or(|(_, n)| n.is_whitespace());
        if c == '\n' || (matches!(c, '.' | '!' | '?') && next_is_space) {
            let end = i + c.len_utf8();
            spans.push((start, end));
            start = end;
        }
    }
    if start < plain.len() {
        spans.push((start, plain.len()));
    }
    let real = |k: usize| {
        plain[spans[k].0..spans[k].1]
            .chars()
            .any(char::is_alphanumeric)
    };

    let mut cited: Vec<Vec<String>> = vec![Vec::new(); spans.len()];
    for (at, id) in markers {
        let Some(mut k) = spans
            .iter()
            .position(|&(s, e)| s <= at && at < e)
            .or(spans.len().checked_sub(1))
        else {
            continue;
        };
        if plain[spans[k].0..at].trim().is_empty() {
            if let Some(previous) = (0..k).rev().find(|&j| real(j)) {
                k = previous;
            }
        }
        if !cited[k].contains(&id) {
            cited[k].push(id);
        }
    }
    spans
        .iter()
        .zip(cited)
        .enumerate()
        .filter(|(k, (_, citations))| real(*k) || !citations.is_empty())
        .map(|(_, (&(s, e), citations))| Claim {
            text: plain[s..e].trim().to_owned(),
            citations,
        })
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Deterministic sample: order by SHA-256 of `suite_id/case_id`, then take
/// one of each kind in turn (kinds in name order) until `size` are taken.
fn sample<'a>(suite_id: &str, cases: &[&'a Value], size: usize) -> Vec<&'a Value> {
    let mut by_kind: BTreeMap<String, Vec<(String, &'a Value)>> = BTreeMap::new();
    for &case in cases {
        let id = case["id"].as_str().unwrap_or_default();
        let kind = case["kind"].as_str().unwrap_or_default().to_owned();
        let key = sha256_hex(format!("{suite_id}/{id}").as_bytes());
        by_kind.entry(kind).or_default().push((key, case));
    }
    for list in by_kind.values_mut() {
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list.reverse(); // pop from the end = smallest key first
    }
    let mut chosen = Vec::new();
    while chosen.len() < size {
        let mut took = false;
        for list in by_kind.values_mut() {
            if chosen.len() == size {
                break;
            }
            if let Some((_, case)) = list.pop() {
                chosen.push(case);
                took = true;
            }
        }
        if !took {
            break;
        }
    }
    chosen
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn sheet(args: &[String]) -> Result<(), String> {
    let need = |name: &str| flag(args, name).ok_or(format!("missing {name}"));
    let corpus = load_corpus(Path::new(&need("--corpus")?))?;
    let answers_path = need("--answers")?;
    let answers_bytes = read(&answers_path)?;
    let answers: Value =
        serde_json::from_slice(&answers_bytes).map_err(|e| format!("answers: {e}"))?;
    let size: usize = need("--sample")?
        .parse()
        .map_err(|_| "invalid --sample".to_owned())?;
    let out = need("--output-dir")?;
    let suite_id = answers["suite_id"].as_str().ok_or("answers: no suite_id")?;
    let model = answers["model"].as_str().unwrap_or("unknown");
    let cited: Vec<&Value> = answers["cases"]
        .as_array()
        .ok_or("answers: no cases")?
        .iter()
        .filter(|case| case["outcome"] == "supported")
        .collect();
    let chosen = sample(suite_id, &cited, size);

    let mut passages: BTreeMap<String, BTreeMap<String, (String, String)>> = BTreeMap::new();
    let mut md = format!(
        "# RAG-003 answer review\n\nModel `{model}`, suite `{suite_id}`, answers file SHA-256 `{}`.\n\
         {} of {} cited answers, chosen deterministically.\n\n\
         For each citation, decide: **does this passage back this claim?** \
         Record it in `marks.json` as `\"supports\": true` or `false`. \
         Judge only against the passage, not what you know.\n",
        sha256_hex(&answers_bytes),
        chosen.len(),
        cited.len()
    );
    let mut marked = Vec::new();
    for (n, case) in chosen.iter().enumerate() {
        let id = case["id"].as_str().ok_or("case without id")?;
        let title = case["article"].as_str().ok_or("case without article")?;
        let article = corpus
            .get(title)
            .ok_or(format!("{id}: article {title} not in corpus"))?;
        let blocks = passages.entry(title.to_owned()).or_insert_with(|| {
            ArticleLexicalIndex::build(article)
                .map(|index| {
                    index
                        .evidence()
                        .iter()
                        .map(|hit| {
                            (
                                hit.block_id.clone(),
                                (hit.heading_path.join(" › "), hit.excerpt.clone()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        });
        let answer = case["answer"].as_str().ok_or("case without answer")?;
        let claims = split_claims(answer);
        md.push_str(&format!(
            "\n---\n\n## {}. `{id}` ({}) — *{title}*\n\n**Question:** {}\n",
            n + 1,
            case["kind"].as_str().unwrap_or_default(),
            case["question"].as_str().unwrap_or_default()
        ));
        let mut claim_marks = Vec::new();
        for (c, claim) in claims.iter().enumerate() {
            let mut quoted = String::new();
            for line in claim.text.lines() {
                quoted.push_str("> ");
                quoted.push_str(line);
                quoted.push('\n');
            }
            md.push_str(&format!("\n### Claim {}.{}\n\n{quoted}", n + 1, c + 1));
            if claim.citations.is_empty() {
                md.push_str(
                    "\n*No citation.* In `marks.json`, set `needs_source` to `true` if this states \
                     something that needs a source (it then counts as not backed), or `false` if it \
                     is only framing.\n",
                );
            }
            let mut citation_marks = Vec::new();
            for citation in &claim.citations {
                let (heading, text) = blocks
                    .get(citation)
                    .ok_or(format!("{id}: cited passage {citation} not in {title}"))?;
                let heading = if heading.is_empty() {
                    "Introduction"
                } else {
                    heading
                };
                md.push_str(&format!(
                    "\n**Cited passage** `{citation}` ({heading}):\n\n```text\n{}\n```\n",
                    text.trim()
                ));
                citation_marks.push(json!({ "id": citation, "supports": null }));
            }
            claim_marks.push(if citation_marks.is_empty() {
                json!({ "text": claim.text, "citations": [], "needs_source": null, "note": "" })
            } else {
                json!({ "text": claim.text, "citations": citation_marks, "note": "" })
            });
        }
        marked.push(json!({
            "id": id,
            "kind": case["kind"],
            "article": title,
            "question": case["question"],
            "claims": claim_marks,
        }));
    }
    let marks = json!({
        "schema": "rag003-owner-review-v1",
        "suite_id": suite_id,
        "model": model,
        "answers_sha256": sha256_hex(&answers_bytes),
        "sample": chosen.len(),
        "cited_answers": cited.len(),
        "cases": marked,
    });
    fs::create_dir_all(&out).map_err(|e| format!("{out}: {e}"))?;
    let out = Path::new(&out);
    for name in ["review.md", "marks.json"] {
        if out.join(name).exists() {
            return Err(format!(
                "{} exists; not overwriting",
                out.join(name).display()
            ));
        }
    }
    fs::write(out.join("review.md"), md).map_err(|e| e.to_string())?;
    fs::write(
        out.join("marks.json"),
        serde_json::to_string_pretty(&marks).map_err(|e| e.to_string())? + "\n",
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{} answers ({} claims) written to {}",
        chosen.len(),
        marked
            .iter()
            .map(|case| case["claims"].as_array().map_or(0, Vec::len))
            .sum::<usize>(),
        out.display()
    );
    Ok(())
}

#[derive(Default)]
struct Tally {
    claims: u64,
    backed: u64,
    citations: u64,
    supporting: u64,
}

impl Tally {
    fn json(&self) -> Value {
        let ratio = |a: u64, b: u64| {
            if b == 0 {
                Value::Null
            } else {
                json!((a * 1000 / b) as f64 / 1000.0)
            }
        };
        json!({
            "claims": self.claims,
            "claims_backed": self.backed,
            "answer_support": ratio(self.backed, self.claims),
            "citations": self.citations,
            "citations_supporting": self.supporting,
            "citation_precision": ratio(self.supporting, self.citations),
        })
    }
}

fn score_marks(marks: &Value) -> Result<Value, String> {
    if marks["schema"] != "rag003-owner-review-v1" {
        return Err("marks: schema must be rag003-owner-review-v1".into());
    }
    let mut total = Tally::default();
    let mut kinds: BTreeMap<String, Tally> = BTreeMap::new();
    let mut unbacked = Vec::new();
    for case in marks["cases"].as_array().ok_or("marks: no cases")? {
        let id = case["id"].as_str().ok_or("marks: case without id")?;
        let kind = case["kind"].as_str().unwrap_or_default().to_owned();
        for (c, claim) in case["claims"]
            .as_array()
            .ok_or(format!("{id}: no claims"))?
            .iter()
            .enumerate()
        {
            let mut backed = false;
            let mut supporting = 0;
            let citations = claim["citations"]
                .as_array()
                .ok_or(format!("{id} claim {}: no citations list", c + 1))?;
            for citation in citations {
                match citation["supports"].as_bool() {
                    Some(true) => {
                        backed = true;
                        supporting += 1;
                    }
                    Some(false) => {}
                    None => {
                        return Err(format!(
                            "{id} claim {}: citation {} is not marked true or false",
                            c + 1,
                            citation["id"]
                        ))
                    }
                }
            }
            if citations.is_empty() {
                match claim["needs_source"].as_bool() {
                    Some(true) => {}
                    Some(false) => continue,
                    None => {
                        return Err(format!(
                            "{id} claim {}: uncited, needs_source is not marked true or false",
                            c + 1
                        ))
                    }
                }
            }
            if !backed {
                unbacked.push(format!("{id} claim {}", c + 1));
            }
            for tally in [&mut total, kinds.entry(kind.clone()).or_default()] {
                tally.claims += 1;
                tally.backed += u64::from(backed);
                tally.citations += citations.len() as u64;
                tally.supporting += supporting;
            }
        }
    }
    Ok(json!({
        "suite_id": marks["suite_id"],
        "model": marks["model"],
        "answers_sha256": marks["answers_sha256"],
        "answers_reviewed": marks["cases"].as_array().map_or(0, Vec::len),
        "total": total.json(),
        "by_kind": kinds.iter().map(|(k, t)| (k.clone(), t.json())).collect::<serde_json::Map<_, _>>(),
        "claims_not_backed": unbacked,
    }))
}

fn score(args: &[String]) -> Result<(), String> {
    let path = flag(args, "--marks").ok_or("missing --marks")?;
    let marks: Value = serde_json::from_slice(&read(&path)?).map_err(|e| format!("marks: {e}"))?;
    if let Some(answers) = flag(args, "--answers") {
        let digest = sha256_hex(&read(&answers)?);
        if marks["answers_sha256"] != digest.as_str() {
            return Err(format!(
                "marks are for a different answers file than {answers}"
            ));
        }
    }
    let report = score_marks(&marks)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("sheet") => sheet(&args[1..]),
        Some("score") => score(&args[1..]),
        _ => Err("usage: answer_review_sheet sheet|score ... (see the source header)".into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claim(text: &str, citations: &[&str]) -> Claim {
        Claim {
            text: text.into(),
            citations: citations.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn an_answer_splits_into_sentences_with_the_markers_they_hold() {
        assert_eq!(
            split_claims(
                "Tides repeat. [[cite:a]] They follow the Moon [[cite:b]][[cite:a]] every day. \
                 More without a source."
            ),
            vec![
                claim("Tides repeat.", &["a"]),
                claim("They follow the Moon  every day.", &["b", "a"]),
                claim("More without a source.", &[]),
            ]
        );
        // A marker inside a sentence ("Passage [1] says") stays with it, and
        // a list bullet is not a claim; decimals do not end a sentence.
        assert_eq!(
            split_claims(
                "Answer:\n*   **Reasoning**:\n    *   Passage [[cite:b1]] says it is 1.38 years.\n*\n"
            ),
            vec![
                claim("Answer:", &[]),
                claim("*   **Reasoning**:", &[]),
                claim("*   Passage  says it is 1.38 years.", &["b1"]),
            ]
        );
        assert!(split_claims("").is_empty());
        assert_eq!(split_claims("Only text."), vec![claim("Only text.", &[])]);
    }

    #[test]
    fn the_sample_is_deterministic_and_spread_over_kinds() {
        let cases: Vec<Value> = (0..12)
            .map(|n| {
                json!({ "id": format!("c{n}"), "kind": if n < 9 { "factual" } else { "selection" } })
            })
            .collect();
        let refs: Vec<&Value> = cases.iter().collect();
        let first = sample("suite", &refs, 6);
        let mut reversed = refs.clone();
        reversed.reverse();
        let second = sample("suite", &reversed, 6);
        assert_eq!(first, second);
        let selection = first.iter().filter(|c| c["kind"] == "selection").count();
        assert_eq!(selection, 3, "the small kind is not crowded out");
        assert_eq!(sample("suite", &refs, 50).len(), 12);
    }

    fn marks(claims: Value) -> Value {
        json!({
            "schema": "rag003-owner-review-v1",
            "suite_id": "s", "model": "m", "answers_sha256": "x",
            "cases": [{ "id": "c1", "kind": "factual", "claims": claims }],
        })
    }

    #[test]
    fn scores_count_backed_claims_and_supporting_citations() {
        let report = score_marks(&marks(json!([
            { "text": "a", "citations": [{ "id": "p1", "supports": true }, { "id": "p2", "supports": false }] },
            { "text": "b", "citations": [{ "id": "p2", "supports": false }] },
            { "text": "c", "citations": [], "needs_source": true },
            { "text": "d", "citations": [{ "id": "p3", "supports": true }] },
            { "text": "framing", "citations": [], "needs_source": false },
        ])))
        .unwrap();
        let total = &report["total"];
        assert_eq!(total["claims"], 4);
        assert_eq!(total["claims_backed"], 2);
        assert_eq!(total["answer_support"], 0.5);
        assert_eq!(total["citations"], 4);
        assert_eq!(total["citations_supporting"], 2);
        assert_eq!(total["citation_precision"], 0.5);
        assert_eq!(report["by_kind"]["factual"]["claims"], 4);
        assert_eq!(
            report["claims_not_backed"],
            json!(["c1 claim 2", "c1 claim 3"])
        );
    }

    #[test]
    fn an_unmarked_citation_or_wrong_schema_is_refused() {
        let error = score_marks(&marks(json!([
            { "text": "a", "citations": [{ "id": "p1", "supports": null }] },
        ])))
        .unwrap_err();
        assert!(error.contains("not marked"), "{error}");
        let error = score_marks(&marks(json!([
            { "text": "a", "citations": [], "needs_source": null },
        ])))
        .unwrap_err();
        assert!(error.contains("needs_source"), "{error}");
        let mut wrong = marks(json!([]));
        wrong["schema"] = json!("other");
        assert!(score_marks(&wrong).is_err());
    }
}
