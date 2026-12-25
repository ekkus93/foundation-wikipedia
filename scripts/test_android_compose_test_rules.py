"""Guard: the Compose screen tests on a device use the v2 test rules.

The rules in `androidx.compose.ui.test.junit4` run the app's coroutines on an
unconfined test dispatcher: a screen effect that returns from
`withContext(Dispatchers.IO)` carries on on the I/O thread, writes its state
and sends the snapshot notifications from there. The app itself always carries
on on the main thread. The difference crashed screen tests at random on the
emulator (2026-12-24: "Detected multithreaded access to
SnapshotStateObserver" and an ArrayIndexOutOfBoundsException in the slot
table). The rules in `junit4.v2` queue the continuation for the main thread.

The JVM (Robolectric) screen tests under `android/app/src/test` still use the
old rules: none has failed this way, and several rely on effects running at
once.
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = [ROOT / "android/app/src/androidTest"]
UNCONFINED = re.compile(
    r"androidx\.compose\.ui\.test\.(?:junit4\.)?"
    r"(create(?:Android|Empty)?ComposeRule|run(?:Android)?ComposeUiTest)\b"
)


def offending(source):
    """Names of the unconfined-dispatcher test entry points a file uses."""
    return UNCONFINED.findall(source)


class AndroidComposeTestRuleTests(unittest.TestCase):
    def test_screen_tests_use_the_v2_rules(self):
        files = [path for root in SOURCES for path in sorted(root.rglob("*.kt"))]
        self.assertTrue(files)
        for path in files:
            with self.subTest(path=str(path.relative_to(ROOT))):
                self.assertEqual(offending(path.read_text(encoding="utf-8")), [])

    def test_detector(self):
        self.assertEqual(
            offending("import androidx.compose.ui.test.junit4.createComposeRule"),
            ["createComposeRule"],
        )
        self.assertEqual(
            offending("import androidx.compose.ui.test.runComposeUiTest"),
            ["runComposeUiTest"],
        )
        self.assertEqual(
            offending("import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule"),
            [],
        )


if __name__ == "__main__":
    unittest.main()
