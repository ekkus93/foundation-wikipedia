# SEC-001 — threat model and review of the reader, pack import and app bridges (2026-12-03)

This is the project's threat model for content that reaches the apps: Wikipedia articles, offline packs, the publisher's catalog and model answers. For each threat it names the defences and the tests that hold them, and what this review changed. It ends with the accepted risks and future work. Code: `0f87fb5d`.

**Assets:**
- the user's device and local network;
- the integrity of installed packs and of the store;
- the user's saved data and chats;
- the trust labels ("Verified publisher", "Custom — integrity verified");
- the truthfulness of what the app shows as Wikipedia's or as cited.

**Attackers:**
- the author of a hostile pack or of hostile article text (any Wikipedia editor);
- a network attacker;
- someone holding the publisher's signing key;
- an injected instruction inside an article that a model reads.

**Out of scope:** another app or process with the user's own permissions, which can already read the user's files. A concurrent hostile writer to the app's private folders is out of scope too (TRUST-003).

## 1. Hostile article HTML

**Defences:**
- **Display limits:** `wiki_model::html_within_display_limits` makes one linear pass before parsing: at most 8 MiB, nesting depth 512 and 262,144 character references. It runs at install, for saved articles, and in both sanitisers.
- **Sanitising** (`wiki_source::reader_document`, ammonia): script, style, event handlers, iframes, forms, meta, base and `srcset` are removed.
  - Only http and https links are kept, with `rel=noopener noreferrer nofollow`.
  - Images load only from the pack (by digest) or Wikimedia's image hosts.
  - The app's own ids (`foundation-*`) cannot be claimed.
- **CSP:** each document carries a `default-src 'none'` CSP, and image sources are limited to the reserved origin or the Wikimedia hosts.

**Tests:** `reader_document` (scripts, handlers, script URLs, relative URLs, reserved anchor, display limits, audio and video); `hostile_packs.rs` (`hostile_article_html_with_valid_hashes_is_sanitised_at_display`, which covers obfuscated `javascript:`, `vbscript:`, `data:`, `file:` and `intent:` URLs, meta refresh, base, CSS `url()` and MathML; plus deeply nested and huge HTML, and signed article HTML).

**Changed in this review:** article markup could borrow the classes of the app's own panels: the cited-passage highlight, the licence and attribution section, the still-image note and the "too complex" notice. With them it could fake a "Cited passage" or a licence notice.
- Both sanitisers now drop those classes (`RESERVED_PANEL_CLASSES`). Map and audio/video notes are written before sanitising and stored in packs, so their classes stay.
- Test: `article_markup_cannot_borrow_the_app_panel_classes`.

## 2. Hostile SVG and raster images

**Defences:**
- **SVG** (`wiki_store::pack_svg`): re-serialised from an element allowlist, with size, node and depth limits checked before parsing. Only plain internal entities are allowed (at most 64). Every `href` and `url()` must be a local `#id`; CSS `@import` and escapes are refused.
- **Install:** the installer re-checks every SVG.
- **Rasters** (`pack_media`): the magic bytes must match the declared type, and canvases are capped at 64 megapixels. Every read is re-hashed. Images are served with `nosniff` and a sandboxing CSP.

**Tests:** `pack_svg` (scripts, handlers, foreign content, billion laughs, SYSTEM entities, nesting); `pack_media` (format and dimensions); `hostile_packs.rs` (PNG declared as SVG, HTML declared as an image, gigapixel canvases, polyglots served only as images, hostile SVG).

**Accepted risk:** raster images are not decoded or re-encoded before display. Malformed image data reaches the platform's decoders (Android's and the WebView's), which are patched by system updates. A page with many maximum-size images could use a lot of memory.

## 3. Pack archive attacks

