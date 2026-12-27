#!/usr/bin/env python3
"""Write the third-party notices both apps ship (REM-019.4).

Run from the repository root after any dependency change:

    python3 scripts/generate_third_party_notices.py

It needs the crates of both Cargo.lock files (`cargo metadata` fetches them),
`npm install` in desktop/, and the list of Android runtime libraries in
android/runtime-dependencies.txt, which the Gradle task
`checkThirdPartyNotices` compares with the resolved release classpath.
The output covers every platform's dependencies, so it can name more than one
build contains. It fails rather than leave a component without a licence text.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
NOTICES = ROOT / "android/app/src/main/assets/third_party_notices.txt"
ANDROID_LIST = ROOT / "android/runtime-dependencies.txt"
MANIFESTS = ("Cargo.toml", "desktop/src-tauri/Cargo.toml")
LLAMA = ROOT / "third_party/llama-cpp-sys-2/llama.cpp"
LICENSE_FILE = re.compile(r"(?i)^(licen[sc]e|copying|copyright|notice|unlicense)")

MIT = """MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

BSD3 = """BSD 3-Clause License

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.
2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.
3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""

LIBFFI = """libffi (linked into JNA's native library, libjnidispatch.so)
Copyright (c) 1996-2024 Anthony Green, Red Hat, Inc and others.
""" + MIT.split("\n", 1)[1]


class Texts:
    """Licence texts, each printed once and referred to by number."""

    def __init__(self):
        self.items = []
        self.numbers = {}

    def add(self, text):
        clean = "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")
        # Copies that differ only in indentation or line wrapping are one text.
        key = " ".join(clean.split())
        if key not in self.numbers:
            self.items.append(clean)
            self.numbers[key] = len(self.items)
        return self.numbers[key]


def elect(expression):
    """The licence used for a component that ships no licence file."""
    for license_id in ("Apache-2.0", "MIT", "MPL-2.0", "BSD-3-Clause"):
        if license_id in re.split(r"[\s()/]+", expression or ""):
            return [license_id]
    raise ValueError(f"no standard text for licence {expression!r}")


def android_license(group, artifact):
    """Licences of the reviewed Android library groups (from their POMs)."""
    if group.startswith(("androidx.", "org.jetbrains")) or group in (
        "com.google.guava",
        "org.jspecify",
    ):
        return "Apache-2.0"
    if (group, artifact) == ("net.java.dev.jna", "jna"):
        return "Apache-2.0"  # offered as LGPL-2.1-or-later OR Apache-2.0
    if group == "org.rustls":
        return "MIT OR Apache-2.0"
    raise ValueError(f"review the licence of {group}:{artifact} and add it here")


def license_files(folder):
    return sorted(
        path for path in folder.iterdir() if path.is_file() and LICENSE_FILE.match(path.name)
    )


def read(path):
    return path.read_text(encoding="utf-8", errors="replace")


def crates():
    """Every external crate of both lockfiles, by (name, version)."""
    found = {}
    for manifest in MANIFESTS:
        output = subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked",
             "--manifest-path", str(ROOT / manifest)],
            text=True,
        )
        for package in json.loads(output)["packages"]:
            if package["source"] is not None or package["name"] == "llama-cpp-sys-2":
                found[package["name"], package["version"]] = package
    return [found[key] for key in sorted(found)]


def npm_packages():
    """The installed production dependency closure of the desktop app."""
    modules = ROOT / "desktop/node_modules"
    pending = list(json.loads(read(ROOT / "desktop/package.json"))["dependencies"])
    found = {}
    while pending:
        name = pending.pop()
        if name in found:
            continue
        folder = modules / name
        found[name] = (json.loads(read(folder / "package.json")), folder)
        pending.extend(found[name][0].get("dependencies", {}))
    return [found[name] for name in sorted(found)]


def build():
    texts = Texts()
    standard = {
        "Apache-2.0": read(ROOT / "LICENSE"),
        "MIT": MIT,
        "BSD-3-Clause": BSD3,
    }
    rust = crates()
    for package in rust:
        if package["license"] == "MPL-2.0":
            files = license_files(Path(package["manifest_path"]).parent)
            if files:
                standard["MPL-2.0"] = read(files[0])
                break

    def refs(files, expression):
        if files:
            return [texts.add(read(path)) for path in files]
        return [texts.add(standard[license_id]) for license_id in elect(expression)]

    def entry(name, version, expression, numbers, extra=""):
        see = ", ".join(f"[{n}]" for n in numbers)
        return f"* {name} {version} ({expression}) {see}{extra}"

    def section(title, lines):
        return [title, "-" * len(title), "", *lines, ""]

    out = [
        "Third-party notices",
        "===================",
        "",
        "Software, models and fonts by others that Foundation Library is built from.",
        "The list covers the Android and desktop apps on every platform. Numbers in",
        "brackets refer to the licence texts at the end.",
        "",
        "Generated by scripts/generate_third_party_notices.py; do not edit.",
        "",
    ]
    out += section("Foundation Library itself", [
        "* This app's own code is available under the Apache License, Version 2.0 "
        f"[{texts.add(standard['Apache-2.0'])}]",
    ])

    lines = []
    lines.append(
        "* llama.cpp, with ggml (MIT, Copyright (c) 2023-2026 The ggml authors) "
        f"[{texts.add(read(LLAMA / 'LICENSE'))}]"
    )
    for path in sorted(LLAMA.glob("vendor/**/LICENSE*")):
        where = path.parent.relative_to(LLAMA)
        lines.append(f"* llama.cpp {where} [{texts.add(read(path))}]")
    lines.append(
        "* nlohmann/json, in llama.cpp (MIT, Copyright (c) 2013-2026 Niels Lohmann) "
        f"[{texts.add(MIT)}]"
    )
    sgemm = read(LLAMA / "ggml/src/ggml-cpu/llamafile/sgemm.cpp")
    notice = [line[3:] for line in sgemm.split("\n\n", 1)[0].splitlines() if line.startswith("//")]
    header = "\n".join(notice).strip()
    if "Permission is hereby granted" not in header:
        raise ValueError("the llamafile sgemm notice moved")
    lines.append(f"* llamafile sgemm, in llama.cpp (MIT) [{texts.add(header)}]")
    zstd = next(p for p in rust if p["name"] == "zstd-sys")
    zstd_license = Path(zstd["manifest_path"]).parent / "zstd/LICENSE"
    lines.append(f"* Zstandard library, in zstd-sys (BSD-3-Clause) [{texts.add(read(zstd_license))}]")
    lines.append(f"* libffi, in JNA (MIT) [{texts.add(LIBFFI)}]")
    lines.append(
        "* The Rust standard library (MIT OR Apache-2.0, The Rust Project developers) "
        f"[{texts.add(standard['Apache-2.0'])}]"
    )
    out += section("Native code", lines)

    lines = [
        "* all-MiniLM-L6-v2 passage embedding model, by sentence-transformers",
        "  (Apache-2.0), bundled as models/all-minilm.gguf, the GGUF conversion",
        f"  distributed by Ollama [{texts.add(standard['Apache-2.0'])}]",
    ]
    for name, file in (
        ("Literata", "ofl_literata.txt"),
        ("Inter", "ofl_inter.txt"),
        ("STIX Two Math", "ofl_stix_two.txt"),
    ):
        number = texts.add(read(ROOT / "android/app/src/main/res/raw" / file))
        lines.append(f"* {name} font (SIL Open Font License 1.1) [{number}]")
    out += section("Model and fonts", lines)

    lines = []
    for package in rust:
        folder = Path(package["manifest_path"]).parent
        files = license_files(folder)
        authors = ", ".join(package["authors"])
        extra = f"\n  Authors: {authors}" if authors and not files else ""
        if "MPL-2.0" in (package["license"] or ""):
            extra += (
                "\n  Source code: https://crates.io/crates/"
                f"{package['name']}/{package['version']}"
            )
        numbers = refs(files, package["license"])
        lines.append(entry(package["name"], package["version"], package["license"], numbers, extra))
    out += section("Rust crates", lines)

    lines = [
        entry(pkg["name"], pkg["version"], pkg["license"],
              refs(license_files(folder), pkg["license"]))
        for pkg, folder in npm_packages()
    ]
    out += section("JavaScript packages (desktop)", lines)

    lines = []
    for coordinates in read(ANDROID_LIST).split():
        group, artifact, version = coordinates.split(":")
        expression = android_license(group, artifact)
        numbers = refs([], expression)
        lines.append(entry(f"{group}:{artifact}", version, expression, numbers))
    out += section("Android libraries", lines)

    out += section("Licence texts", [])
    for number, text in enumerate(texts.items, 1):
        out += [f"[{number}]", "", text, ""]
    return "\n".join(out).rstrip() + "\n"


def main():
    NOTICES.write_text(build(), encoding="utf-8")
    print(f"Wrote {NOTICES.relative_to(ROOT)} ({NOTICES.stat().st_size} bytes)")


if __name__ == "__main__":
    sys.exit(main())
