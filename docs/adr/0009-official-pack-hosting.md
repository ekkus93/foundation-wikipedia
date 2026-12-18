# ADR 0009 — Hosting official packs and their catalog

**Status:** Accepted (decision delegated by the owner to Claude on 2026-11-16, "Can't you just do this for me?"). On 2026-11-16 the owner approved publishing a small **test** release (see Status of evidence). The first real pack will be confirmed with the owner, because it is public and permanent.
**Date:** 2026-11-16
**Requirements:** UPD-001, MOBPACK-001, TRUST-001 (ADR 0008)

**Amendment (2026-12-18, REM-018.1).** Hosting on GitHub Releases is unchanged. The catalog format described below (`catalog/v1`, per-pack `.sig` URL and manifest transcript digest) was replaced by `foundation-wikipedia/catalog/v2` (ADR 0012; `wiki_pack_format::publisher_catalog`): entries carry `kind`, `lineage`, `version`, the pack `digest` and `image_volumes`, and there is no per-pack signature file because `FWPACK02` packs are signed inside. `catalog.json` and `catalog.json.sig` are signed as described, and the client refuses any other `format`, so the published sequence-1 test catalog (v1) is not readable by the current client; the next catalog must be v2 with a sequence above 1. Publishing anything further still needs the owner's say-so.

## Context

MOBPACK-001 (Android) and the desktop app must discover official packs, download them resumably and verify them before activation. UPD-001 asks for a hosting, mirror and credential choice with stable URLs.

The project is a public GitHub repository, `ekkus93/foundation-wikipedia`. There is no budget or account for a separate CDN. Packs are signed with the publisher key pinned in the app (ADR 0008), so the host is **not** trusted for integrity: a modified or substituted file fails verification.

## Decision

**Host: GitHub Releases** of `ekkus93/foundation-wikipedia`.

**Release layout:**
- **Pack releases:** one release per published pack set, tagged `packs-<snapshot>` (for example `packs-20261101`). Its assets are the `<pack-id>.wpack` files and their `<pack-id>.wpack.sig` signatures.
- **Catalog:** the latest catalog is attached to a release tagged `catalog`. That release is re-pointed on each publication: delete the old assets, then upload the new ones.
- **Stable catalog URLs:**
  - `https://github.com/ekkus93/foundation-wikipedia/releases/download/catalog/catalog.json`
  - `https://github.com/ekkus93/foundation-wikipedia/releases/download/catalog/catalog.json.sig`

**Catalog** (implemented in `wiki_pack_format::publisher_catalog`, MOBPACK-001).
- **Contents:** a JSON document (`format` `foundation-wikipedia/catalog/v1`, at most 1 MiB and 1024 packs) with the publisher, a `generated` `YYYYMMDD` date, and a monotonically increasing `sequence`, which defeats rollback to an older catalog. Each pack lists:
  - pack ID, project, snapshot and title;
  - HTTPS download URL and exact size;
  - HTTPS signature-file URL;
  - the pack's manifest transcript SHA-256, which its signature file must also name.
- **Signing:**
  - The signature covers the catalog's **exact bytes**: `foundation-wikipedia/catalog-signature/v1\0 || SHA-256(bytes)`, signed with the publisher key. No JSON canonicalisation is needed, and the document is parsed only after the signature verifies, then strictly (unknown fields, duplicate pack IDs, non-HTTPS URLs and oversize values are refused).
  - The **different domain prefix** from packs means a pack signature can never be presented as a catalog signature, or the reverse; the two signature files also have different headers.
  - `catalog.json.sig` is a four-line file like the pack signature: header, `key-id`, `catalog-sha256`, `signature`.
  - A catalog lists packs. It never makes a pack trusted: every pack is still verified against its own signature and bytes before activation.
- **Tools:** `wiki-pack catalog-entry` (verifies a signed pack and prints its entry), `catalog-build`, `sign-catalog` and `verify-catalog`.

**Credentials.**
- **Uploading:** releases are created by the maintainer's own `gh` login on the workstation that holds the signing key.
- **CI:** no signing key and no release token is stored in CI.

**Downloads.**
- **Redirect:** GitHub answers a release-asset URL with a redirect to `objects.githubusercontent.com` (or `release-assets.githubusercontent.com`). The app's download client must follow **only** that one redirect, with HTTPS certificate verification and no other hosts. Today's transports refuse all redirects, so this is a deliberate, narrow exception, to be implemented and tested in MOBPACK-001.
- **Resuming:** HTTP Range requests, which those hosts support.
- **Disk check:** compare the catalog size with free space before starting.

**Limits and privacy.**
- **Size:** GitHub release assets must each be under 2 GiB. Larger packs need a multi-part format, which is a follow-up and not yet designed.
- **Privacy:** downloading reveals the user's IP address and the requested file to GitHub. The app must disclose this before the first download (spec §21) and honour the Wi-Fi/cellular setting.

## Alternatives considered

- **A dedicated object store or CDN** (S3, R2 and so on): needs an account, credentials and money. That's unnecessary while the host is untrusted for integrity and volumes are small. It can be added later as a mirror without changing trust, since packs are signed.
- **Wikimedia infrastructure:** not ours to publish to.
- **Git LFS in the repository:** bandwidth quotas, and every pack would bloat clones.
- **IPFS or BitTorrent:** good content addressing, but poor support on Android and in offline-first stacks, and it adds peer-to-peer disclosure.

## Status of evidence

This is a decision record only.
- **Published test release (owner-approved, 2026-11-16):**
  - Pre-release `packs-20261101`: `test-sample.wpack` (30,215 bytes; two synthetic sample articles, not real Wikipedia content) and its signature, by key `ee24d083334a607f`.
  - Pre-release `catalog`: `catalog.json` (sequence **1**, listing only the test pack) and `catalog.json.sig`. The next catalog must use sequence 2 or higher.
  - Observed: each asset URL answers with exactly one `302` to `release-assets.githubusercontent.com`, which serves an exact `Content-Length`, no transfer or content encoding, and honours `Range` (`206` with `Content-Range`).
  - The Android emulator fetched the catalog, downloaded and installed the pack as Verified publisher, and after a force-stop with the network off still listed it as verified, active and searchable (`OfficialPackLiveTest`).
- **No real pack is published:** that needs PACK-004.
- **Built:** catalog format, signing, verification and release tooling.
- **Built:** the download client with the narrow redirect and resume, and the Android catalog screen (MOBPACK-001).
- **Exists:** TRUST-001 signing and verification (ADR 0008).
