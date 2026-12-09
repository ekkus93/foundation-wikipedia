import json
import tempfile
import unittest
from pathlib import Path

import rag004_semantic_eval as r


def passage(block_id, words, text="x"):
    return {"id": block_id, "headings": [], "text": text, "words": words}


PASSAGES = [passage("a", 400), passage("b", 600), passage("c", 300), passage("d", 100)]


def pick(ranking, selected=None, limit=6, words=900):
    return r.select(ranking, selected, PASSAGES, "q", "enwiki", 1, 2, limit, words)


class SelectTests(unittest.TestCase):
    def test_follows_the_ranking_within_the_word_budget_skipping_what_does_not_fit(self):
        # b (600) no longer fits after a (400); c and d still do.
        self.assertEqual(["a", "c", "d"], pick(["a", "b", "c", "d"]))

    def test_a_selected_passage_comes_first_and_is_not_repeated(self):
        self.assertEqual(["c", "a", "d"], pick(["a", "c", "d"], selected="c"))

    def test_reference_lists_are_skipped_unless_selected(self):
        passages = PASSAGES + [{"id": "r", "headings": [" See Also "], "text": "x", "words": 10}]
        sent = r.select(["r", "d"], None, passages, "q", "enwiki", 1, 2, 6, 900, title="T")
        self.assertEqual(["d"], sent)
        sent = r.select(["d"], "r", passages, "q", "enwiki", 1, 2, 6, 900, title="T")
        self.assertEqual(["r", "d"], sent)

    def test_the_passage_limit_applies(self):
        self.assertEqual(["d", "c"], pick(["d", "c", "a"], limit=2))


class ScoreTests(unittest.TestCase):
    def test_scores_and_summary(self):
        rows = [
            {"id": "1", "kind": "factual", "sent": ["a", "b"], **r.score(["a", "b"], ["a"])},
            {"id": "2", "kind": "factual", "sent": ["c"], **r.score(["c"], ["a", "b"])},
            {"id": "3", "kind": "off_topic", "sent": ["c"], **r.score(["c"], [])},
        ]
        summary = r.summarise(rows)
        self.assertEqual(500, summary["mean_recall_per_mille"])
        self.assertEqual(500, summary["all_found_per_mille"])
        self.assertEqual(250, summary["mean_precision_per_mille"])
        self.assertEqual(1, summary["off_topic_answers"])

    def test_reciprocal_rank_fusion_rewards_agreement(self):
        self.assertEqual(["b", "a", "c"], r.rrf(["a", "b"], ["b", "c"]))


class EmbedTests(unittest.TestCase):
    def test_vectors_are_cached_by_text(self):
        calls = []

        def post(model, texts):
            calls.append(list(texts))
            return [[float(len(t))] for t in texts]

        with tempfile.TemporaryDirectory() as out:
            cache = Path(out) / "v.json"
            first, _ = r.embed("m", ["ab", "c"], cache, post)
            again, _ = r.embed("m", ["c", "ab", "new"], cache, post)
        self.assertEqual([[2.0], [1.0]], first)
        self.assertEqual([[1.0], [2.0], [3.0]], again)
        self.assertEqual([["ab", "c"], ["new"]], calls)


class EvaluateTests(unittest.TestCase):
    def test_an_abstaining_ranker_sends_nothing_unless_text_was_selected(self):
        export = {
            "passage_limit": 6, "context_words": 900,
            "articles": {"T": {"project": "enwiki", "page_id": 1, "revision_id": 2,
                               "passages": PASSAGES}},
            "cases": [
                {"id": "x", "kind": "off_topic", "article": "T", "question": "q",
                 "selected": None, "relevant": [], "lexical_ranking": []},
                {"id": "y", "kind": "selection", "article": "T", "question": "q",
                 "selected": "d", "relevant": ["d"], "lexical_ranking": []},
            ],
        }
        result = r.evaluate(export, {"none": lambda case: None})["none"]
        self.assertEqual([[], ["d"]], [row["sent"] for row in result["cases"]])
        self.assertEqual(0, result["summary"]["off_topic_answers"])


class MainTests(unittest.TestCase):
    def test_each_model_is_scored_with_its_own_vectors(self):
        # Regression: rankers once looked up the last model's similarities.
        export = {
            "passage_limit": 1, "context_words": 900,
            "articles": {"T": {"project": "enwiki", "page_id": 1, "revision_id": 2,
                               "passages": [passage("a", 10, "apple"), passage("b", 10, "banana")]}},
            "cases": [{"id": "x", "kind": "factual", "article": "T", "question": "fruit?",
                       "selected": None, "relevant": ["a"], "lexical_ranking": []}],
        }

        def post(model, texts):
            # model "good" puts the question next to "apple", "bad" next to "banana".
            near = "apple" if model == "good" else "banana"
            return [[1.0, 0.0] if (near in t or "fruit" in t) else [0.0, 1.0] for t in texts]

        with tempfile.TemporaryDirectory() as out:
            path = Path(out) / "rankings.json"
            path.write_text(json.dumps(export))
            report = r.main(path, out, ["good", "bad"], post)
        self.assertEqual(1000, report["summaries"]["semantic[good]@0.0"]["mean_recall_per_mille"])
        self.assertEqual(0, report["summaries"]["semantic[bad]@0.0"]["mean_recall_per_mille"])


if __name__ == "__main__":
    unittest.main()
