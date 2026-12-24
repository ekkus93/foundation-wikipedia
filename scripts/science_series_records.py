#!/usr/bin/env python3
"""Per-series-member records for the core-science series (REM-013.1).

Reads the committed series receipts in data/science-series/enwiki-20261101/
and writes, or with --check verifies, records that are derived from them:

  members   For each subject, <subject>/members.tsv: one row per series member
            (pack definition) with its dump member and that member's SHA-256,
            the definition's SHA-256, its title count, the titles excluded by
            hand, and the SHA-256 of its sorted page-ID list. Also
            coverage.json: per-subject selection, coverage and fan-out.

  v2-packs  v2-packs.tsv from the logs of the conversions that produced the
            official version 2 article packs (`wiki-pack convert-v2` or
            `wiki-pack add-image-map`); one row per article pack.

  notices   <subject>/notices.tsv from a build card's job folders: every
            notice each series member's job reported, with its kind and
            reason. Needs the build card's jobs/ folder.

Every output is plain text with LF line endings and is fully determined by
its inputs, so a rebuild is byte-identical.
"""

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

DEFAULT_ROOT = Path(__file__).resolve().parents[1] / "data" / "science-series" / "enwiki-20261101"
SUBJECTS = ("maths", "physics", "cs", "biology", "chemistry", "earthspace")
INVENTORY_NAME = "enwiki-2026-11-01.SHA256SUMS"

MEMBER_COLUMNS = (
    "pack_id",
    "member",
    "member_sha256",
    "definition_sha256",
    "titles",
    "excluded_by_hand",
    "built_from",
    "page_ids_sha256",
    "first_page_id",
    "last_page_id",
)
V2_COLUMNS = ("pack_id", "bucket", "format", "bytes", "articles", "identity_sha256")
NOTICE_COLUMNS = ("pack_id", "job_state", "source", "kind", "subject", "reason")

ARTICLE_LEFT_OUT = ": article left out: "
IMAGE_LEFT_OUT = re.compile(r"^(?P<article>.+): (?P<file>(?:File|Image):.+?) left out: (?P<reason>.+)$")
KEPT_AS = re.compile(r"^(?P<file>(?:File|Image):.+?): (?P<reason>kept as .+)$")
RENAMED = re.compile(r'^(?P<title>.+?): (?P<reason>renamed since the dump to ".+"; packed under its dump title)$')
V2_LINE = re.compile(
    r"^(?P<pack>enwiki-[a-z]+-\d+) (?P<bucket>enwiki/[a-z]+/\d+) (?P<format>v\d+) "
    r"(?P<bytes>\d+) bytes, (?P<articles>\d+) articles,(?: \d+ images,)? (?P<digest>[0-9a-f]{64})$"
)


class RecordError(ValueError):
    pass


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def tsv(columns, rows):
    lines = ["\t".join(columns)]
    for row in rows:
        cells = [str(row[column]) for column in columns]
        for cell in cells:
            if "\t" in cell or "\n" in cell or "\r" in cell:
                raise RecordError(f"cell holds a tab or line break: {cell!r}")
        lines.append("\t".join(cells))
    return "\n".join(lines) + "\n"


def read_inventory(root):
    members = {}
    for line in (root / INVENTORY_NAME).read_text(encoding="utf-8").splitlines():
        digest, name = line.split()
        members[name] = digest
    return members


def read_manifest(root, subject):
    paths = sorted((root / subject).glob("*.pages.tsv"))
    if len(paths) != 1:
        raise RecordError(f"{subject}: expected one page-ID manifest, found {len(paths)}")
    raw = paths[0].read_bytes()
    pages = {}
    for line in raw.decode("utf-8").split("\n"):
        if not line:
            continue
        page_id, title = line.split("\t", 1)
        page_id = int(page_id)
        if page_id in pages:
            raise RecordError(f"{subject}: page {page_id} listed twice")
        pages[page_id] = title
    return paths[0], raw, pages


def read_definitions(root, subject):
    pattern = re.compile(rf"enwiki-{re.escape(subject)}-\d+\.json")
    folder = root / subject / "definitions"
    found = []
    for path in sorted(folder.iterdir()):
        if pattern.fullmatch(path.name):
            raw = path.read_bytes()
            found.append((path.name, raw, json.loads(raw)))
    return found


def page_ids_digest(page_ids):
    return sha256_bytes("".join(f"{page_id}\n" for page_id in sorted(page_ids)).encode("ascii"))


