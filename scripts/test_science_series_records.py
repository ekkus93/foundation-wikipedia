"""Tests for science_series_records.py and the records it keeps (REM-013.1)."""

import csv
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import science_series_records as records  # noqa: E402

ROOT = records.DEFAULT_ROOT
SCRIPT = Path(__file__).resolve().parent / "science_series_records.py"


def read_tsv(path):
    with path.open(encoding="utf-8", newline="") as handle:
        return list(csv.DictReader(handle, delimiter="\t", quoting=csv.QUOTE_NONE))


class CommittedRecords(unittest.TestCase):
    """The committed records are current and agree with each other."""

    @classmethod
    def setUpClass(cls):
        cls.coverage = json.loads((ROOT / "coverage.json").read_text(encoding="utf-8"))["subjects"]
        cls.builds = {row["subject"]: row for row in read_tsv(ROOT / "builds.tsv")}
        cls.v2 = read_tsv(ROOT / "v2-packs.tsv")

    def test_members_and_coverage_are_up_to_date(self):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "members", "--check"], capture_output=True, text=True
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_members_files_cover_every_definition(self):
        for subject in records.SUBJECTS:
            with self.subTest(subject=subject):
                rows = read_tsv(ROOT / subject / "members.tsv")
                self.assertEqual(len(rows), self.coverage[subject]["series_members"])
                self.assertEqual(
                    sum(int(row["built_from"]) for row in rows), self.coverage[subject]["built_from"]
                )

    def test_every_hand_exclusion_has_a_recorded_reason(self):
        recorded = {int(row["page_id"]) for row in read_tsv(ROOT / "left-out-by-hand.tsv")}
        derived = set()
        for subject in records.SUBJECTS:
            for key in ("excluded_by_hand", "removed_from_definitions_by_hand"):
                derived |= {entry["page_id"] for entry in self.coverage[subject][key]}
        self.assertEqual(recorded, derived)

    def test_selection_minus_notices_equals_the_published_packs(self):
        v2_articles = {}
        for row in self.v2:
            subject = row["pack_id"].split("-")[1]
            v2_articles[subject] = v2_articles.get(subject, 0) + int(row["articles"])
        for subject in records.SUBJECTS:
            with self.subTest(subject=subject):
                build = self.builds[subject]
                coverage = self.coverage[subject]
                self.assertEqual(int(build["jobs_built"]), coverage["series_members"])
                packed = coverage["built_from"] - int(build["left_out_with_notice"])
                self.assertEqual(packed, int(build["articles_packed_v1"]))
                self.assertEqual(packed, v2_articles[subject])

    def test_notice_receipts_cover_every_member_and_match_the_build_totals(self):
        for subject in records.SUBJECTS:
            with self.subTest(subject=subject):
                rows = read_tsv(ROOT / subject / "notices.tsv")
                members = {row["pack_id"] for row in read_tsv(ROOT / subject / "members.tsv")}
                self.assertLessEqual({row["pack_id"] for row in rows}, members)
                self.assertNotIn("other", {row["kind"] for row in rows})
                left_out = sum(row["kind"] == "article left out" for row in rows)
                self.assertEqual(left_out, int(self.builds[subject]["left_out_with_notice"]))

    def test_selection_tables_match_wikimedias_published_sha1(self):
        rows = read_tsv(ROOT / "selection-tables.tsv")
        names = {row["file"] for row in rows}
        for table in ("page", "linktarget", "categorylinks", "redirect"):
            self.assertIn(f"enwiki-20261101-{table}.sql.gz", names)
        for row in rows:
            with self.subTest(table=row["file"]):
                self.assertRegex(row["sha256"], r"^[0-9a-f]{64}$")
                self.assertRegex(row["sha1"], r"^[0-9a-f]{40}$")
                self.assertEqual(row["sha1"], row["sha1_published"])
                self.assertGreater(int(row["bytes"]), 0)

    def test_the_official_v2_set_has_49_article_packs(self):
        counts = {}
        for row in self.v2:
            self.assertEqual(row["format"], "v2")
            counts[row["bucket"].split("/")[1]] = counts.get(row["bucket"].split("/")[1], 0) + 1
        self.assertEqual(
            counts, {"maths": 6, "physics": 4, "cs": 2, "biology": 14, "chemistry": 7, "earthspace": 16}
        )


class NoticeParsing(unittest.TestCase):
    def test_article_notices_keep_colons_in_titles(self):
        self.assertEqual(
            records.classify_notice("Q: Are We Not Men?: article left out: deleted since the dump"),
            ("article left out", "Q: Are We Not Men?", "deleted since the dump"),
        )

    def test_image_notices(self):
        self.assertEqual(
            records.classify_notice("Hypotenuse: File:Big.png left out: too large to download"),
            ("image left out", "Hypotenuse: File:Big.png", "too large to download"),
        )
        self.assertEqual(
            records.classify_notice(
                "File:Flag of Spain.svg: kept as its 500 px rendering, not as a vector"
            ),
            ("image kept as rendering", "File:Flag of Spain.svg", "kept as its 500 px rendering, not as a vector"),
        )

    def test_renamed_article_notices(self):
        self.assertEqual(
            records.classify_notice(
                'ELP3: renamed since the dump to "Elongator complex protein 3"; packed under its dump title'
            ),
            (
                "article renamed",
                "ELP3",
                'renamed since the dump to "Elongator complex protein 3"; packed under its dump title',
            ),
        )

    def test_unknown_notices_are_kept_whole(self):
        self.assertEqual(records.classify_notice("something new"), ("other", "", "something new"))

    def test_a_tab_in_a_cell_is_refused(self):
        with self.assertRaises(records.RecordError):
            records.tsv(("a",), [{"a": "x\ty"}])


