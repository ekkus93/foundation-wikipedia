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
- Pack Builder dump downloads: closed in the section below.
- Cancel is best effort for downloads done inside `wiki-ffi`: they stop at their next cancel check.

## Pack Builder dump downloads (follow-up)

### Audit

The desktop starts exactly one public-dump transfer: `builder_rebase_definition` fetches the SHA256SUMS checksum list (`InventoryCurl::fetch_verified_inventory`). Dump members are never downloaded by the desktop (`builder_import_source` reads a file the user already has; the build commands read local files). Member and byte-range downloads (`stage_verified_member`, `fetch_member_range`) are used only by the `wiki-pack` command line tool.

### Design

- `crates/wiki-source/src/public_dump_https.rs`: `InventoryCurl::with_cancel(CancelCheck)`, the same check type as `CurlTransport`. All three transfers (checksum list, member stream, byte range) read it before curl starts (no process is spawned when cancelled), while curl runs (a watcher thread polls every 25 ms and kills curl, so a blocked read ends at once, also in the middle of a large member), and after curl exits (a finished reply is dropped). New `Cancelled` variants on `InventoryFetchError`, `MemberFetchError` and `RangeFetchError`.
- Partial downloads: a cancelled member stream ends as a failed read, so the staging writer publishes nothing and the member is not reported complete; the next run downloads it again (member downloads were already not resumable; the byte-range resume path keeps its verified shard prefix and only returns no bytes for the cancelled chunk).
- The command line is unchanged: without `with_cancel` there is no check and no watcher thread.
- `desktop/src-tauri/src/pack_builder.rs`: `builder_rebase_definition` takes a gate request before it can start (refused while Work offline is on), passes `request.check()` to `InventoryCurl::with_cancel`, reports a stopped download as "The checksum list download was stopped. Nothing was changed." and drops a late result with `request.deliver`.

### Tests

- Failing first (`test(rem-018)` commit): `desktop/scripts/workOfflineNative.test.mjs` requires `builder_rebase_definition` to take a gate request and every `InventoryCurl::new()` in desktop sources to be followed by `with_cancel`.
- `workOfflineNative.test.mjs` was missing from the `npm test` list in `package.json`, so the build never ran it; it is added.
- Rust, `wiki-source` (fake curl script, no network): a transfer started after cancel never spawns curl (checksum list, member, range); cancelling kills a checksum download that would take 10 s; cancelling a member download that stalls after part of the body stops it, publishes no member file, and the same download succeeds afterwards; cancelling a range request returns no bytes.
- Rust, desktop `network_gate`: a checksum download of a cancelled request makes no request.
- As before, the Rust tests need the new API, so they are in the fix commit.

### Local results

- `cargo test -p wiki-source --locked` 464 unit tests pass (plus integration tests); `cargo test -p wiki-pack --locked` pass; `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --locked -- -D warnings` clean.
- `desktop`: `npm run lint` clean; `npm run build` 232 Node tests pass, 0 fail. `desktop/src-tauri`: `cargo +1.90.0 test --locked` 81 passed. Desktop Rust was not run through rustfmt.

## Review fix (2026-12-21)

`builder_rebase_definition` passed its whole result through `request.deliver`, which also covers the local definition rebase that runs after the download. Switching Work offline on after the download finished but before the rebase was saved would report "the request was stopped" for a rebase that had been saved. The download already drops a reply that ends after the switch (`InventoryCurl` checks after curl exits), so the command now returns its own result. Desktop `cargo +1.90.0 test --locked`: 81 passed; `workOfflineNative.test.mjs`: 5 passed.

## CI

Exact head `2ee94da5de9c8964ac61d9a666a5f79c05d2f531` (test `d1ef79a6`, fix `7281e9e0`, this doc): Rust workspace 50903504029, Desktop launch smoke 50903504228, Desktop Windows and macOS 50903504113 and Platform shells 50903504010 succeeded. Android FFI bridge 50903504063 failed on its first attempt in one emulator UI test, `SavedContentUiTest.bookmarkingAndOpeningHistoryReturnToTheReader` (a 30 s Compose timeout); the change touches no Android code and the curl transport is not used on Android. The same job, re-run on the same head, succeeded.

Pack Builder follow-up, exact head `0ae81539a9639775710bbb7c9cccc98f1820d9ad` (test `72a5f859`, fix): Rust workspace 50911444526, Android FFI bridge 50911444370, Desktop launch smoke 50911444233, Desktop Windows and macOS 50911444456, Platform shells 50911444368, all succeeded.

Review fix, exact head `05735d859d5e462c17ac047733c2fe6e75c6bb5c` (fix `89166b97` and the docs commit): Rust workspace 50911843130, Desktop launch smoke 50911843452, Desktop Windows and macOS 50911843121, Platform shells 50911843149, all succeeded.
