# ADR — Public current-content XML fallback (provisional)

**Status:** Importer prototype; SRC-003 remains unchecked (2026-10-10).

The public Wikimedia `mediawiki_content_current` export is discoverable via
official completed SHA256SUMS inventories. The staging pipeline validates
downloaded compressed members against that inventory. The new
`scripts/import_public_current_content.py` reader accepts a staged
`.xml.bz2` member and its expected SHA-256, hashes compressed bytes before
parsing, rejects unsafe file types, DTD prologs, duplicate page IDs, malformed
revision records, deleted text and truncated XML/bzip2.

It yields page ID, exact current revision, namespace, title, timestamp,
redirect target and raw wikitext. Unicode and redirects are regression-tested.
A caller **must exhaust the iterator successfully before activating a staged
snapshot**; a late parse failure invalidates the entire staged import.

This is **not** a rendered or installable Wikipedia fallback yet. Remaining
work includes official-dump fixture qualification, streaming/disk-backed
duplicate indexing for multi-million-page exports, bounded XML parser resource
use, revision-scoped canonical normalization, and MediaWiki/Parsoid-compatible
rendering of templates, Lua, math, citations, tables and required visuals.
No HTML fidelity or offline-pack acceptance is claimed.

## Amendment (2026-12-18, REM-018.1)

This ADR is not rewritten. The Python importer it describes (`scripts/import_public_current_content.py` and the staging helpers) exists and is documented in `docs/DEVELOPMENT.md`. The "not yet installable" statement is superseded for the Rust route: `crates/wiki-source/src/public_dump*.rs` reads staged dump members, and `crates/wiki-pack-builder/src/public_dump_pack.rs` builds an installable pack from them (still unsigned until `convert-v2 --sign`). Rendering uses the Action API rather than local wikitext expansion; see the amendment in `0005-public-dump-fallback.md`. SRC-003 remains unchecked in the TODO. The Rust readers (`public_dump_xml_*.rs`, `public_dump_stream.rs`) exist; whether they close this ADR's remaining-work list (disk-backed duplicate indexing, bounded parser resources) was not verified in this pass.

(Updated 2026-12-22: SRC-003 is now ticked in the canonical TODO, so "SRC-003 remains unchecked" in the status line and in the amendment above is out of date. The reader's checks listed above are still in `scripts/import_public_current_content.py`; its duplicate-page check is still an in-memory set, so the disk-backed duplicate index named above has not been built for the Python importers.)
