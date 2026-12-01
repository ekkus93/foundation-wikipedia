//! RAG-003 corpus and question suite shared by the evaluation examples:
//! pinned enwiki revisions read the way the apps read them, and the
//! labelled question suite.

#![allow(dead_code)]

use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;
use sha2::{Digest, Sha256};
use wiki_model::{Article, ArticleKey, Block, BlockContent, Section};
use wiki_source::online_article::{parse_rendered_revision_with_source, OnlineRevision};
use wiki_source::rendered_article::{assemble_article, extract_rendered_article};

pub const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_SUITE_BYTES: u64 = 2 * 1024 * 1024;
pub const KINDS: [&str; 6] = [
    "factual",
    "explanation",
    "multi_section",
    "selection",
    "ambiguity",
    "off_topic",
];

pub fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn strip_media(blocks: &mut Vec<Block>) {
    blocks.retain(|block| !matches!(block.content, BlockContent::Media { .. }));
}

pub fn strip_section_media(sections: &mut [Section]) {
    for section in sections {
        strip_media(&mut section.blocks);
        strip_section_media(&mut section.subsections);
    }
}

/// One fixture as the article the apps read. Image blocks are dropped: chat
/// never indexes them, so retrieval sees the same passages.
pub fn load_article(path: &Path) -> Result<Article, String> {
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

pub fn load_corpus(dir: &Path) -> Result<BTreeMap<String, Article>, String> {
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
pub struct Case {
    pub id: String,
    pub kind: String,
    pub article: String,
    pub question: String,
    pub selection: Option<String>,
    pub relevant: Vec<String>,
}

pub fn parse_suite(text: &str) -> Result<(String, Vec<Case>), String> {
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
