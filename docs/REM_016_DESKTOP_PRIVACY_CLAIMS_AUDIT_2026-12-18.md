# REM-016 desktop privacy claims audit (2026-12-18)

Scope: the four privacy claims in the desktop Settings › Privacy & Network copy
(`desktop/src/SettingsPages.tsx:84-103`, register rows SET-D1, D2, D4, D5, D6 in
`docs/REM_018_2_REQUIREMENTS_REGISTER_2026-12-18.md`). Method: static reading of
`desktop/src`, `desktop/package.json`, `desktop/src-tauri/{Cargo.toml,tauri.conf.json,src}`
and the shared crates. The app was not launched and no network request was made. No
production code was changed. Rust behaviour was read, not run.

New tests: `desktop/scripts/privacyClaims.test.mjs` (12 tests, registered in the
`desktop/package.json` `test` script). Several are source-text assertions because the gates
sit inside React components node cannot mount; they were mutation-checked (removing the
`imagesAllowed` offline term, the hosted `offline` disable, the Send button, the
`connect-src` CSP, or adding a `fetch(` each fails a test). They prove the TypeScript gates
exist; they do not prove the Rust transport.

## Verdicts

| # | Claim (copy) | Verdict |
|---|---|---|
| 1 | "The app sends no analytics or usage data" (`SettingsPages.tsx:97`) | **Backed by test for the TypeScript/dependency layer; Rust transport enforced-but-untested.** No dependency, no front-end network API, window CSP blocks script requests. Cannot be proven absolute for native code by a unit test. |
| 2 | "AI chat: nothing is sent until you review a request and choose Send" (`:95`) | **Backed by test** for the chat question (single `send_pack_chat` call site behind the Send button). **Wording overclaims slightly**: preparing a review with a local model reads that server's model list (a GET, no question or passage). |
| 3 | "Nothing is requested while Work offline is on" (`:92`, also `:88`, `:94`) | **Backed by test for search, article open, images, formulas, A/V, links, save-article, local-AI discovery/test, hosted connection test.** **Not enforced (gap)** for catalog check, official-pack/image-volume download and the Pack Builder, which ignore Work offline. **Wording overclaims** for hosted chat Send. |
| 4 | "visit history (off by default)" (`:100`) | **Enforced but untested in TypeScript; default is enforced and Rust-tested** (`crates/wiki-store/src/user_state.rs:1337`, test `desktop/src-tauri/src/lib.rs:1288`). TS tests only pin that the UI never enables it itself. |

## 1. "No analytics"

Audit
- `desktop/package.json:15-18,19-25`: dependencies are only `@tauri-apps/api`, `react`,
  `react-dom` plus build tooling. No analytics/telemetry/Sentry-style package.
- `desktop/src-tauri/Cargo.toml` (deps ~`:20-40`): `tauri`, `tauri-plugin-dialog`, keychain,
  workspace crates. No telemetry crate, no `tauri-plugin-http/updater/log/opener/shell`.
  (The local-AI/hosted-AI HTTP clients and curl transport come in through workspace crates
  `wiki-source`/`wiki-ffi`, not through a telemetry dependency.)
- `grep` of `desktop/src/*.ts(x)` for `fetch(`, `XMLHttpRequest`, `WebSocket`, `EventSource`,
  `sendBeacon`, `importScripts`, `new Image(`: no matches. `desktop/index.html` loads nothing remote.
- `desktop/src-tauri/tauri.conf.json:24`: app-window CSP has `default-src 'self'` and
  `connect-src 'self'`, so front-end script cannot call out even if code were added; images
  only from `upload.wikimedia.org`, `thumb.wikimedia.org`, `wikimedia.org`, `packimage:`;
  `media-src https://upload.wikimedia.org`. Article frames use their own CSP
  (`desktop/src/readerLayout.ts:147-151`: `connect-src 'none'`, `default-src 'none'`) and
  `<meta name="referrer" content="no-referrer">` (`:157`).
