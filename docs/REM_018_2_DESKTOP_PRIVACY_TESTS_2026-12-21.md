# REM-018.2 gap 4: desktop privacy copy tests (2026-12-21)

Register gap 4 (`REM_018_2_REQUIREMENTS_REGISTER_2026-12-18.md`) asked for a test or audit behind each desktop privacy promise. REM-016 (`REM_016_DESKTOP_PRIVACY_CLAIMS_AUDIT_2026-12-18.md`) already audited the four promises and added `desktop/scripts/privacyClaims.test.mjs`; the Work offline gaps it found were fixed (`77509fd6`). This pass re-checked each promise against the current code and added tests for the two parts that were only read, not run. No promise was found false, so no production code changed.

Copy shown in `desktop/src/SettingsPages.tsx` (`PrivacySettings`, lines 92-99), `ArticleChat.tsx`, `ReaderChatProviderStatus.tsx`.

| Promise | Verdict | Tests |
|---|---|---|
| "The app sends no analytics or usage data" | True | `privacyClaims.test.mjs`: "no analytics, telemetry or crash-reporting dependency, and no JS-side HTTP plugin" (package.json, Cargo.toml); "front-end code has no direct network API…"; "the app window cannot make script network requests…" (CSP). **New:** "no analytics or telemetry crate is anywhere in the desktop's resolved Rust dependency tree" scans every crate in `src-tauri/Cargo.lock`, so transitive dependencies are covered. |
| "Your question and the article text are not sent until you choose Send" | True | "the chat request is transmitted only from the Send button of the review step"; "hosted connection test is the only other hosted request…"; "the chat wording promises only what the code keeps". |
| "Nothing is requested while Work offline is on" (search, articles, images, formulas, audio/video, links, saving, catalog, builds, chat) | True | "online search and article opening…"; "images and formulas are not allowed in the article frame…"; "audio/video and outside links…"; "saving an article…"; "under Work offline, discovery and tests reach only a server on this computer…"; "official catalog checks, downloads, builds and chat to a network model are blocked…"; "every network-capable command is called only from the files audited" (inventory). Rust: `desktop_page_and_title_share_revision_pinned_html_but_not_metadata` (offline page and title make no HTTP call). **New Rust test:** `online_search_makes_no_request_while_work_offline_is_on` runs the desktop's `fetch_search` with `NetworkState::Offline` and a queued response, and asserts zero transport calls and the response unused. |
| "visit history (off by default)" | True | Rust `visit_history_is_opt_in_bounded_and_independent_of_bookmarks` (fresh store: history off, a visit records nothing). Node: "the front end only enables history through the explicit toggle and never sets it itself". |

## Left open

- Work offline is a request gate, not a cancellation: a request already in flight when it is switched on is not stopped (stated in `readerOfflineMode.ts`).
- The Node tests for gates inside React components read source text, because node cannot mount the components. They were mutation-checked in REM-016. The chat Send/offline gate and the hosted/catalog/build gates have no native offline parameter; enforcement there is the UI gate only (`send_pack_chat` takes no offline flag). A native guard would be a product decision and was not added.
- "No analytics" for native code is shown by the dependency lists and the lockfile scan, not by observing traffic; no packet capture was done.
- Android's equivalent copy is not covered here.
