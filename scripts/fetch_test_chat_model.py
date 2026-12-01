"""Fetch the tiny chat model the on-device runtime tests run (LOCAL-002).

stories260K (Andrej Karpathy's llama2.c TinyStories model, MIT) as GGUF F32,
the copy llama.cpp's own tests use, at a fixed repository commit and checked
against the pinned SHA-256. It only exercises the runtime (prompt reading,
streaming, stopping); it is not a model the apps offer.

Usage: python3 scripts/fetch_test_chat_model.py [OUT_PATH]
Default OUT_PATH: models/test-stories260K.gguf (git-ignored).
"""

import sys
from pathlib import Path

from fetch_embedding_model import fetch

SHA256 = "270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d"
URL = (
    "https://huggingface.co/ggml-org/test-model-stories260K/resolve/"
    "479896ec924af6d40fd419ab8f4d1eb2101de00d/stories260K-f32.gguf"
)
MAX_BYTES = 4 * 1024 * 1024
DEFAULT = Path(__file__).resolve().parents[1] / "models" / "test-stories260K.gguf"


def fetch_test_model(out, opener=None):
    kwargs = {} if opener is None else {"opener": opener}
    return fetch(out, url=URL, sha256=SHA256, max_bytes=MAX_BYTES, **kwargs)


if __name__ == "__main__":
    print(fetch_test_model(sys.argv[1] if len(sys.argv) > 1 else DEFAULT))
