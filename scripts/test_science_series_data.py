"""Checks the committed core-science series receipts (REM-013.1).

data/science-series/enwiki-20261101/ holds, for each subject, the page-ID
manifest, the pack definitions and series record the packs were built from,
and the dump inventory they pin. These tests keep that record consistent:
each manifest matches the hash its series records, every definition pins the
committed inventory and one of its members, no pack holds more than 500
titles, every packed title is in its subject's manifest, and no page or
title belongs to two subjects.
"""

import hashlib
import json
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "data" / "science-series" / "enwiki-20261101"
SUBJECTS = ("maths", "physics", "cs", "biology", "chemistry", "earthspace")
INVENTORY = ROOT / "enwiki-2026-11-01.SHA256SUMS"
INVENTORY_SHA256 = "7175bc0a122f1be94b45a4af9441b7581c204a74f937cba11c8b3fe83bca2175"


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def manifest(subject):
    (path,) = (ROOT / subject).glob("*.pages.tsv")
    pages = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        page_id, title = line.split("\t", 1)
        pages[int(page_id)] = title
    return path, pages


def definitions(subject):
    pattern = re.compile(rf"enwiki-{subject}-\d+\.json$")
    folder = ROOT / subject / "definitions"
    return [
        json.loads(path.read_text(encoding="utf-8"))
        for path in sorted(folder.iterdir())
        if pattern.fullmatch(path.name)
    ]


class ScienceSeriesData(unittest.TestCase):
    def test_the_inventory_is_the_pinned_one(self):
        self.assertEqual(sha256(INVENTORY), INVENTORY_SHA256)

    def test_each_manifest_matches_its_series_record(self):
        for subject in SUBJECTS:
            with self.subTest(subject=subject):
                path, _ = manifest(subject)
                series = json.loads((ROOT / subject / "definitions" / "series.json").read_text())
                self.assertEqual(sha256(path), series["manifest_sha256"])
                self.assertEqual(series["inventory_sha256"], INVENTORY_SHA256)
                self.assertEqual(len(series["packs"]), len(definitions(subject)))

    def test_every_definition_pins_a_member_of_the_inventory(self):
        members = {}
        for line in INVENTORY.read_text().splitlines():
            digest, name = line.split()
            members[name] = digest
        for subject in SUBJECTS:
            for definition in definitions(subject):
                with self.subTest(pack=definition["pack_id"]):
                    source = definition["source"]
                    self.assertEqual(source["generation"], "2026-11-01")
                    self.assertEqual(source["inventory_sha256"], INVENTORY_SHA256)
                    self.assertEqual(members.get(source["member"]), source["member_sha256"])
                    self.assertEqual(definition["image_width"], 500)

    def test_packs_hold_at_most_500_titles_all_from_their_manifest(self):
        for subject in SUBJECTS:
            with self.subTest(subject=subject):
                _, pages = manifest(subject)
                titles = set(pages.values())
                packed = []
                for definition in definitions(subject):
                    self.assertLessEqual(len(definition["include"]), 500, definition["pack_id"])
                    packed += definition["include"]
                self.assertEqual(len(packed), len(set(packed)), "a title is in two packs")
                self.assertFalse(set(packed) - titles, "packed titles missing from the manifest")

    def test_no_page_or_title_is_in_two_subjects(self):
        seen_pages, seen_titles = {}, {}
        for subject in SUBJECTS:
            _, pages = manifest(subject)
            for page_id in pages:
                self.assertNotIn(page_id, seen_pages, f"page {page_id} in {subject}")
                seen_pages[page_id] = subject
            for definition in definitions(subject):
                for title in definition["include"]:
                    self.assertNotIn(title, seen_titles, f"{title!r} in {subject}")
                    seen_titles[title] = subject
        self.assertEqual(len(seen_pages), 233_301)
        self.assertEqual(len(seen_titles), 233_230)


if __name__ == "__main__":
    unittest.main()