def subject_records(root, subject, inventory):
    path, raw_manifest, pages = read_manifest(root, subject)
    by_title = {}
    for page_id, title in pages.items():
        if title in by_title:
            raise RecordError(f"{subject}: title {title!r} listed twice")
        by_title[title] = page_id
    series = json.loads((root / subject / "definitions" / "series.json").read_text(encoding="utf-8"))
    if series["manifest_sha256"] != sha256_bytes(raw_manifest):
        raise RecordError(f"{subject}: manifest does not match its series record")
    in_series = {entry["definition"]: entry for entry in series["packs"]}

    rows, packed_ids, excluded_ids = [], set(), set()
    per_member = {}
    for name, raw, definition in read_definitions(root, subject):
        source = definition["source"]
        member = source["member"]
        if inventory.get(member) != source["member_sha256"]:
            raise RecordError(f"{name}: member {member} is not pinned by the inventory")
        entry = in_series.get(name)
        if entry is None or entry["definition_sha256"] != sha256_bytes(raw):
            raise RecordError(f"{name}: not recorded as is in series.json")
        include = definition["include"]
        exclude = set(definition["exclude"])
        if not exclude <= set(include):
            raise RecordError(f"{name}: excludes a title it does not include")
        ids = []
        for title in include:
            if title not in by_title:
                raise RecordError(f"{name}: {title!r} is not in the manifest")
            ids.append(by_title[title])
        built = [by_title[title] for title in include if title not in exclude]
        if entry["articles"] != len(built):
            raise RecordError(f"{name}: series.json says {entry['articles']} articles, not {len(built)}")
        overlap = packed_ids & set(ids)
        if overlap:
            raise RecordError(f"{name}: page {min(overlap)} is in two definitions")
        packed_ids.update(ids)
        excluded_ids.update(by_title[title] for title in exclude)
        per_member[member] = per_member.get(member, 0) + 1
        rows.append(
            {
                "pack_id": definition["pack_id"],
                "member": member,
                "member_sha256": source["member_sha256"],
                "definition_sha256": sha256_bytes(raw),
                "titles": len(include),
                "excluded_by_hand": len(exclude),
                "built_from": len(built),
                "page_ids_sha256": page_ids_digest(built),
                "first_page_id": min(built) if built else "",
                "last_page_id": max(built) if built else "",
            }
        )

    outside = {entry["page_id"] for entry in series["outside_every_member"]}
    if outside & packed_ids:
        raise RecordError(f"{subject}: a page outside every member is in a definition")
    removed = sorted(set(pages) - packed_ids - outside)
    attempted = packed_ids - excluded_ids
    coverage = {
        "manifest": path.name,
        "manifest_sha256": series["manifest_sha256"],
        "selected_pages": len(pages),
        "outside_every_member": len(outside),
        "removed_from_definitions_by_hand": [{"page_id": page_id, "title": pages[page_id]} for page_id in removed],
        "in_definitions": len(packed_ids),
        "excluded_by_hand": [
            {"page_id": page_id, "title": pages[page_id]} for page_id in sorted(excluded_ids)
        ],
        "built_from": len(attempted),
        "built_from_page_ids_sha256": page_ids_digest(attempted),
        "series_members": len(rows),
        "dump_members_used": len(per_member),
        "series_members_per_dump_member": dict(sorted(per_member.items())),
    }
    return tsv(MEMBER_COLUMNS, rows), coverage


def members_outputs(root):
    inventory = read_inventory(root)
    outputs, coverage = {}, {}
    for subject in SUBJECTS:
        text, coverage[subject] = subject_records(root, subject, inventory)
        outputs[root / subject / "members.tsv"] = text
    summary = {
        "generation": "2026-11-01",
        "inventory": INVENTORY_NAME,
        "inventory_sha256": sha256_bytes((root / INVENTORY_NAME).read_bytes()),
        "subjects": coverage,
    }
    outputs[root / "coverage.json"] = json.dumps(summary, indent=2, ensure_ascii=False, sort_keys=False) + "\n"
    return outputs


def parse_v2_logs(paths):
    rows = {}
    for path in paths:
        for line in Path(path).read_text(encoding="utf-8").splitlines():
            match = V2_LINE.match(line.strip())
            if not match:
                continue
            pack = match["pack"]
            row = {
                "pack_id": pack,
                "bucket": match["bucket"],
                "format": match["format"],
                "bytes": int(match["bytes"]),
                "articles": int(match["articles"]),
                "identity_sha256": match["digest"],
            }
            if pack in rows and rows[pack] != row:
                raise RecordError(f"{pack}: two different records")
            rows[pack] = row
    if not rows:
        raise RecordError("no article-pack lines found")

    def order(pack):
        subject, number = pack.rsplit("-", 1)
        subject = subject.split("-", 1)[1]
        return (SUBJECTS.index(subject) if subject in SUBJECTS else len(SUBJECTS), subject, int(number))

    return tsv(V2_COLUMNS, [rows[pack] for pack in sorted(rows, key=order)])


def classify_notice(notice):
    """Split one build-report notice into (kind, subject, reason)."""
    if ARTICLE_LEFT_OUT in notice:
        title, reason = notice.rsplit(ARTICLE_LEFT_OUT, 1)
        return "article left out", title, reason
    match = IMAGE_LEFT_OUT.match(notice)
    if match:
        return "image left out", f"{match['article']}: {match['file']}", match["reason"]
    match = KEPT_AS.match(notice)
    if match:
        return "image kept as rendering", match["file"], match["reason"]
    match = RENAMED.match(notice)
    if match:
        return "article renamed", match["title"], match["reason"]
    return "other", "", notice


