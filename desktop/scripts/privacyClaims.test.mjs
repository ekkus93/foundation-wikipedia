// Backs (or pins down) the desktop privacy copy in SettingsPages.tsx
// (PrivacySettings). TypeScript-side guarantees only: native (Rust) behaviour
// is audited in docs/REM_016_DESKTOP_PRIVACY_CLAIMS_AUDIT_2026-12-18.md.
// Several checks read source text on purpose: the gates live inside React
// components that node cannot mount, so these fail if a gate is removed.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { isolatedReaderDocument, mathFontStyle } from "../src/readerLayout.ts";
import { offlineActions } from "../src/offlineArticle.ts";
import { outsideLinkBlocked } from "../src/articleLinks.ts";

const root = new URL("../", import.meta.url);
const read = (path) => readFileSync(new URL(path, root), "utf8");
const srcFiles = readdirSync(new URL("src/", root)).filter((f) => /\.(ts|tsx)$/.test(f));
const stripComments = (text) => text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:])\/\/.*$/gm, "$1");
const sources = Object.fromEntries(srcFiles.map((f) => [f, stripComments(read(`src/${f}`))]));

// Which source files call each native command that can reach the network.
function callers(command) {
  // invokeChanging (libraryChanges.ts) wraps invoke for library-changing commands.
  const call = new RegExp(`\\binvoke(Changing)?(<[^(]*>)?\\(\\s*"${command}"`);
  return srcFiles.filter((f) => call.test(sources[f])).sort();
}

// ---- Claim: "The app sends no analytics or usage data." --------------------

