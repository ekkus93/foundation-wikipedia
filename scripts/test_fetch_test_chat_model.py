import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import fetch_test_chat_model as t
from test_fetch_embedding_model import FakeResponse


class FetchTestChatModelTests(unittest.TestCase):
    def test_it_fetches_its_own_pinned_file_not_the_embedding_model(self):
        body = b"tiny GGUF"
        seen = []

        def opener(request, timeout):
            seen.append(request.full_url)
            return FakeResponse(body)

        with tempfile.TemporaryDirectory() as out, \
                mock.patch.object(t, "SHA256", hashlib.sha256(body).hexdigest()):
            path = t.fetch_test_model(Path(out) / "stories.gguf", opener)
            self.assertEqual(body, path.read_bytes())
        self.assertEqual([t.URL], seen)
        self.assertIn("/resolve/479896ec924af6d40fd419ab8f4d1eb2101de00d/", t.URL)

    def test_a_file_larger_than_the_limit_is_refused(self):
        big = b"x" * (t.MAX_BYTES + 1)
        with tempfile.TemporaryDirectory() as out:
            with self.assertRaises(ValueError):
                t.fetch_test_model(Path(out) / "s.gguf", lambda r, timeout: FakeResponse(big))
            self.assertEqual([], list(Path(out).iterdir()))


if __name__ == "__main__":
    unittest.main()