class V2Logs(unittest.TestCase):
    def test_parses_both_log_shapes_and_orders_by_subject(self):
        digest = "ab" * 32
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "convert.log"
            log.write_text(
                f"enwiki-cs-02 enwiki/cs/02 v2 10 bytes, 3 articles, {digest}\n"
                f"enwiki-maths-01 enwiki/maths/01 v2 20 bytes, 4 articles, 0 images, {digest}\n"
                "2 packs; duplicate pages 0\n",
                encoding="utf-8",
            )
            text = records.parse_v2_logs([log])
        lines = text.splitlines()
        self.assertEqual(lines[0], "\t".join(records.V2_COLUMNS))
        self.assertTrue(lines[1].startswith("enwiki-maths-01\tenwiki/maths/01\tv2\t20\t4\t"))
        self.assertTrue(lines[2].startswith("enwiki-cs-02\t"))

    def test_conflicting_records_are_refused(self):
        digest = "cd" * 32
        with tempfile.TemporaryDirectory() as folder:
            log = Path(folder) / "convert.log"
            log.write_text(
                f"enwiki-cs-01 enwiki/cs/01 v2 10 bytes, 3 articles, {digest}\n"
                f"enwiki-cs-01 enwiki/cs/01 v2 10 bytes, 4 articles, {digest}\n",
                encoding="utf-8",
            )
            with self.assertRaises(records.RecordError):
                records.parse_v2_logs([log])


def make_root(folder):
    """A one-subject series: two definitions over one member."""
    root = Path(folder) / "root"
    member = "enwiki-2026-11-01-p1p9.xml.bz2"
    member_sha = "11" * 32
    root.mkdir()
    (root / records.INVENTORY_NAME).write_text(f"{member_sha}  {member}\n", encoding="utf-8")
    subject = root / "cs"
    (subject / "definitions").mkdir(parents=True)
    manifest = b"1\tAlpha\n2\tBeta\n3\tGamma\n4\tLate page\n"
    (subject / "cs.pages.tsv").write_bytes(manifest)
    packs = []
    for number, include, exclude in ((1, ["Alpha", "Beta"], ["Beta"]), (2, ["Gamma"], [])):
        definition = {
            "pack_id": f"enwiki-cs-0{number}",
            "source": {"member": member, "member_sha256": member_sha},
            "include": include,
            "exclude": exclude,
        }
        raw = json.dumps(definition).encode()
        name = f"enwiki-cs-0{number}.json"
        (subject / "definitions" / name).write_bytes(raw)
        packs.append(
            {
                "definition": name,
                "definition_sha256": hashlib.sha256(raw).hexdigest(),
                "articles": len(include) - len(exclude),
            }
        )
    series = {
        "manifest_sha256": hashlib.sha256(manifest).hexdigest(),
        "outside_every_member": [{"page_id": 4, "title": "Late page"}],
        "packs": packs,
    }
    (subject / "definitions" / "series.json").write_text(json.dumps(series), encoding="utf-8")
    return root


