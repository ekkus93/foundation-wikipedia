# SEC-002 — the exported sample carries attribution for every media object (2026-11-28)

SEC-002 remains unchecked until exact-head CI is recorded below.

## What is proved

`public_dump_pack::tests::the_exported_sample_credits_every_embedded_media_object` (in `wiki-pack-builder`, no network) builds the Hypotenuse sample the way `wiki-pack build-dump-pack` does: dump page, rendered revision (recorded Action API replies), downloaded and converted images, drawn maps, then `write_dump_pack`. It then verifies and installs the exported `.wpack` and audits what the installed catalog stores, not the in-memory article. It runs twice: SVG diagrams kept as sanitised vectors, and the same diagrams as lossless WebP. Each pack holds 5 media objects (3 images, 2 drawn maps: base map only, and with OpenStreetMap detail), 10 in all.

Per media object the audit requires: creator, licence, attribution text, an `https` source URL (file page or the map's place), a content digest whose bytes are in the pack with the recorded format, and, where the pack converted the file (SVG, WebP), a derivation note whose stored format matches. It also requires that the offline reader's credit list has one entry per object showing creator, licence, a Source link and the conversion note.

Per article: revision id, revision timestamp, content digest, and that the reader can link the exact revision and the page history. Per pack: a valid, known text licence (`CC-BY-SA-4.0`) and the declared media attribution object present in the manifest.

## Negative cases

For every one of the 5 objects in each pack, the test blanks one field (creator, licence, attribution text, source URL empty or non-https, digest, derivation removed, derivation of the wrong format) and requires the audit to name that object and the missing field, and no other object. It also strips the revision id, timestamp, content digest, title and language, and for the manifest the text licence (empty or unknown) and the attribution object (absent or not in the pack).

## Gaps found

No object in the sample lacks a field. One limit: each image's licence is stored as a name ("CC BY-SA 3.0") and the reader shows it unlinked; only the pack's text licence is linked to its deed. The spec asks for a licence name or identifier, which is met, and the file-page link leads to the licence.

## CI

Test commit `778f357e`; all seven workflows passed on `8abb4e54`, incl. [Rust workspace 46202051469](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46202051469), [Android FFI bridge 46202051437](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46202051437) (`OK (58 tests)`), [Desktop launch smoke 46202051413](https://github.com/ekkus93/foundation-wikipedia/actions/runs/46202051413).