- Native outbound paths (all user-initiated, all to Wikimedia/GitHub or the user's own AI
  endpoint): `CurlTransport` in `desktop/src-tauri/src/lib.rs:194-280` (search, article),
  `pack_builder.rs:277-333` (official catalog/pack download, GitHub release host),
  `pack_builder.rs:~698` (builder job), `local_ai.rs` (user's own endpoint), hosted AI via
  `wiki-ffi` (`pack_chat.rs:269-290`, `send_pack_chat` `:372`). None sends usage data.

Tests: "no analytics, telemetry or crash-reporting dependency…", "front-end code has no direct
network API…", "the app window cannot make script network requests…".

Residual: the native side (curl transport, workspace crates' transitive deps) is not covered
by a test; `Cargo.lock` transitive dependencies were not scanned. Suggest a `cargo tree`
denylist check in CI if an absolute claim is wanted.

## 2. "Nothing is sent until you review a request and choose Send"

- Only call site of `send_pack_chat`: `desktop/src/ArticleChat.tsx:133`, inside `send()`
  (`:126`), invoked only from the Send button (`:184`). The question form's submit calls
  `review()` (`:186`), which invokes `prepare_pack_chat` (`:115`) only. Rust `prepare_pack_chat`
  (`desktop/src-tauri/src/pack_chat.rs:295-340`) states "no request is sent; a local provider's
  model list is read" (`:292-293`) and `send_pack_chat` (`:372`) is the only caller of
  `chat.send(true, …)` (`:381`). The review text names destination/locality (`ArticleChat.tsx:174-175`);
  Cancel says "Nothing was sent." (`:185`).
- Other hosted request: `check_hosted_ai_connection` (`HostedAiSettings.tsx:101`) from a button
  labelled "Test connection (sends a short test message)" (`:105`), disabled offline (`:99`).
- Local-AI discovery/test (`AiAssistantSettings.tsx:173-223`) send a probe to the user's
  endpoint from explicit buttons; they are not chat requests.

Gap / wording: preparing a review with a *local* provider performs a GET of the model list
(`pack_chat.rs:292-293`), so "nothing is sent" is true of the question and passages but not of
all traffic. Suggest "Your question and article text are not sent until…".

Tests: "the chat request is transmitted only from the Send button of the review step",
"hosted connection test is the only other hosted request…". Rust-side proof that `prepare`
makes no hosted request is by reading only (`wiki-ffi/src/android.rs` `prepare_hosted_chat`);
not tested here.

## 3. "Nothing is requested while Work offline is on"

Enforced (TypeScript, tested)
- Switch: `readerOfflineMode.ts` (shared across tabs; existing `readerOfflineMode.test.mjs`).
- Search/open: `OnlineReader.tsx:321,348,421,457` return before online work; native calls get
  `offline: offline || !connected || !navigator.onLine` (`:357,429`); late responses are
  dropped (`:358,364,431,437`); bookmark reopen uses the pack when offline (`:154`); article
  links blocked (`:291-292`). Rust refuses too: `lib.rs:125,149,194-211,225-250`
  (`NetworkState::Offline` → "no network request was made"; existing Rust test `lib.rs:1084-1106`).
- Images and formulas: `OnlineReader.tsx:121` `imagesAllowed = !offline && connected`, used at
  `:582`; with `images:false` the frame CSP is `img-src 'none'` and `img,video,audio{display:none}`
  (`readerLayout.ts:148,154`). Formula images are `<img>` elements, so the same gate covers them.
  Pack articles use only `packimage:` (`readerLayout.ts:145`).
- A/V: stream URLs are computed natively with no fetch (`lib.rs:360-365`); playback blocked
  (`OnlineReader.tsx:125,291,321`, `articleLinks.ts:168-173`), stopped when offline starts.
- Save article for offline: blocked in UI (`offlineArticle.ts:132`, `OfflineArticlePanel.tsx:133`).
- Hosted connection test disabled (`HostedAiSettings.tsx:99`); local-AI discovery/test disabled
  and cancelled when offline turns on (`AiAssistantSettings.tsx:128-139,449`).

Tests: "online search and article opening…", "images and formulas are not allowed…",
"audio/video and outside links…", "saving an article…", "local-model discovery and test…",
and the inventory test "every network-capable command is called only from the files audited".

Gaps (not enforced; no code changed)
1. **Official catalog / pack download ignores Work offline.** `OfflinePacksSettings.tsx:269,274`
   (`builder_official_catalog { refresh: true }`, `builder_install_official`) and
   `PackBuilder.tsx:159,178` (Check for official packs, install). Neither component receives
   `offlineMode` (`App.tsx:684` renders `<OfflinePacksSettings repairRequest=…/>`), and the
   Rust commands take no offline flag (`pack_builder.rs:277-333`). These fetch from the GitHub
   release host. Copy at `PackBuilder.tsx` says "Checking contacts the project's release host
   on GitHub" but the Privacy page does not list it, and offline mode does not stop it.
2. **Pack Builder jobs** (`PackBuilder.tsx:529` `builder_start_build`, `:334` `builder_run_job`)
   use `CurlTransport` (`pack_builder.rs:~698`) with no offline check.
3. **Hosted AI chat Send is not blocked by Work offline.** `ArticleChat.tsx` does not read the
   offline switch (and says to turn Work offline on to chat, `:105-106`); `send_pack_chat`
   has no offline parameter (`pack_chat.rs:372`). A hosted provider is reached over the
   internet while "Work offline (no new network requests from the reader)" is checked
   (`SettingsPages.tsx:88`). This is user-initiated via Send, but is a request while offline
   is on. Either the copy (`:88`, `:92`) should say chat is separate, or Send should be
   gated for `locality === "internet"`.
4. **UI gate only, per `readerOfflineMode.ts:2-4`**: an HTTP request already in flight is not
   cancelled at OS level.
5. Opening an external link in the browser (`OnlineReader.tsx:334`) after confirmation is
   a browser request, outside the app; blocked offline by `outsideLinkBlocked`
   (`:298`), by design.
6. The sentence at `SettingsPages.tsx:92` is scoped to "Online reading"; for A/V (`:94`)
   and chat (`:95`) the offline statement differs. Only items 1-3 contradict a literal reading.

## 4. "History off by default"

- Default: `crates/wiki-store/src/user_state.rs:1336-1338` returns true only if
  `history.enabled == "true"`; an unset value is off. Test: `desktop/src-tauri/src/lib.rs:1288`
  (`assert!(!state.history_enabled().unwrap())` on a fresh store) and `:1495`.
- `record_reader_visit` is called for every article (`OnlineReader.tsx:96`); the write is
  skipped natively unless history is on (comment `:92-93`). TypeScript does not itself check.
- The only enabling call is `App.tsx:323` (`set_reader_history_enabled`), from the explicit
  toggle (`changeHistoryEnabled`, `:316`); the UI state starts unknown/`null`.
- "Chat answers saved only with history on": enforced natively (`pack_chat.rs` `prepare`
  returns `saved`, shown at `ArticleChat.tsx:181`); not tested in TypeScript or re-verified here.

Tests: "the front end only enables history through the explicit toggle…" (TS side only).
Verdict: default enforced and tested in Rust; no TS test for the default.

## Verification

`cd desktop && npm test` — 188 tests pass (12 new). `npm run lint` — clean.

## Resolved: Work offline now blocks the three gaps (2026-12-18)

The owner decided to **block** them while Work offline is on, so the claim holds without rewording.
- **Shared state:** `App` provides the live switch through `WorkOfflineContext` (`readerOfflineMode.ts`), together with `workOfflineHint` ("Turn off Work offline to …") and `chatAllowedOffline`.
- **Official catalog and downloads:** "Check for official packs" and "Download and install" in Pack Builder are disabled, and refuse before invoking. The image-volume Download repair, in Settings and in the reader banner, is disabled with the hint, and import stays available. Reading the stored catalog (`refresh: false`) is local and still allowed.
- **Pack Builder builds:** "Build this pack" and "Run again" / "Resume build" are disabled, and refuse before invoking `builder_start_build` / `builder_run_job`. A build already running when Work offline is switched on is not stopped; this remains a UI request gate, as `readerOfflineMode.ts` states.
- **Chat:** only a model server on this computer (a localhost endpoint) may be asked while offline. A hosted provider or a local-network server cannot be reviewed, and Send is refused unless the review's locality is "this device".
- **Tests:** `privacyClaims.test.mjs` gains "official catalog checks, downloads, builds and chat to a network model are blocked while Work offline is on". Removing the chat block makes it fail. Desktop: 189 node tests pass, and lint passes.
