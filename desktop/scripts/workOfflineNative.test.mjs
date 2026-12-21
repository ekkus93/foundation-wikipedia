// REM-018.2: Work offline must reach the native side, which stops requests
// already in flight (the front end can only ignore their results).
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { ReaderOfflineMode, syncNativeWorkOffline } from "../src/readerOfflineMode.ts";

const root = new URL("../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");

test("the native side is told the remembered switch at start and every change after", () => {
  const mode = new ReaderOfflineMode({ getItem: () => "1", setItem() {} });
  const sent = [];
  const stop = syncNativeWorkOffline(mode, (offline) => sent.push(offline));
  assert.deepEqual(sent, [true], "a restart with Work offline remembered tells native at once");
  mode.setOffline(false);
  mode.setOffline(true);
  assert.deepEqual(sent, [true, false, true]);
  stop();
  mode.setOffline(false);
  assert.deepEqual(sent, [true, false, true], "no report after the sync is stopped");
});

test("a failed report to native never breaks the switch", () => {
  const mode = new ReaderOfflineMode();
  const stop = syncNativeWorkOffline(mode, () => { throw new Error("ipc down"); });
  assert.doesNotThrow(() => mode.setOffline(true));
  assert.equal(mode.getSnapshot(), true);
  stop();
});

test("App reports the switch to the native command set_work_offline", () => {
  const app = read("src/App.tsx");
  assert.match(app, /syncNativeWorkOffline\(offlineMode,[\s\S]{0,120}"set_work_offline"/);
});

test("every Rust command that can reach the network takes a network gate request", () => {
  const files = { "src-tauri/src/lib.rs": ["search_wikipedia", "open_wikipedia_title", "open_wikipedia_page"],
    "src-tauri/src/saved_offline.rs": ["save_offline_article"],
    "src-tauri/src/pack_builder.rs": ["builder_official_catalog", "builder_install_official", "spawn_run", "builder_rebase_definition"],
    "src-tauri/src/pack_chat.rs": ["send_pack_chat"],
    "src-tauri/src/hosted_ai_keys.rs": ["check_hosted_ai_connection"],
    "src-tauri/src/local_ai.rs": ["discover_local_ai_models", "test_local_ai_model"] };
  for (const [file, names] of Object.entries(files)) {
    const text = read(file);
    for (const name of names) {
      const at = text.search(new RegExp(`fn ${name}\\b`));
      assert.ok(at >= 0, `${file} has ${name}`);
      assert.match(text.slice(at, at + 2500), /gate|NetworkGate|begin_download|begin_local_request/, `${name} registers with the network gate`);
    }
  }
  // Only lib.rs's gated_transport may build a bare transport: the fallback for
  // a request made with Work offline already on, which sends nothing.
  const bare = {};
  for (const f of readdirSync(new URL("src-tauri/src/", root)).filter((n) => n.endsWith(".rs") && n !== "network_gate.rs")) {
    const count = (read(`src-tauri/src/${f}`).replace(/#\[cfg\(test\)\][\s\S]*$/, "").match(/CurlTransport::new/g) ?? []).length;
    if (count) bare[f] = count;
  }
  assert.deepEqual(bare, { "lib.rs": 1 });
});

test("a dump checksum list download is gated and uses a cancellable transfer", () => {
  const text = read("src-tauri/src/pack_builder.rs").replace(/#\[cfg\(test\)\][\s\S]*$/, "");
  const at = text.search(/fn builder_rebase_definition\b/);
  const body = text.slice(at, at + 3500);
  assert.match(body, /\.begin\(/, "the rebase command takes a gate request");
  assert.match(body, /InventoryCurl::new\(\)\s*\.with_cancel\(/, "its transfer is cancellable");
  // No other desktop file may start a dump transfer without a cancel check.
  for (const f of readdirSync(new URL("src-tauri/src/", root)).filter((n) => n.endsWith(".rs"))) {
    const code = read(`src-tauri/src/${f}`).replace(/#\[cfg\(test\)\][\s\S]*$/, "");
    for (const m of code.matchAll(/InventoryCurl::new\(\)(\s*\.with_cancel)?/g)) {
      assert.ok(m[1], `${f}: InventoryCurl::new() must be followed by with_cancel`);
    }
  }
});
