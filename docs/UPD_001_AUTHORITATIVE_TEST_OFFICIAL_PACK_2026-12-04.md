# UPD-001 — a test official pack tied to an authoritative Wikimedia snapshot (2026-12-04)

UPD-001's second sub-box asks for a test official pack tied to an authoritative Wikimedia snapshot. The published test pack (`test-sample`, catalog sequence 1) is synthetic. This pack is built from Wikimedia's public dump and signed with the publisher key.

**Built and signed locally; not published.** The owner chose this on 2026-12-04. Uploading it, and a catalog with sequence 2 that lists it, still waits for the owner's approval.

## Where it comes from

- **The build:** PACK-004's real build of `tools/wiki-pack/definitions/simplewiki-science-sample.json` (built at `3625e94f`):
  - source: the Simple English Wikipedia dump of 2026-11-01, member `simplewiki-2026-11-01-p1p1289025.xml.bz2` (487,570,250 bytes), checked against Wikimedia's published `SHA256SUMS`, whose own SHA-256 is `1023faa9…dfd99`;
  - 10 articles (*Albert Einstein*, *Computer*, *Gravity*, *Hypotenuse*, *Moon*, *Photosynthesis*, *Prime number*, *Pythagorean theorem*, *Tide*, *Water*) at the dump's revisions, and 91 images.
- **The same bytes:** the build's object tree was kept. Exported again as a custom pack with the build's metadata, it gave a file byte-identical to the built pack (SHA-256 `8b60cb86…14d3cc`). The official pack below has exactly the same objects.
- **What the pack records** (its manifest metadata, part of what is signed):
  - `source`: kind `public-dump`, snapshot `simplewiki-2026-11-01`, `manifest_sha256` `1023faa9b883aea03274a9644edaaedb66567b951e8fbf7a07d8b05d228dfd99`, the published checksum file;
  - `definition_sha256` `97fe3de8…2b259a`, the canonical definition;
  - licence CC BY-SA 4.0 for the text, with per-image credits in `media/index.json`.

## The pipeline

1. `wiki-pack export-official tmp/pack004/tree simplewiki-science simplewiki 20261101 foundation-wikipedia metadata.json simplewiki-science.wpack`
   - an official-origin pack: 94 objects, 18,570,501 bytes, manifest SHA-256 `4c484233…4268cc`.
2. `wiki-pack sign-pack <publisher key> simplewiki-science.wpack`
   - signed by key `ee24d083334a607f`, the pinned publisher key. The secret key stayed in its file under `~/.config`; only `wiki-pack` read it.
3. `wiki-pack verify-pack-signature simplewiki-science.wpack simplewiki-science.wpack.sig`
   - "Verified publisher: foundation-wikipedia (key ee24d083334a607f)", against the keyring built into the apps.
4. `wiki-pack catalog-entry …`
   - the entry a release would publish, with URLs under the `packs-20261101` tag (ADR 0009). It was written locally only.

```
pack_id simplewiki-science · project simplewiki · snapshot 20261101
bytes 18570501 · transcript_sha256 4c4842333577b8895bdc557cf6d36388cc5a67c9811bf4c5b42e41f1ae4268cc
pack SHA-256       e4ee2d543ae6fb3e1c785168835f8bb3e5886557242cb3ffeb0f27310e1a7b82
signature SHA-256  9d5002de716d3ca7b627aa7bcc285810ede331efbb447630cffb19a9292ff159
```

## Checks

| Check | Result |
|---|---|
| Signature against the built-in keys | Verified publisher |
| One bit changed in the middle of the pack | Refused: `ObjectDigest("media/55493b29…")` |
| Imported as a custom file, without its signature | Refused: `UnsignedOfficialPack`. A pack claiming official origin cannot come in without its signature. |
| Installed as the app's download path installs it | New opt-in test `a_real_signed_official_pack_installs_as_verified_publisher` (`crates/wiki-ffi/tests/real_pack_install.rs`): `install_official_pack` with the signature and the built-in keys. The review and the installed pack were Verified publisher; the app's pack list labelled it "Verified publisher"; 10 articles; all 91 images were served from the installed pack; the source read back as `simplewiki-2026-11-01`, `1023faa9…`. |

Run it with:

```
FOUNDATION_REAL_OFFICIAL_PACK=/abs/path/simplewiki-science.wpack \
  cargo test --release -p wiki-ffi --test real_pack_install -- --ignored
```

The test downloads nothing and is skipped in CI, which has no real pack.

## CI

**`de9e1ca2`** (exact head), all five workflows passed:
- [Rust workspace 47484787940](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47484787940), where both opt-in real-pack tests are listed as ignored;
- [Platform shells 47484787885](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47484787885);
- [Android FFI bridge 47484787918](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47484787918), `OK (72 tests)`;
- [Android Rust ABI qualification 47484787849](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47484787849);
- [Pack inputs on Windows and macOS 47484787954](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47484787954).

## Not done

- **Publishing:** not uploaded; no catalog with sequence 2 was signed. The pack and signature stay in `tmp/upd001b` (ignored by git).
- **The first sub-box** (evaluating hosting, catalog, URLs, size, storage and credentials) is ADR 0009's decision. It stays for the owner.
- **The pack is a sample.** It is built from the dump of 2026-11-01 with PACK-004's builder of that time. A first real release would be rebuilt with the current builder, which now gives images without alt text an empty one (REL-003).