test("no analytics, telemetry or crash-reporting dependency, and no JS-side HTTP plugin", () => {
  const banned = /sentry|telemetry|analytics|posthog|mixpanel|amplitude|segment|datadog|bugsnag|rollbar|crashlytics|plausible|matomo|fullstory|hotjar|gtag|newrelic|opentelemetry|tauri-plugin-(http|updater|websocket|opener|shell|log|sentry)/i;
  const pkg = JSON.parse(read("package.json"));
  const npm = Object.keys({ ...pkg.dependencies, ...pkg.devDependencies });
  assert.deepEqual(npm.filter((n) => banned.test(n)), []);
  const cargo = read("src-tauri/Cargo.toml");
  const section = cargo.split(/^\[(?!dependencies|build-dependencies)/m)[0] + cargo.split(/^\[(dependencies|build-dependencies)\]/m).slice(1).join("\n");
  const crates = [...section.matchAll(/^([A-Za-z0-9_-]+)\s*=/gm)].map((m) => m[1]);
  assert.ok(crates.includes("tauri"), "parsed the desktop Cargo.toml dependencies");
  assert.deepEqual(crates.filter((n) => banned.test(n)), []);
});

test("no analytics or telemetry crate is anywhere in the desktop's resolved Rust dependency tree", () => {
  // Cargo.lock lists every transitive crate, so this covers more than Cargo.toml.
  const banned = /sentry|telemetry|analytics|posthog|mixpanel|amplitude|datadog|bugsnag|rollbar|crashlytics|plausible|matomo|fullstory|hotjar|newrelic|opentelemetry|tauri-plugin-(http|updater|websocket|opener|shell|log)/i;
  const names = [...read("src-tauri/Cargo.lock").matchAll(/^name = "([^"]+)"/gm)].map((m) => m[1]);
  assert.ok(names.length > 100 && names.includes("tauri"), "parsed the desktop Cargo.lock");
  assert.deepEqual(names.filter((n) => banned.test(n)), []);
});

test("front-end code has no direct network API and index.html loads nothing remote", () => {
  const direct = /\b(fetch\s*\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|importScripts|new Image\s*\()/;
  for (const [file, text] of Object.entries(sources)) assert.doesNotMatch(text, direct, file);
  assert.doesNotMatch(read("index.html"), /(src|href)=["']https?:\/\//i);
});

test("the app window cannot make script network requests (connect-src 'self'); frames have none at all", () => {
  const csp = JSON.parse(read("src-tauri/tauri.conf.json")).app.security.csp;
  assert.match(csp, /(^|; )connect-src 'self'(;|$)/);
  assert.match(csp, /(^|; )default-src 'self'(;|$)/);
  assert.match(csp, /(^|; )font-src 'self' packimage: http:\/\/packimage\.localhost(;|$)/);
  for (const options of [{}, { images: true, links: true }, { images: "pack", links: true }, { images: false }]) {
    const doc = isolatedReaderDocument("<p>x</p>", "standard", "standard", "light", options);
    for (const directive of ["connect-src 'none'", "media-src 'none'", "frame-src 'none'", "form-action 'none'", "default-src 'none'"]) {
      assert.ok(doc.includes(directive), `${directive} for ${JSON.stringify(options)}`);
    }
    // Fonts only from the app's own scheme (the bundled math font), never the network.
    assert.ok(doc.includes("font-src packimage: http://packimage.localhost;"), `font-src for ${JSON.stringify(options)}`);
    assert.doesNotMatch(doc, /font-src[^;]*https?:\/\/(?!packimage\.localhost)/);
    assert.match(doc, /name="referrer" content="no-referrer"/);
  }
});

// ---- Claim: "your question and the article text are not sent until you choose Send." --

test("the chat request is transmitted only from the Send button of the review step", () => {
  assert.deepEqual(callers("send_pack_chat"), ["ArticleChat.tsx"]);
  const chat = sources["ArticleChat.tsx"];
  assert.equal(chat.match(/"send_pack_chat"/g).length, 1);
  assert.equal(chat.match(/\bsend\(/g).length, 2, "definition plus exactly one call");
  assert.match(chat, /onClick=\{\(\) => void send\(preview\)\}>Send<\/button>/);
  // Submitting the question form only prepares a review; it never sends.
  assert.match(chat, /onSubmit=\{\(event\) => \{ event\.preventDefault\(\); void review\(\); \}\}/);
  const review = chat.slice(chat.indexOf("async function review()"), chat.indexOf("async function send("));
  assert.match(review, /"prepare_pack_chat"/);
  assert.doesNotMatch(review, /send_pack_chat|send\(/);
  // The review shows the destination before Send exists.
  assert.match(chat, /This will be sent to \{preview\.destination\}/);
  assert.match(chat, /Nothing was sent\./);
});

test("hosted connection test is the only other hosted request, is labelled as sending, and is blocked offline", () => {
  assert.deepEqual(callers("check_hosted_ai_connection"), ["HostedAiSettings.tsx"]);
  const hosted = sources["HostedAiSettings.tsx"];
  assert.match(hosted, /disabled=\{busy \|\| offline \|\| !configured\[provider\]/);
  assert.match(hosted, /Test connection \(sends a short test message\)/);
});

// ---- Claim: "Nothing is requested while Work offline is on." ----------------

test("every network-capable command is called only from the files audited for offline gating", () => {
  // If this list changes, re-audit docs/REM_016_DESKTOP_PRIVACY_CLAIMS_AUDIT_2026-12-18.md.
  const expected = {
    search_wikipedia: ["OnlineReader.tsx"],
    open_wikipedia_page: ["OnlineReader.tsx"],
    av_stream: ["OnlineReader.tsx"], // computes URLs only; the player streams
    open_external_link: ["OnlineReader.tsx"],
    send_pack_chat: ["ArticleChat.tsx"],
    check_hosted_ai_connection: ["HostedAiSettings.tsx"],
    begin_local_ai_model_discovery: ["AiAssistantSettings.tsx"],
    discover_local_ai_models: ["AiAssistantSettings.tsx"],
    test_local_ai_model: ["AiAssistantSettings.tsx"],
    save_offline_article: ["OfflineArticlePanel.tsx"],
    // Gated on Work offline since the owner's decision (2026-12-18).
    builder_official_catalog: ["OfflinePacksSettings.tsx", "PackBuilder.tsx"],
    builder_install_official: ["OfflinePacksSettings.tsx", "PackBuilder.tsx"],
    builder_start_build: ["PackBuilder.tsx"],
    builder_run_job: ["PackBuilder.tsx"],
  };
  for (const [command, files] of Object.entries(expected)) assert.deepEqual(callers(command), files, command);
});

test("online search and article opening are skipped or told 'offline' when Work offline is on", () => {
  const reader = sources["OnlineReader.tsx"];
  // The native call receives the live offline flag, and the reader returns
  // before issuing online work.
  assert.match(reader, /"search_wikipedia", \{ query: requestedQuery, project, offline: offline \|\| !connected \|\| !navigator\.onLine \}/);
  assert.match(reader, /offline: offline \|\| !connected \|\| !navigator\.onLine/);
  const open = reader.slice(reader.indexOf("if (busy || offlineMode.getSnapshot()"), reader.indexOf("if (busy || offlineMode.getSnapshot()") + 200);
  assert.match(open, /return;/);
  // Late responses are dropped if offline was switched on meanwhile.
  assert.ok(reader.match(/offlineMode\.getSnapshot\(\)\) return;/g).length >= 2);
  // Bookmark reopening and article links must not bypass the switch.
  assert.match(reader, /const fromPack = offlineMode\.getSnapshot\(\) \|\| !connected/);
  assert.match(reader, /Linked articles cannot be opened while offline/);
});

test("images and formulas are not allowed in the article frame when Work offline is on", () => {
  const reader = sources["OnlineReader.tsx"];
  assert.match(reader, /const imagesAllowed = !offline && connected;/);
  assert.match(reader, /images: snapshot\.source === "pack" \? "pack" : imagesAllowed && snapshot\.source === "online"/);
  // Formula images are ordinary <img> elements from Wikimedia's math host.
  const html = '<p>E=mc<span class="mwe-math-element"><img class="mwe-math-fallback-image-inline" src="https://wikimedia.org/api/rest_v1/media/math/render/svg/abc"></span></p>'
    + '<img src="https://upload.wikimedia.org/wikipedia/commons/a/a1/X.png"><video src="https://upload.wikimedia.org/v.webm"></video>';
  const off = isolatedReaderDocument(html, "standard", "standard", "light", { images: false, links: true });
  assert.match(off, /img-src 'none'/);
  assert.match(off, /media-src 'none'/);
  assert.match(off, /img,video,audio\{display:none\}/);
  assert.match(off, /default-src 'none'/);
  const csp = off.match(/content="([^"]*)"/)[1];
  assert.doesNotMatch(csp, /wikimedia/);
  // Pack articles use only the app's own scheme, never Wikimedia, even offline.
  const pack = isolatedReaderDocument(html, "standard", "standard", "light", { images: "pack", links: true });
  assert.doesNotMatch(pack.match(/content="([^"]*)"/)[1], /wikimedia/);
});

test("audio/video and outside links do not start while Work offline is on", () => {
  assert.equal(outsideLinkBlocked("https://commons.wikimedia.org/wiki/File:A.webm", false), "Playing this needs an Internet connection.");
  assert.equal(outsideLinkBlocked("https://example.org/", false), "This link needs an Internet connection.");
  const reader = sources["OnlineReader.tsx"];
  assert.match(reader, /outsideLinkBlocked\(action\.url, !offlineMode\.getSnapshot\(\) && connected && navigator\.onLine\)/);
  assert.match(reader, /if \(offline \|\| !connected\) setAv\(null\);/);
  const accept = reader.slice(reader.indexOf("function acceptAvDisclosure()"), reader.indexOf("async function openExternalLink"));
  assert.match(accept, /offlineMode\.getSnapshot\(\)/);
  assert.match(accept, /Playing this needs an Internet connection\./);
});

test("saving an article for offline use is blocked while Work offline is on", () => {
  const status = { availability: "online", saved: null };
  assert.equal(offlineActions(status, true, "online").saveBlockedReason, "Turn off Work offline to download it.");
  assert.match(sources["OfflineArticlePanel.tsx"], /disabled=\{actions\.done \|\| actions\.saveBlockedReason !== null \|\| busy\}/);
});

test("under Work offline, discovery and tests reach only a server on this computer; a LAN one is disabled and cancelled", () => {
  const ai = sources["AiAssistantSettings.tsx"];
  // The same rule chat follows: localhost stays reachable, a LAN server does not.
  assert.match(ai, /const blocked = !localServerAllowed\(offline, endpoint\);/);
  assert.match(ai, /disabled=\{saving \|\| busy \|\| testing \|\| blocked\}>\{busy \? "Discovering models…"/);
  assert.match(ai, /if \(!localServerAllowed\(offlineMode\.getSnapshot\(\), endpointRef\.current\)\) \{\s*cancelActiveDiscovery\(\);\s*cancelActiveProbe\(\);/);
  // Every request re-checks the rule before and after it runs.
  assert.doesNotMatch(ai, /(?<!localServerAllowed\()offlineMode\.getSnapshot\(\)/);
});

// ---- Claim: "visit history (off by default)" -------------------------------

test("the front end only enables history through the explicit toggle and never sets it itself", () => {
  const using = srcFiles.filter((f) => /set_reader_history_enabled/.test(sources[f]));
  assert.deepEqual(using, ["App.tsx"]);
  const app = sources["App.tsx"];
  assert.equal(app.match(/"set_reader_history_enabled"/g).length, 1);
  assert.match(app, /"set_reader_history_enabled", \{ enabled \}/);
  const fn = app.slice(app.indexOf("async function changeHistoryEnabled(enabled: boolean)"));
  assert.match(fn.slice(0, 400), /historyEnabled === null/);
  // While the stored value is unknown the UI shows no "on" state.
  assert.match(app, /useState<boolean \| null>\(null\)/);
});

test("official catalog checks, downloads, builds and chat to a network model are blocked while Work offline is on", async () => {
  const { chatAllowedOffline, workOfflineHint } = await import("../src/readerOfflineMode.ts");
  // Only a model server on this computer may answer offline.
  assert.equal(chatAllowedOffline({ provider: "local", localhost: true }), true);
  assert.equal(chatAllowedOffline({ provider: "local", localhost: false }), false);
  assert.equal(chatAllowedOffline({ provider: "openai", localhost: false }), false);
  assert.equal(workOfflineHint("build"), "Turn off Work offline to build.");
  const app = sources["App.tsx"];
  assert.match(app, /<WorkOfflineContext\.Provider value=\{workOffline\}>/);
  const builder = sources["PackBuilder.tsx"];
  // Each network action refuses before invoking, and its button is disabled.
  assert.match(builder, /if \(refresh && offline\) \{[^}]*workOfflineHint\("check for official packs"\)/);
  assert.match(builder, /async function install\(pack: OfficialPack\) \{\s*if \(offline\)/);
  assert.match(builder, /if \(offline\) return workOfflineHint\("build"\);\s*await invoke\("builder_run_job"/);
  assert.match(builder, /if \(offline\) return workOfflineHint\("build"\);\s*const jobId = await invoke<string>\("builder_start_build"/);
  assert.match(builder, /disabled=\{working !== null \|\| offline\}/);
  assert.match(builder, /disabled=\{busy \|\| !summary\.fits \|\| offline\}/);
  const packs = sources["OfflinePacksSettings.tsx"];
  assert.match(packs, /const downloadVolume = \(lineage: string\) => run\(async \(\) => \{\s*setConfirmDownload\(null\);\s*if \(offline\) return/);
  assert.match(packs, /if \(action\.kind === "download-official-volume"\) \{\s*if \(offline\)/);
  assert.match(sources["PackImagesBanner.tsx"], /disabled=\{offline && action\.kind === "download-official-volume"\}/);
  const chat = sources["ArticleChat.tsx"];
  assert.match(chat, /if \(blockedOffline\) throw new Error/);
  assert.match(chat, /async function send\(pending: ChatPreview\) \{\s*if \(offline && pending\.locality !== "this device"\)/);
  assert.match(chat, /disabled=\{busy \|\| !question\.trim\(\) \|\| !choice \|\| blockedOffline\}/);
});

test("the chat wording promises only what the code keeps: question and text wait for Send", () => {
  for (const file of ["ArticleChat.tsx", "ReaderChatProviderStatus.tsx", "SettingsPages.tsx"]) {
    assert.doesNotMatch(sources[file], /othing is sent until/, file);
    assert.match(sources[file], /your question and the article text are not sent until/i, file);
  }
  // The review step's only request to a model server is its model list.
  assert.match(sources["SettingsPages.tsx"], /only asks that server which models it has/);
});

test("the math font loads from the app's own scheme at the platform's address only (REM-014.3)", () => {
  assert.equal(
    mathFontStyle(false),
    '@font-face{font-family:"STIX Two Math";src:url(packimage://localhost/fonts/stix_two_math.otf)}math{font-family:"STIX Two Math",math}',
  );
  assert.match(mathFontStyle(true), /src:url\(http:\/\/packimage\.localhost\/fonts\/stix_two_math\.otf\)\}/);
  assert.doesNotMatch(mathFontStyle(false), /http/);
});
