#!/usr/bin/env python3
"""Fail closed when a Rust dependency has no approved SPDX license."""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# The workspace and the desktop app, which has its own lockfile.
MANIFESTS = ("Cargo.toml", "desktop/src-tauri/Cargo.toml")
# Our own desktop crate states no licence yet (an owner decision, REM-019.4).
OWN_UNLICENSED = {"foundation-library-desktop"}

ALLOWED = {
    "MIT",
    "Apache-2.0",
    "MIT OR Apache-2.0",
    "MIT/Apache-2.0",  # Legacy dual-license metadata from version_check 0.9.5
    "Apache-2.0/MIT",  # Legacy spelling of "Apache-2.0 OR MIT" (cexpr 0.6.0, via bindgen for llama.cpp, ADR 0010)
    "Apache-2.0 OR MIT",
    "BSD-3-Clause",
    "ISC",
    "Unicode-3.0",
    "Zlib",
    "Unlicense OR MIT",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
    "MIT OR Apache-2.0 OR LGPL-2.1-or-later",
    "BSD-2-Clause OR Apache-2.0 OR MIT",
    "MPL-2.0",
    "Zlib OR Apache-2.0 OR MIT",
    # SPDX bzip2-1.0.6: permissive redistribution with retained notice;
    # see https://spdx.org/licenses/bzip2-1.0.6.html
    "bzip2-1.0.6",
    # AI-003 hosted HTTPS (rustls + OS certificate verification). The first
    # four are combinations of licenses already allowed individually.
    "Apache-2.0 AND ISC",  # ring
    "Apache-2.0 OR ISC OR MIT",  # rustls, rustls-native-certs
    "Unlicense/MIT",  # Legacy spelling of "Unlicense OR MIT" (walkdir, same-file)
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",  # wasi
    # TRUST-001 Ed25519 (ed25519-dalek -> curve25519-dalek): a choice that
    # includes MIT and Apache-2.0, both allowed individually.
    "MIT OR Apache-2.0 OR BSD-1-Clause",  # fiat-crypto
    # Owner-approved 2026-11-13: permissive data license for Mozilla's root
    # certificate list (webpki-root-certs). Only a wasm32 dependency of
    # rustls-platform-verifier, never compiled into the desktop/Android apps;
    # see https://spdx.org/licenses/CDLA-Permissive-2.0.html
    "CDLA-Permissive-2.0",
    # PACK-003 image re-encoding (image -> png/flate2): choices that include
    # MIT, which is allowed individually.
    "0BSD OR MIT OR Apache-2.0",  # adler2
    "MIT OR Zlib OR Apache-2.0",  # miniz_oxide
    # PACK-005 photos as JPEG (image -> zune-jpeg decoder): a choice that
    # includes MIT, which is allowed individually.
    "MIT OR Apache-2.0 OR Zlib",  # zune-jpeg, zune-core
    # REM-019.4, desktop (Tauri) graph: choices and combinations of licences
    # already allowed here or for npm (BSD-2-Clause, CC0-1.0).
    "BSD-3-Clause AND MIT",  # brotli
    "BSD-3-Clause/MIT",  # brotli-decompressor
    "Apache-2.0 AND MIT",  # dpi
    "CC0-1.0 OR MIT-0 OR Apache-2.0",  # dunce
    "Apache-2.0 / MIT",  # fnv
    "BSD-3-Clause OR MIT OR Apache-2.0",  # num_enum
    "Apache-2.0 WITH LLVM-exception",  # target-lexicon (build only)
    "BSD-3-Clause AND BSD-2-Clause",  # zstd-sys
}


def check(packages):
    return [
        f"{pkg['name']} {pkg['version']}: unapproved license {pkg.get('license')!r}"
        for pkg in packages
        if pkg.get("license") not in ALLOWED and pkg["name"] not in OWN_UNLICENSED
    ]


def graph(manifest):
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked",
         "--manifest-path", str(ROOT / manifest)],
        capture_output=True, text=True, check=True,
    )
    return json.loads(result.stdout)["packages"]


if __name__ == "__main__":
    failed = False
    for manifest in MANIFESTS:
        packages = graph(manifest)
        errors = check(packages)
        for error in errors:
            print(f"{manifest}: {error}", file=sys.stderr)
        failed = failed or bool(errors)
        if not errors:
            print(f"{manifest}: dependency licenses verified: {len(packages)} packages")
    sys.exit(1 if failed else 0)