class SyntheticSeries(unittest.TestCase):
    def test_member_rows_and_coverage(self):
        with tempfile.TemporaryDirectory() as folder:
            root = make_root(folder)
            text, coverage = records.subject_records(root, "cs", records.read_inventory(root))
        rows = [line.split("\t") for line in text.splitlines()[1:]]
        self.assertEqual([row[0] for row in rows], ["enwiki-cs-01", "enwiki-cs-02"])
        self.assertEqual(rows[0][4:7], ["2", "1", "1"])
        self.assertEqual(rows[0][7], hashlib.sha256(b"1\n").hexdigest())
        self.assertEqual(coverage["selected_pages"], 4)
        self.assertEqual(coverage["outside_every_member"], 1)
        self.assertEqual(coverage["in_definitions"], 3)
        self.assertEqual(coverage["excluded_by_hand"], [{"page_id": 2, "title": "Beta"}])
        self.assertEqual(coverage["built_from"], 2)
        self.assertEqual(coverage["removed_from_definitions_by_hand"], [])

    def test_a_definition_changed_since_the_series_record_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = make_root(folder)
            path = root / "cs" / "definitions" / "enwiki-cs-02.json"
            path.write_bytes(path.read_bytes() + b" ")
            with self.assertRaises(records.RecordError):
                records.subject_records(root, "cs", records.read_inventory(root))

    def test_notices_from_job_records_and_logs(self):
        with tempfile.TemporaryDirectory() as folder:
            root = make_root(folder)
            jobs = Path(folder) / "jobs"
            first = jobs / "enwiki-cs-01"
            first.mkdir(parents=True)
            (first / "job.json").write_text(
                json.dumps(
                    {
                        "state": "succeeded",
                        "report": {"notices": ["Alpha: article left out: deleted since the dump"]},
                    }
                ),
                encoding="utf-8",
            )
            second = jobs / "enwiki-cs-02"
            second.mkdir()
            (second / "job.json").write_text(json.dumps({"state": "succeeded", "report": None}))
            (second / "log.jsonl").write_text(
                "not json\n"
                + json.dumps(
                    {
                        "event": "succeeded",
                        "detail": {"report": {"notices": ["File:G.svg: kept as its 500 px rendering"]}},
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            text, missing = records.notices_output(root, jobs, "cs")
            self.assertEqual(missing, [])
            self.assertEqual(
                text.splitlines()[1:],
                [
                    "enwiki-cs-01\tsucceeded\tjob record\tarticle left out\tAlpha\tdeleted since the dump",
                    "enwiki-cs-02\tsucceeded\tjob record\timage kept as rendering\tFile:G.svg\tkept as its 500 px rendering",
                ],
            )
            (second / "log.jsonl").unlink()
            _, missing = records.notices_output(root, jobs, "cs")
            self.assertEqual(missing, ["enwiki-cs-02"])

    def test_notices_fall_back_to_console_output_then_the_driver_log(self):
        with tempfile.TemporaryDirectory() as folder:
            root = make_root(folder)
            jobs = Path(folder) / "card" / "jobs"
            jobs.mkdir(parents=True)
            # cs-01's job folder is gone; a failed run and a later successful one remain.
            (jobs / "enwiki-cs-01.run-100.out").write_text(
                "[1/2] Alpha\nthe build stopped: could not build \"Alpha\"\n", encoding="utf-8"
            )
            (jobs / "enwiki-cs-01.run-99.out").write_text(
                "Writing and verifying the pack\u2026\nStale: article left out: old run\nWrote x.wpack\n",
                encoding="utf-8",
            )
            (jobs / "enwiki-cs-01.run-200.out").write_text(
                "[1/2] Alpha\n[2/2] Beta\nWriting and verifying the pack\u2026\n"
                "Alpha: article left out: deleted since the dump\n"
                "File:G.svg: kept as its 500 px rendering\n"
                "Wrote /card/jobs/enwiki-cs-01/pack.wpack (enwiki-cs-01): 1 articles\n"
                "Pack file 1.0 MB\n",
                encoding="utf-8",
            )
            # cs-02 has only the driver log, which records articles left out but not image notices.
            (jobs.parent / "build-cs.log").write_text(
                "2026-12-08 08:35:52 start: 1 members\n"
                "2026-12-08 09:00:00 enwiki-cs-02: Gamma: article left out: not in the dump\n"
                "2026-12-08 09:18:40 enwiki-cs-02 built in 1347s: 9 articles, 3 images, 100 bytes\n"
                "2026-12-08 09:19:00 enwiki-cs-01: Alpha: article left out: deleted since the dump\n",
                encoding="utf-8",
            )
            text, missing = records.notices_output(root, jobs, "cs")
            self.assertEqual(missing, [])
            self.assertEqual(
                text.splitlines()[1:],
                [
                    "enwiki-cs-01\tsucceeded\tconsole output\tarticle left out\tAlpha\tdeleted since the dump",
                    "enwiki-cs-01\tsucceeded\tconsole output\timage kept as rendering\tFile:G.svg\tkept as its 500 px rendering",
                    "enwiki-cs-02\tsucceeded\tdriver log (articles only)\tarticle left out\tGamma\tnot in the dump",
                ],
            )
            # Members built by hand before the driver kept run.out, run2.out, ... instead.
            for path in jobs.glob("enwiki-cs-01.run-*.out"):
                path.unlink()
            (jobs / "enwiki-cs-01.run.out").write_text("the build stopped\n", encoding="utf-8")
            (jobs / "enwiki-cs-01.run2.out").write_text(
                "Writing and verifying the pack\u2026\nOld: article left out: run two\nWrote a.wpack\n",
                encoding="utf-8",
            )
            (jobs / "enwiki-cs-01.run10.out").write_text(
                "Writing and verifying the pack\u2026\nNew: article left out: run ten\nWrote b.wpack\n",
                encoding="utf-8",
            )
            self.assertEqual(records.console_notices(jobs, "enwiki-cs-01"), ["New: article left out: run ten"])
            # Without a built line in the driver log, the member has no receipt at all.
            (jobs.parent / "build-cs.log").write_text("2026-12-08 08:35:52 start: 1 members\n", encoding="utf-8")
            _, missing = records.notices_output(root, jobs, "cs")
            self.assertEqual(missing, ["enwiki-cs-02"])


if __name__ == "__main__":
    unittest.main()
