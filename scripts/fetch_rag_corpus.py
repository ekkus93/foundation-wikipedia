"""Fetch pinned Wikipedia revisions for the RAG-003 evaluation corpus.

For each title, look up the current revision once, then save the exact
Action API parse response for that revision (the same request as the
SRC-003 Hypotenuse fixture) with a provenance sidecar. Existing files are
never overwritten, so a saved revision stays pinned. Responses are stored
zstd-compressed (`.parse.json.zst`, via the `zstd` command); the sidecar's
`sha256` is of the stored file and `content_sha256` of the exact response.

Usage: python3 scripts/fetch_rag_corpus.py TITLES_FILE OUT_DIR
TITLES_FILE has one article title per line; blank lines and # comments
are ignored. Only English Wikipedia is supported.
"""

import datetime
import hashlib
import json
import re
import subprocess
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

API = "https://en.wikipedia.org/w/api.php"
USER_AGENT = "FoundationLibrary/0.1 (+https://github.com/ekkus93/foundation-wikipedia)"
LICENSE = "CC BY-SA 4.0 (Wikipedia article text, contributors of revision history)"
MAX_RESPONSE_BYTES = 8 * 1024 * 1024
SUFFIX = ".provenance.json"


def read_titles(text):
    titles = []
    for line in text.splitlines():
        line = line.strip()
        if line and not line.startswith("#"):
            titles.append(line)
    if len(set(titles)) != len(titles):
        raise ValueError("duplicate title")
    return titles


def slug(title):
    value = re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")
    if not value:
        raise ValueError(f"title has no usable slug: {title!r}")
    return value


def revision_url(title):
    query = urllib.parse.urlencode({
        "format": "json", "formatversion": "2", "action": "query",
        "prop": "revisions", "rvprop": "ids|timestamp", "titles": title,
    })
    return f"{API}?{query}"


def parse_url(revision_id):
    return (f"{API}?format=json&formatversion=2&action=parse&oldid={revision_id}"
            "&prop=text&disableeditsection=1")


def zstd_compress(body):
    return subprocess.run(["zstd", "-q", "-19", "-c"], input=body, capture_output=True,
                          check=True).stdout


def get(url, opener):
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with opener(request, timeout=60) as response:
        body = response.read(MAX_RESPONSE_BYTES + 1)
    if len(body) > MAX_RESPONSE_BYTES:
        raise ValueError(f"response too large: {url}")
    return body


def current_revision(title, opener):
    data = json.loads(get(revision_url(title), opener))
    pages = data.get("query", {}).get("pages", [])
    if len(pages) != 1 or pages[0].get("missing") or pages[0].get("ns") != 0:
        raise ValueError(f"not a single article: {title!r}")
    page = pages[0]
    if page.get("title") != title:
        raise ValueError(f"title changed (redirect?): {title!r} -> {page.get('title')!r}")
    revision = page["revisions"][0]
    return page["pageid"], revision["revid"], revision["timestamp"]


def fetch(titles, out_dir, opener=urllib.request.urlopen, today=None, pause=1.0,
          compress=zstd_compress):
    out_dir = Path(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    today = today or datetime.date.today().isoformat()
    saved = []
    for title in titles:
        existing = sorted(out_dir.glob(f"{slug(title)}-*.parse.json.zst"))
        if existing:
            saved.append(existing[0])
            continue
        page_id, revision_id, timestamp = current_revision(title, opener)
        url = parse_url(revision_id)
        body = get(url, opener)
        parsed = json.loads(body)
        if parsed.get("parse", {}).get("revid") != revision_id:
            raise ValueError(f"parse response is not revision {revision_id}")
        stored = compress(body)
        path = out_dir / f"{slug(title)}-{revision_id}.parse.json.zst"
        path.write_bytes(stored)
        sidecar = {
            "source": "wikimedia",
            "license": LICENSE,
            "sha256": hashlib.sha256(stored).hexdigest(),
            "content_sha256": hashlib.sha256(body).hexdigest(),
            "compression": "zstd",
            "source_url": url,
            "project": "enwiki",
            "page_id": page_id,
            "revision_id": revision_id,
            "title": title,
            "timestamp": timestamp,
            "retrieved": today,
            "description": "Exact Action API parse response for this revision, zstd-compressed. "
                           "RAG-003 article-chat evaluation corpus.",
        }
        Path(str(path) + SUFFIX).write_text(json.dumps(sidecar, indent=2) + "\n", encoding="utf-8")
        saved.append(path)
        time.sleep(pause)
    return saved


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    names = read_titles(Path(sys.argv[1]).read_text(encoding="utf-8"))
    for saved_path in fetch(names, sys.argv[2]):
        print(saved_path)