**Defences:**
- **Names** (`wiki_pack_format::manifest`): `..`, `\`, `:`, control characters, non-NFC names, Windows device names, and duplicates differing only in case are refused. Object counts, path depth and path length are bounded.
- **Container:** the manifest is capped, and the format has no link entries.
- **Staging:** multiply-linked files and user-made symlinks are refused (`filesystem`, `stage`). Decompression is capped at the declared size.
- **Catalog:** opened read-only with `trusted_schema=OFF`, and it must have exactly the builder's schema.
- **Install:** SQLite sidecar files are refused, and counts and media are checked against the catalog.

**Tests:** the hostile-pack suite (51 tests on Linux, Windows and macOS: TRUST-003), `hostile_packs_cli.rs`, `case_collisions.rs`, `manifest.rs`, `stage.rs`, and the shard I/O tests.

**Changed in this review:** a pack's search index (`search.sqlite`) was opened with only its main table's definition checked. It had no `trusted_schema=OFF`, and extra views, triggers or tables were not refused.
- It is now opened like the catalog: `trusted_schema=OFF`, and the schema must equal a fresh index's (the table and FTS5's own shadow tables).
- A mismatch is `StaleIndex`, which the app answers by rebuilding the index from the verified shards.
- Test: `an_index_with_extra_schema_objects_is_refused`.

## 4. A compromised or lost signing key

**Defences:**
- **Verification** (`wiki_pack_format::signature::verify`, `verify_strict`): the key must be pinned in the app, not revoked, belong to the same publisher, and cover the pack's snapshot date.
- **Official packs:** a pack claiming official origin is refused without a valid signature. Trust is re-checked whenever packs are listed, so revoking a key demotes packs already installed.
- **Catalog:** signed, and its sequence may not go down. Each catalog entry must match its pack's transcript hash, ID, project and snapshot.

**Tests:** `signature.rs` (pinned, revoked, wrong publisher, validity window, tampering, committed vectors); `publisher_catalog.rs` (rollback); `official_packs.rs` (older or tampered catalog, substituted pack); `pack_install.rs` (verified until the key is revoked); the signed-pack attack set in `hostile_packs.rs`.

**Accepted risks** (ADR 0008 lists the procedure):
- **Backdating:** the validity window is checked against the snapshot date the signer writes, so a stolen key can backdate a pack.
- **Revocation needs an app update:** revocation is built into the app; there is no runtime revocation list.
- **Rollback state can be lost:** rollback protection depends on the stored catalog. If that file is deleted or damaged, the next refresh accepts any validly signed sequence.
- **Catalog age:** catalogs have no expiry, so an attacker on the network can keep serving the last one.
- **One key:** a single key is pinned.
- **Before the first public release:** the key must move offline or be rotated (ADR 0008).

## 5. Prompt injection through article text

**Defences:**
- **Prompt:** passages and headings are JSON-encoded, so text cannot fake a prompt boundary. The system prompt says passages are untrusted.
- **Citations:** passage labels map only to passages actually sent. Markers have a strict grammar, and every citation must be retrieved evidence from the same article revision.
- **Display:** citations are placed in the article once more before display, and earlier answers' markers are removed from history.
- **No hidden fallback:** answers go only to the model the user chose and the sheet shows (on the phone, or a configured local server).
- **Rendering:** both apps show answer text as plain text. There is no markdown, HTML, link or image rendering, so injected URLs or images are inert. Citations are buttons that open a checked passage.

**Tests:** `rag.rs` (forged prompt boundaries, forged, duplicate and reordered markers, malformed markup); `article_rag.rs` (invented and old-revision citations, exact evidence IDs, abstentions); `citation_isolation.rs` (no citations across articles or projects).

**Accepted risks:**
- **Membership, not support:** grounding checks that a citation is a real passage, not that the passage supports the claim. That review is RAG-003.
- **Blocking answers:** an injected `[NO_EVIDENCE]` can make the model abstain. It cannot make the app show unverified text.

## 6. WebView, bridges and privileged channels

**Android:**
- **Settings:** the article and image WebViews run with JavaScript off, no DOM storage, no file or content access, the network blocked (a live page is let out one request at a time), mixed content never allowed and no pop-up windows.
- **No bridge:** there is no JavaScript bridge (`addJavascriptInterface`, web messages).
- **Origin:** content is served from the reserved origin `https://foundation.invalid`. Only the current document and exact pack-image digests are served; everything else gets a 403.
- **Exported components:** only the launcher and the text-selection activity are exported, and the latter refuses other apps' callers. There are no deep links, content providers or FileProvider, and no cleartext traffic.
- **Changed in this review:** the settings moved into one `ReaderWebViewPolicy.lockDown`, used by both WebViews. Before, the only guard was the code itself. Test: `ReaderWebViewPolicyTest`, which reads every setting back from a real WebView.

