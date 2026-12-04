import hashlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import fetch_rag_corpus as f


class FakeResponse(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def opener_for(responses, seen):
    def opener(request, timeout):
        seen.append((request.full_url, request.get_header("User-agent")))
        return FakeResponse(responses[request.full_url])
    return opener


def revision_body(title, page_id=7, revid=99, ns=0):
    return json.dumps({"query": {"pages": [{
        "pageid": page_id, "ns": ns, "title": title,
        "revisions": [{"revid": revid, "timestamp": "2026-11-01T00:00:00Z"}]}]}}).encode()


class FetchTests(unittest.TestCase):
    def test_saves_the_exact_parse_response_with_a_matching_sidecar(self):
        parse = json.dumps({"parse": {"revid": 99, "text": "<p>x</p>"}}).encode()
        responses = {f.revision_url("Speed of light"): revision_body("Speed of light"),
                     f.parse_url(99): parse}
        seen = []
        with tempfile.TemporaryDirectory() as out:
            saved = f.fetch(["Speed of light"], out, opener_for(responses, seen),
                            today="2026-11-30", pause=0, compress=lambda body: b"Z" + body)
            self.assertEqual([Path(out) / "speed-of-light-99.parse.json.zst"], saved)
            self.assertEqual(b"Z" + parse, saved[0].read_bytes())
            sidecar = json.loads(Path(str(saved[0]) + f.SUFFIX).read_text())
            self.assertEqual(hashlib.sha256(b"Z" + parse).hexdigest(), sidecar["sha256"])
            self.assertEqual(hashlib.sha256(parse).hexdigest(), sidecar["content_sha256"])
            self.assertEqual((7, 99, "enwiki"), (sidecar["page_id"], sidecar["revision_id"], sidecar["project"]))
            self.assertEqual(f.parse_url(99), sidecar["source_url"])
        self.assertTrue(all(agent == f.USER_AGENT for _, agent in seen))

    def test_an_existing_revision_is_kept_and_not_refetched(self):
        with tempfile.TemporaryDirectory() as out:
            kept = Path(out) / "tide-5.parse.json.zst"
            kept.write_bytes(b"old")
            seen = []
            self.assertEqual([kept], f.fetch(["Tide"], out, opener_for({}, seen), pause=0))
            self.assertEqual([], seen)

    def test_redirects_missing_pages_and_wrong_revisions_are_refused(self):
        cases = [
            {f.revision_url("Light"): revision_body("Light speed")},
            {f.revision_url("Light"): revision_body("Light", ns=4)},
            {f.revision_url("Light"): revision_body("Light"),
             f.parse_url(99): json.dumps({"parse": {"revid": 98}}).encode()},
        ]
        for responses in cases:
            with tempfile.TemporaryDirectory() as out:
                with self.assertRaises(ValueError):
                    f.fetch(["Light"], out, opener_for(responses, []), pause=0, compress=bytes)
                self.assertEqual([], list(Path(out).iterdir()))

    def test_titles_file_ignores_comments_and_rejects_duplicates(self):
        self.assertEqual(["Tide", "Pi"], f.read_titles("# physics\nTide\n\nPi\n"))
        with self.assertRaises(ValueError):
            f.read_titles("Tide\nTide\n")
        self.assertEqual("newton-s-laws-of-motion", f.slug("Newton's laws of motion"))
        self.assertEqual("гипотенуза", f.slug("Гипотенуза"))
        self.assertEqual("潮汐", f.slug("潮汐"))
        with self.assertRaises(ValueError):
            f.slug("?!_")

    def test_other_wikipedias_are_fetched_from_their_own_host(self):
        self.assertEqual("https://ru.wikipedia.org/w/api.php", f.api("ruwiki"))
        self.assertEqual("https://zh-yue.wikipedia.org/w/api.php", f.api("zh_yuewiki"))
        for bad in ("commonswiki", "en.wikipedia.org", "enwiki/../x", "wiki", "EnWiki"):
            with self.assertRaises(ValueError):
                f.api(bad)
        parse = json.dumps({"parse": {"revid": 99, "text": "<p>x</p>"}}).encode()
        responses = {f.revision_url("Гипотенуза", "ruwiki"): revision_body("Гипотенуза"),
                     f.parse_url(99, "ruwiki"): parse}
        seen = []
        with tempfile.TemporaryDirectory() as out:
            saved = f.fetch(["Гипотенуза"], out, opener_for(responses, seen), pause=0,
                            compress=bytes, project="ruwiki", purpose="QA-003 matrix.")
            sidecar = json.loads(Path(str(saved[0]) + f.SUFFIX).read_text())
            self.assertEqual("ruwiki", sidecar["project"])
            self.assertTrue(sidecar["source_url"].startswith("https://ru.wikipedia.org/"))
            self.assertTrue(sidecar["description"].endswith("QA-003 matrix."))
        self.assertTrue(all(url.startswith("https://ru.wikipedia.org/") for url, _ in seen))


if __name__ == "__main__":
    unittest.main()
