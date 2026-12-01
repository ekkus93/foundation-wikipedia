import hashlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import fetch_embedding_model as f


class FakeResponse(io.BytesIO):
    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


class FetchModelTests(unittest.TestCase):
    def test_a_download_with_the_pinned_digest_is_saved(self):
        body = b"GGUF model bytes"
        seen = []

        def opener(request, timeout):
            seen.append((request.full_url, request.get_header("User-agent")))
            return FakeResponse(body)

        with tempfile.TemporaryDirectory() as out, \
                mock.patch.object(f, "SHA256", hashlib.sha256(body).hexdigest()):
            path = f.fetch(Path(out) / "m.gguf", opener)
            self.assertEqual(body, path.read_bytes())
            # Present and correct: not fetched again.
            f.fetch(path, opener)
        self.assertEqual(1, len(seen))
        self.assertEqual(f.USER_AGENT, seen[0][1])

    def test_a_wrong_download_leaves_nothing_behind(self):
        with tempfile.TemporaryDirectory() as out:
            with self.assertRaises(ValueError):
                f.fetch(Path(out) / "m.gguf", lambda request, timeout: FakeResponse(b"tampered"))
            self.assertEqual([], list(Path(out).iterdir()))


if __name__ == "__main__":
    unittest.main()