**Desktop:**
- **The article frame:** articles are shown in an `<iframe sandbox="allow-scripts">` (no same-origin access) via `srcdoc`, under a CSP that allows only the app's own hash-pinned link script.
- **The main window:** its CSP allows only the app's own scripts.
- **Messages:** messages from frames are accepted only from known frames and are type-checked.
- **Pack images:** the `packimage` protocol re-hashes each image and sends `nosniff` and a sandboxing CSP.
- **Changed in this review:** the sandbox value is now one constant, `ARTICLE_FRAME_SANDBOX`, used by the frame. A test requires every iframe in the app to use it, and no source string to grant same-origin, pop-ups, forms or top navigation.

**Accepted risk:** every app command can be called from the main window, and pack review accepts a path from it. The boundary is that article content can never run in the main window: the iframe sandbox (now tested) and the main window's CSP. Content that got into the main window could already call any command, so narrowing individual commands would not be a real defence.

## 7. Dangerous URLs

**Defences:**
- **Fetches:** online requests are only the exact canonical Action API URLs (curl with `--proto =https`, no redirects; on Android, rustls with the same rule). Media comes only from Wikimedia's media hosts over https.
- **Links:** links in articles are followed in the app only to articles. Anything else is offered to the system browser only for http and https: not `javascript:`, `data:`, `file:`, `content:` or `intent:`, and not with credentials. Android also refuses with no connection or in Work offline mode. The desktop's Rust side re-checks the URL before opening the browser.

**Changed in this review:**
- **Local network:** links to this device or its local network are refused on both apps and by the desktop's native check. That covers IP literals in any spelling (dotted, decimal or hex IPv4, bracketed IPv6), `localhost`, and `.local`, `.localhost`, `.internal`, `.lan` and `.home.arpa` names. A click on such a link could send a request to a router or printer, and Wikipedia has no reason to link there. Tests: `only_plain_web_links_reach_the_system_browser` (desktop Rust), `links to this computer or the local network are never offered` (desktop), `outsideLinksAreExternalAndEverythingElseIsBlocked` (Android).
- **Disguised links:** Android now refuses links containing control or bidirectional-formatting characters, or longer than 8,192 characters, as the desktop already did.
- **Naming the destination:** before opening the browser, Android's offer names where the link goes ("This link goes to example.org, outside the offline reader."), and calls out a plain http link. Test: `theOfferNamesWhereTheLinkGoes`.

**Accepted risk:** plain http links are still offered (Android now says so, and the desktop's confirmation shows the full address). Lookalike (punycode) domains are shown as they are.

## Tests and checks

1,579 Rust workspace tests, 68 desktop, 155 frontend; Android unit tests and lint pass; 70 Android instrumented tests in CI.

## CI

`0f87fb5d`: [Rust workspace 47101550553](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550553), [Platform shells 47101550427](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550427), [Android FFI bridge 47101550706](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550706), [Desktop Windows and macOS 47101550430](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550430), [Desktop launch smoke 47101550555](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550555), [Pack inputs on Windows and macOS 47101550576](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550576), [Android Rust ABI qualification 47101550620](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550620), [Android install smoke 47101550538](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550538), [Android record codec probe 47101550457](https://github.com/ekkus93/foundation-wikipedia/actions/runs/47101550457) passed; the Android FFI bridge ran `OK (70 tests)`.

## Not yet

- **Runtime revocation and catalog expiry:** a revocation list and catalog expiry (section 4) need the publisher pipeline (UPD-001).
- **Re-encoding images:** decoding and re-encoding raster images before display was not done.
- **The parent dependency:** TRUST-003 is still open (owner decision).
