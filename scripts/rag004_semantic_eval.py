"""RAG-004: compare lexical, semantic and hybrid passage ranking for article chat.

Input is the export written by
  article_chat_eval --corpus ... --suite ... --export-rankings rankings.json
(the apps' lexical ranking for every RAG-003 question, plus every passage and
its word cost). Each ranker's order is turned into the passages the app would
send by the same rules as `wiki_ai::rag::prepare_article_context`: a selected
passage first, then ranked passages while under the passage limit and word
budget. Scores match the RAG-003 evaluator.

Embeddings come from a local Ollama server (loopback only). Vectors are
cached under the output directory.

Usage: python3 scripts/rag004_semantic_eval.py RANKINGS_JSON OUT_DIR MODEL [MODEL ...]
"""

import hashlib
import json
import math
import sys
import time
import urllib.request
from pathlib import Path

OLLAMA = "http://127.0.0.1:11434"
RRF_K = 60
MAX_CONTEXT_BYTES = 65_536
THRESHOLDS = (0.0, 0.3, 0.4, 0.5, 0.6, 0.7)

# Query/document prefixes each model's card asks for.
PREFIXES = {
    "nomic-embed-text": ("search_query: ", "search_document: "),
    "qwen3-embedding:0.6b": (
        "Instruct: Given a question about a Wikipedia article, retrieve passages "
        "of the article that answer it\nQuery: ", ""),
}


def passage_text(passage):
    headings = " / ".join(passage["headings"])
    return f"{headings}\n{passage['text']}" if headings else passage["text"]


# Mirrors wiki_ai::rag::REFERENCE_SECTIONS: never sent unless selected.
REFERENCE_SECTIONS = {
    "references", "notes", "footnotes", "citations", "sources", "bibliography",
    "works cited", "notes and references", "references and notes",
    "further reading", "external links", "see also",
}


def is_reference_section(headings):
    return bool(headings) and headings[0].strip().lower() in REFERENCE_SECTIONS


def select(ranking, selected, passages, question, project, page_id, revision_id,
           passage_limit, context_words, title=""):
    """Passages the app would send, in order (mirrors prepare_article_context)."""
    by_id = {p["id"]: p for p in passages}
    message = len(f"Question (JSON string): {json.dumps(question, ensure_ascii=False)}\n\n"
                  f"Article title (JSON string): {json.dumps(title, ensure_ascii=False)}\n"
                  f"Wikipedia project: {project}, page: {page_id}, revision: {revision_id}\n"
                  .encode())

    def record(label, passage):
        return len((f"\nPassage [{label}]\n"
                    f"Headings (JSON): {json.dumps(passage['headings'], ensure_ascii=False, separators=(',', ':'))}\n"
                    f"Excerpt (JSON): {json.dumps(passage['text'], ensure_ascii=False)}\n").encode())

    sent, words = [], 0
    if selected is not None:
        sent.append(selected)
        words = by_id[selected]["words"]
        message += record(1, by_id[selected])
    for block_id in ranking:
        if len(sent) >= passage_limit:
            break
        if block_id in sent:
            continue
        passage = by_id[block_id]
        if is_reference_section(passage["headings"]):
            continue
        if passage["words"] > context_words - words:
            continue
        size = record(len(sent) + 1, passage)
        if message + size > MAX_CONTEXT_BYTES:
            continue
        words += passage["words"]
        message += size
        sent.append(block_id)
    return sent


def score(sent, relevant):
    found = sum(1 for block_id in relevant if block_id in sent)
    if not relevant:
        return {"passed": not sent, "recall": float(not sent), "precision": None}
    return {"passed": found == len(relevant), "recall": found / len(relevant),
            "precision": found / len(sent) if sent else None}


def summarise(rows):
    answerable = [r for r in rows if r["kind"] != "off_topic"]
    precisions = [r["precision"] for r in answerable if r["precision"] is not None]
    per_mille = lambda values, n: math.floor(sum(values) * 1000 / n) if n else 0
    kinds = {}
    for row in answerable:
        kinds.setdefault(row["kind"], []).append(row["recall"])
    return {
        "mean_recall_per_mille": per_mille([r["recall"] for r in answerable], len(answerable)),
        "all_found_per_mille": per_mille([float(r["passed"]) for r in answerable], len(answerable)),
        "mean_precision_per_mille": per_mille(precisions, len(precisions)),
        "off_topic_answers": sum(1 for r in rows if r["kind"] == "off_topic" and r["sent"]),
        "recall_by_kind_per_mille": {k: per_mille(v, len(v)) for k, v in sorted(kinds.items())},
    }


def rrf(*rankings):
    scores = {}
    for ranking in rankings:
        for rank, block_id in enumerate(ranking):
            scores[block_id] = scores.get(block_id, 0.0) + 1.0 / (RRF_K + rank + 1)
    return sorted(scores, key=lambda block_id: (-scores[block_id], block_id))


def cosine(a, b):
    dot = sum(x * y for x, y in zip(a, b))
    norm = math.sqrt(sum(x * x for x in a)) * math.sqrt(sum(y * y for y in b))
    return dot / norm if norm else 0.0


