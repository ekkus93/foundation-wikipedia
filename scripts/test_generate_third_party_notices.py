"""The shipped third-party notices cover what the apps are built from."""
import json
import re
import tomllib
import unittest
from pathlib import Path

import generate_third_party_notices as notices

ROOT = Path(__file__).resolve().parents[1]


def listed():
    """`name version` of every component the committed notices file lists."""
    text = notices.NOTICES.read_text(encoding="utf-8")
    return set(re.findall(r"^\* (\S+ \S+) \(", text, re.MULTILINE))


class NoticesCoverageTests(unittest.TestCase):
    def test_every_locked_rust_crate_is_listed(self):
        for lock in ("Cargo.lock", "desktop/src-tauri/Cargo.lock"):
            packages = tomllib.loads((ROOT / lock).read_text(encoding="utf-8"))["package"]
            # Crates with a registry source, and the vendored llama.cpp binding.
            wanted = {
                f"{p['name']} {p['version']}"
                for p in packages
                if "source" in p or p["name"] == "llama-cpp-sys-2"
            }
            self.assertEqual(sorted(wanted - listed()), [], lock)

    def test_every_android_runtime_library_is_listed(self):
        wanted = set()
        for line in notices.ANDROID_LIST.read_text(encoding="utf-8").split():
            group, artifact, version = line.split(":")
            wanted.add(f"{group}:{artifact} {version}")
        self.assertIn("net.java.dev.jna:jna 5.17.0", wanted)
        self.assertEqual(sorted(wanted - listed()), [])

    def test_direct_desktop_npm_dependencies_are_listed(self):
        package = json.loads((ROOT / "desktop/package.json").read_text(encoding="utf-8"))
        wanted = {f"{n} {v}" for n, v in package["dependencies"].items()}
        self.assertEqual(sorted(wanted - listed()), [])

    def test_bundled_native_code_models_and_fonts_have_their_notices(self):
        text = notices.NOTICES.read_text(encoding="utf-8")
        for needed in (
            "Copyright (c) 2023-2026 The ggml authors",
            "all-MiniLM-L6-v2",
            "Niels Lohmann",
            "libffi",
            "The Literata Project Authors",
            "The Inter Project Authors",
            "The STIX Fonts Project Authors",
            "Apache License",
            "Mozilla Public License Version 2.0",
            "SIL OPEN FONT LICENSE Version 1.1",
        ):
            self.assertIn(needed, text)


class GeneratorTests(unittest.TestCase):
    def test_the_apps_own_licence_is_shown_first(self):
        text = notices.NOTICES.read_text(encoding="utf-8")
        own = text.index("This app's own code is available under the Apache License, Version 2.0 [1]")
        self.assertLess(own, text.index("Native code\n"))
        self.assertIn(notices.read(notices.ROOT / "LICENSE").strip()[:60], text)

    def test_a_dual_licensed_crate_without_a_file_elects_apache(self):
        self.assertEqual(notices.elect("MIT OR Apache-2.0"), ["Apache-2.0"])
        self.assertEqual(notices.elect("MIT/Apache-2.0"), ["Apache-2.0"])
        self.assertEqual(notices.elect("MIT"), ["MIT"])
        self.assertEqual(notices.elect("MPL-2.0"), ["MPL-2.0"])

    def test_an_unknown_licence_without_a_file_fails(self):
        with self.assertRaises(ValueError):
            notices.elect("GPL-3.0-only")

    def test_an_android_library_of_an_unreviewed_group_fails(self):
        with self.assertRaises(ValueError):
            notices.android_license("com.example", "thing")

    def test_identical_licence_texts_are_printed_once(self):
        texts = notices.Texts()
        self.assertEqual(texts.add("Same text\r\n"), texts.add("Same text  \n\n"))
        self.assertEqual(len(texts.items), 1)


if __name__ == "__main__":
    unittest.main()