def job_notices(job_dir):
    """The job's state and the notices of its last successful report."""
    record = json.loads((job_dir / "job.json").read_text(encoding="utf-8"))
    state = record.get("state", "")
    report = record.get("report") or record.get("built")
    if report is None:
        log = job_dir / "log.jsonl"
        if log.exists():
            for line in log.read_text(encoding="utf-8").splitlines():
                try:
                    entry = json.loads(line)
                except ValueError:
                    continue
                if entry.get("event") == "succeeded":
                    report = (entry.get("detail") or {}).get("report")
    if report is None:
        return state, None
    notices = report.get("notices")
    if not isinstance(notices, list) or not all(isinstance(n, str) for n in notices):
        raise RecordError(f"{job_dir.name}: report notices are not a list of strings")
    return state, notices


RUN_OUTPUT = re.compile(r"\.run-?(\d*)\.out$")
WRITING = "Writing and verifying the pack"


def console_notices(jobs, pack):
    """Notices printed by the member's last successful run, from its saved console output."""
    runs = []
    for path in Path(jobs).glob(f"{pack}.run*.out"):
        match = RUN_OUTPUT.search(path.name)
        if match:
            runs.append((int(match[1] or 1), path))
    for _, path in sorted(runs, reverse=True):
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        wrote = [i for i, line in enumerate(lines) if line.startswith("Wrote ")]
        if not wrote:
            continue
        end = wrote[-1]
        start = max((i for i in range(end) if lines[i].startswith(WRITING)), default=None)
        if start is None:
            raise RecordError(f"{path.name}: a pack was written without the notice block before it")
        return [line for line in lines[start + 1 : end] if line.strip()]
    return None


def driver_log_notices(jobs, subject, pack):
    """Articles the driver log records as left out, if it records the member as built.

    The driver log does not record image notices, so these receipts are partial.
    """
    log = Path(jobs).parent / f"build-{subject}.log"
    if not log.exists():
        return None
    built, notices = False, []
    prefix = f"{pack}: "
    for line in log.read_text(encoding="utf-8", errors="replace").splitlines():
        parts = line.split(" ", 2)
        if len(parts) < 3:
            continue
        rest = parts[2]
        if rest.startswith(f"{pack} built in "):
            built = True
        elif rest.startswith(prefix) and ARTICLE_LEFT_OUT in rest:
            notices.append(rest[len(prefix) :])
    return notices if built else None


def member_notices(jobs, subject, pack):
    """(job state, source, notices) from the best record left for one member, or None."""
    job_dir = Path(jobs) / pack
    if (job_dir / "job.json").exists():
        state, notices = job_notices(job_dir)
        if notices is not None:
            return state, "job record", notices
    notices = console_notices(jobs, pack)
    if notices is not None:
        return "succeeded", "console output", notices
    notices = driver_log_notices(jobs, subject, pack)
    if notices is not None:
        return "succeeded", "driver log (articles only)", notices
    return None


def notices_output(root, jobs, subject):
    rows, missing = [], []
    for name, _, definition in read_definitions(root, subject):
        pack = definition["pack_id"]
        found = member_notices(jobs, subject, pack)
        if found is None:
            missing.append(pack)
            continue
        state, source, notices = found
        for notice in notices:
            kind, what, reason = classify_notice(notice)
            rows.append(
                {
                    "pack_id": pack,
                    "job_state": state,
                    "source": source,
                    "kind": kind,
                    "subject": " ".join(what.split()),
                    "reason": " ".join(reason.split()),
                }
            )
    return tsv(NOTICE_COLUMNS, rows), missing


def write_or_check(outputs, check):
    stale = []
    for path, text in outputs.items():
        data = text.encode("utf-8")
        if check:
            if not path.exists() or path.read_bytes() != data:
                stale.append(path)
        else:
            path.write_bytes(data)
    return stale


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    sub = parser.add_subparsers(dest="command", required=True)
    members = sub.add_parser("members")
    members.add_argument("--check", action="store_true")
    v2 = sub.add_parser("v2-packs")
    v2.add_argument("logs", nargs="+")
    v2.add_argument("--check", action="store_true")
    notices = sub.add_parser("notices")
    notices.add_argument("--jobs", required=True, type=Path)
    notices.add_argument("--subject", required=True, choices=SUBJECTS)
    notices.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    try:
        if args.command == "members":
            outputs = members_outputs(args.root)
        elif args.command == "v2-packs":
            outputs = {args.root / "v2-packs.tsv": parse_v2_logs(args.logs)}
        else:
            text, missing = notices_output(args.root, args.jobs, args.subject)
            if missing:
                print(f"no job report for: {', '.join(missing)}", file=sys.stderr)
                return 2
            outputs = {args.root / args.subject / "notices.tsv": text}
    except (RecordError, OSError, KeyError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    stale = write_or_check(outputs, args.check)
    for path in stale:
        print(f"out of date: {path}", file=sys.stderr)
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main())