def embed(model, texts, cache_path, post=None):
    """Vectors for texts, cached by model and text digest. Returns (vectors, seconds)."""
    post = post or _ollama_embed
    cache = json.loads(cache_path.read_text()) if cache_path.exists() else {}
    keys = [hashlib.sha256(t.encode()).hexdigest() for t in texts]
    missing = [(k, t) for k, t in zip(keys, texts) if k not in cache]
    started = time.monotonic()
    for start in range(0, len(missing), 32):
        batch = missing[start:start + 32]
        for (key, _), vector in zip(batch, post(model, [t for _, t in batch])):
            cache[key] = vector
    seconds = time.monotonic() - started
    if missing:
        cache_path.write_text(json.dumps(cache))
    return [cache[k] for k in keys], seconds


def _ollama_embed(model, texts):
    body = json.dumps({"model": model, "input": texts}).encode()
    request = urllib.request.Request(f"{OLLAMA}/api/embed", data=body,
                                     headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=600) as response:
        vectors = json.load(response)["embeddings"]
    if len(vectors) != len(texts):
        raise ValueError("embedding count mismatch")
    return vectors


def evaluate(export, rankers, passage_limit=None, context_words=None):
    """Score every ranker; rankers map name -> f(case) -> ranking or None (abstain)."""
    passage_limit = passage_limit or export["passage_limit"]
    context_words = context_words or export["context_words"]
    results = {}
    for name, ranker in rankers.items():
        rows = []
        for case in export["cases"]:
            article = export["articles"][case["article"]]
            ranking = ranker(case)
            sent = [] if ranking is None and case["selected"] is None else select(
                ranking or [], case["selected"], article["passages"], case["question"],
                article["project"], article["page_id"], article["revision_id"],
                passage_limit, context_words, title=case["article"])
            rows.append({"id": case["id"], "kind": case["kind"], "sent": sent,
                         **score(sent, case["relevant"])})
        results[name] = {"summary": summarise(rows), "cases": rows}
    return results


def main(rankings_path, out_dir, models, post=None):
    export = json.loads(Path(rankings_path).read_text())
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    lexical = lambda case: case["lexical_ranking"] or None
    rankers = {"lexical": lexical}
    measurements = {}
    for model in models:
        query_prefix, doc_prefix = PREFIXES.get(model, ("", ""))
        ids, texts = [], []
        for title, article in export["articles"].items():
            for passage in article["passages"]:
                ids.append((title, passage["id"]))
                texts.append(doc_prefix + passage_text(passage))
        cache = out_dir / f"vectors-{model.replace(':', '_').replace('/', '_')}.json"
        vectors, seconds = embed(model, texts, cache, post)
        passage_vectors = dict(zip(ids, vectors))
        questions = [query_prefix + c["question"] for c in export["cases"]]
        query_vectors, query_seconds = embed(model, questions, cache, post)
        dims = len(vectors[0])
        measurements[model] = {
            "dimensions": dims, "passages": len(vectors),
            "embed_seconds_uncached": round(seconds, 2),
            "query_embed_seconds_uncached": round(query_seconds, 2),
            "float32_index_bytes": len(vectors) * dims * 4,
            "int8_index_bytes": len(vectors) * dims,
        }
        similarity = {}
        for case, qv in zip(export["cases"], query_vectors):
            article = export["articles"][case["article"]]
            similarity[case["id"]] = sorted(
                ((cosine(qv, passage_vectors[(case["article"], p["id"])]), p["id"])
                 for p in article["passages"]), key=lambda pair: (-pair[0], pair[1]))

        def semantic(threshold, similarity=similarity):
            def rank(case):
                pairs = similarity[case["id"]]
                return None if pairs[0][0] < threshold else [i for _, i in pairs]
            return rank

        def hybrid(threshold, similarity=similarity):
            def rank(case):
                pairs = similarity[case["id"]]
                if not case["lexical_ranking"] and pairs[0][0] < threshold:
                    return None
                return rrf(case["lexical_ranking"], [i for _, i in pairs])
            return rank

        for threshold in THRESHOLDS:
            rankers[f"semantic[{model}]@{threshold}"] = semantic(threshold)
            rankers[f"hybrid[{model}]@{threshold}"] = hybrid(threshold)
        rankers[f"hybrid[{model}]@lexical-abstain"] = (
            lambda case, rank=hybrid(math.inf): rank(case) if case["lexical_ranking"] else None)
    results = evaluate(export, rankers)
    report = {"measurements": measurements,
              "summaries": {name: r["summary"] for name, r in results.items()},
              "cases": {name: r["cases"] for name, r in results.items()}}
    (out_dir / "rag004-report.json").write_text(json.dumps(report, indent=1) + "\n")
    for name, result in results.items():
        s = result["summary"]
        print(f"{name:45} recall {s['mean_recall_per_mille']:4} all {s['all_found_per_mille']:4} "
              f"prec {s['mean_precision_per_mille']:4} off-topic {s['off_topic_answers']}")
    print(json.dumps(measurements, indent=1))
    return report


if __name__ == "__main__":
    if len(sys.argv) < 4:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2], sys.argv[3:])
