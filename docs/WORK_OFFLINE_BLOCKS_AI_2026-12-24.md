# Work offline blocks AI server requests

## Decision

Owner, 2026-12-24: **Work offline must block AI server requests too.** Before,
it stopped live Wikipedia and pack and model downloads, but a chat request,
a model list or a connection test still went out.

With Work offline on, the app makes no network request, on its own or when
asked. The on-device model (llama.cpp inside the app) keeps working.

### Loopback

A model server on the same device (`127.0.0.1`, `localhost`, `::1`) is
blocked like any other. The decision was "block AI server requests", and such
a server is another program reached over a socket; it may itself forward
requests elsewhere, which the app cannot tell. The desktop app used to let it
through. **The owner can object**: allowing it again is one rule in
`wiki_core::work_offline` (and the screens' matching rule).

## Where the rule lives

`crates/wiki-core/src/work_offline.rs`: a `Gate` every Rust socket asks before
it resolves a name or connects (`Use::AiServer` or `Use::Https`; neither is
allowed while the switch is on). Reads and writes go through the permit, so
turning the switch on stops a transfer already running, also if it is turned
off again at once. The apps tell Rust the switch:

- Android: `set_work_offline` (UniFFI), called by `WorkOfflineSwitch`
  (`WorkOffline.kt`) at start, on every change of the stored setting, and
  when the setting could not be saved.
- Desktop: the existing `set_work_offline` command, which also cancels through
  the older `NetworkGate`.

The screens check the switch as well, to say why (`aiServerBlocked` on
Android, `aiServerAllowed` on desktop).

Still decided elsewhere, and worth moving behind the same gate later: the
Android download policy (`officialDownloadGate`, which also handles Wi-Fi
only), the outside-link gate, the WebView's image filter, and the desktop's
curl transport with its `NetworkGate`.

## Paths

"Before" is commit `5febf0ac`; names are used instead of line numbers.

| Path | Contacts | Before | After |
| --- | --- | --- | --- |
| Model list / connection test, Ollama or OpenAI-compatible (`local_http::fetch_local_json_cancellable`) | server on this device or the LAN | Android: not checked. Desktop: LAN only | gate, in Rust; buttons disabled |
| Chat and summary, local server (`local_http_stream::stream_body`) | same | Android: not checked. Desktop: LAN only | gate, in Rust; chat sheet says why |
| Chat, summary, connection check, hosted (`hosted_http`) | api.anthropic.com, api.openai.com | Android: not checked. Desktop: checked | gate, in Rust, before the name is resolved |
| Official pack list and downloads (`pack_download::request`) | github.com, githubusercontent.com | app policy before the start; a running single download went on | app policy and gate; a running one stops and is kept |
| On-device model download (same code) | huggingface.co, hf.co | app policy before the start | app policy and gate |
| Live Wikipedia search, article, save (Android; same code) | en.wikipedia.org, Wikimedia media hosts | screens | screens and gate |
| Live article images (WebView) | upload/thumb.wikimedia.org, wikimedia.org | `blockNetworkLoads` and request filter | the same; loading stopped when the switch is turned on |
| Audio and video (`VideoView`) | upload.wikimedia.org | link gate; the switch cannot be reached over the player | unchanged |
| Outside links (browser) | any | link gate | unchanged |
| Automatic pack-list check (at app start) | GitHub | download policy | unchanged |
| Update all (WorkManager) | GitHub | policy, polled while downloading | unchanged |
| Folder import (WorkManager) | nothing | | |
| On-device chat, embeddings | nothing | | unchanged |
| WebView Safe Browsing and usage reports | Google | on (platform default), not checked | turned off |
| Certificate revocation checks | the certificate's issuer | only during a connection | none while on |
| Desktop Wikipedia, pack builder, dump checksums (curl) | Wikimedia, GitHub | `NetworkGate` | unchanged |

## What the user sees

- Chat with a server selected: "Work offline is on: this assistant uses a
  server. Turn Work offline off, or choose the on-device model." Review is
  disabled; a reviewed request is dropped. "AI settings" stays.
- An answer being written when the switch is turned on is stopped. What had
  arrived stays on screen, marked "Stopped, unfinished – citations not
  checked". It is not saved, and it is gone if the screen is recreated.
- AI Assistant settings: the reason is shown and Find models, Test and Test
  connection are disabled. Saving keys and choosing saved models stay.
- Model download: "Offline mode is on. Go online to download models."
- A pack download stopped by the switch: "Download paused: Work offline is on.
  Turn it off and choose Resume to continue."
- Turning the switch off restores all of this without a restart.
- Desktop has no on-device model, so its message ends at "Turn Work offline
  off."

## Privacy & Network

With the switch on, the page now says that no request is made to a hosted
provider or to a model server on the network or on the phone, that a running
answer or download is stopped, that certificates are not checked because no
connection is made, and that installed packs, saved articles and the on-device
model still work.

The three items the earlier record could not verify:

- **A running pack download** did not stop (Update all did). It does now.
- **Certificate authorities:** `rustls-platform-verifier` 0.2.0 asks Android's
  `PKIXRevocationChecker` (end-entity certificate, soft fail), which can fetch
  from the issuer during a TLS handshake. The page says when; with Work
  offline on there is no handshake.
- **WebView:** Safe Browsing is turned off (manifest and each WebView) and
  usage reports are opted out. The article pages are served by the app and run
  no script, and outside links open in the browser.

The hosted connection check sends one POST with the API key, the model name,
the message "Reply with the single word OK." and a limit of 16 tokens.

## Tests

The first commit adds the gate and tests that failed because nothing asked it:
`crates/wiki-ai/tests/work_offline.rs` (model lists, tests, chat, a stream cut
off midway, the on-device model unaffected), a hosted case in `hosted_http`,
and `crates/wiki-ffi/tests/work_offline.rs` (server discovery and HTTPS
fetches). Android: `WorkOfflineAiTest` and `PrivacyNetworkTest` (JVM).
Desktop: `readerOfflineMode.test.mjs`, `privacyClaims.test.mjs`.

## Not verified

- Nothing was run on a phone or an emulator, or against a real server.
- What the system's WebView provider fetches for itself, outside this app's
  process, is not controlled by the app.
- The desktop screens' handling of a stopped answer is checked only by source
  tests and the type checker.
