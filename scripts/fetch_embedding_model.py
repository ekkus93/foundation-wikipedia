"""Fetch the embedding model the apps bundle (ADR 0010) and verify it.

all-MiniLM-L6-v2 (sentence-transformers, Apache-2.0) as GGUF F16, the exact
file of the Ollama library model `all-minilm`, fetched by digest and checked
against the pinned SHA-256. An existing file with the right digest is kept.

Usage: python3 scripts/fetch_embedding_model.py [OUT_PATH]
Default OUT_PATH: models/all-minilm.gguf (git-ignored).
"""

import hashlib
import os
import sys
import tempfile
import urllib.request
from pathlib import Path

SHA256 = "797b70c4edf85907fe0a49eb85811256f65fa0f7bf52166b147fd16be2be4662"
URL = f"https://registry.ollama.ai/v2/library/all-minilm/blobs/sha256:{SHA256}"
USER_AGENT = "FoundationLibrary/0.1 (+https://github.com/ekkus93/foundation-wikipedia)"
MAX_BYTES = 64 * 1024 * 1024
DEFAULT = Path(__file__).resolve().parents[1] / "models" / "all-minilm.gguf"


def digest(path):
    hasher = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def fetch(out, opener=urllib.request.urlopen, url=None, sha256=None, max_bytes=None):
    # Defaults are read at call time, so tests can patch the module values.
    url, sha256 = url or URL, sha256 or SHA256
    max_bytes = max_bytes or MAX_BYTES
    out = Path(out)
    if out.is_file() and digest(out) == sha256:
        return out
    out.parent.mkdir(parents=True, exist_ok=True)
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    fd, tmp = tempfile.mkstemp(dir=out.parent, prefix=".model-")
    try:
        hasher, total = hashlib.sha256(), 0
        with os.fdopen(fd, "wb") as handle, opener(request, timeout=300) as response:
            for chunk in iter(lambda: response.read(1 << 20), b""):
                total += len(chunk)
                if total > max_bytes:
                    raise ValueError("model download too large")
                hasher.update(chunk)
                handle.write(chunk)
        if hasher.hexdigest() != sha256:
            raise ValueError(f"model digest mismatch: {hasher.hexdigest()}")
        os.chmod(tmp, 0o644)
        os.replace(tmp, out)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise
    return out


if __name__ == "__main__":
    print(fetch(sys.argv[1] if len(sys.argv) > 1 else DEFAULT))
