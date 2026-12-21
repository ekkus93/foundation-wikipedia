# REM-018.2: Work offline stops requests already in flight (2026-12-21)

## What was wrong

`REM_018_2_DESKTOP_PRIVACY_TESTS_2026-12-21.md` found that turning on Work offline on desktop refused new requests but did not stop one already running. The front end dropped a late result, but the native request kept using the network until it finished.

## Network paths (desktop)

| Path | Command | Stopped by Work offline through |
|---|---|---|
| Online search, article by title, article by page ID | `search_wikipedia`, `open_wikipedia_title`, `open_wikipedia_page` | curl transport cancel check: the curl process is killed |
| Save an article with its images | `save_offline_article` | the save's cancel flag |
| Official catalog refresh, official pack download | `builder_official_catalog` (refresh), `builder_install_official` | the download's cancel flag |
| Pack Builder build (articles, images) | `builder_start_build`, `builder_run_job` | job cancel plus the transport cancel check |
| Chat to a model on the local network or the internet | `send_pack_chat` | the chat's cancel (a model on this computer is not stopped) |
| Hosted model connection test | `check_hosted_ai_connection` | cancellation token |
| Local AI discovery and test | `discover_local_ai_models`, `test_local_ai_model` | cancellation token, only for a server not on this computer |
| Images, formulas, audio/video, links in the article frame | webview, not native requests | already removed from the frame and the player on the switch (`OnlineReader.tsx`), unchanged |

## Design

- `crates/wiki-source/src/online_curl.rs`: `CurlTransport::with_cancel(CancelCheck)`. The check is read before the request starts, every 25 ms while curl runs (a watcher thread kills the curl process), during retry waits, and after curl exits. A request cancelled at any of these points returns `CurlTransportError::Cancelled` and never returns its body, so nothing late is shown or cached.
- `desktop/src-tauri/src/network_gate.rs`: one `NetworkGate` shared by all commands. A command calls `begin(on_cancel)` before it can touch the network; this fails with "Work offline is on; no network request was made" while the switch is on. The returned `Request` is dropped when the work ends. `set_work_offline(true)` records the switch and, under the same lock, runs every running request's stop action, so no request can start between the check and the registration. `Request::deliver` turns a result that finished after the switch into "Work offline was turned on; the request was stopped".
- `desktop/src/readerOfflineMode.ts` `syncNativeWorkOffline`, started in `App.tsx`: reports the switch to `set_work_offline` at start (the remembered value) and after each change. A failed report never breaks the switch; the front end gate stays.
- `privacyClaims.test.mjs` is unchanged; its command inventory still holds.

## Tests

- Regression test first (`a996e77d`): `desktop/scripts/workOfflineNative.test.mjs`, which failed before the fix (`syncNativeWorkOffline` did not exist).
- It checks: native is told the remembered value at start and each change; a failing report does not break the switch; `App.tsx` calls `set_work_offline`; every network command above registers with the gate; no bare `CurlTransport::new()` outside the gate's fallback.
- Rust, `wiki-source` (fake curl script, no network): a request started after cancel never spawns curl; cancelling kills a curl that would answer after 10 s and returns well before it; a reply that finishes after cancel is not returned; cancelling ends a 60 s retry wait.
- Rust, desktop `network_gate`: the switch cancels every running request and runs its stop action; no request starts while offline and requests work again after it is off; a result finished after the switch is not delivered; finished requests are forgotten; a gated transport of a cancelled request makes no request.
- The Rust failing-first step was not possible as a separate commit: those tests need the new API to compile. They are in the fix commit.

## Local results

- `desktop`: `npm run lint` clean; `npm run build` (includes the Node tests) 227 pass, 0 fail.
- `desktop/src-tauri`: `cargo +1.90.0 test --locked` 79 passed.
- `wiki-source`: `cargo test -p wiki-source --locked` all pass (460 unit tests); `cargo fmt --all -- --check` clean; `cargo clippy -p wiki-source --all-targets --locked -- -D warnings` clean.
- Desktop Rust was not run through rustfmt.

## Left open

- No packet capture or real-network run was done; cancellation is shown with fake curl and fake flags.
- Pack Builder dump-member and inventory downloads (`public_dump_https`) are not run by the build commands above and were not wired; they sit behind UI actions already gated on Work offline. Not audited further here.
- Cancel is best effort for downloads done inside `wiki-ffi`: they stop at their next cancel check.

## CI

Recorded after the push.
