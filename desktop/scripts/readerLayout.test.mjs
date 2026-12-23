import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import {
  ARTICLE_FRAME_SANDBOX, isReaderTextSize, isReaderWidth, parseReaderLayout, isolatedReaderDocument,
} from "../src/readerLayout.ts";

test("reading layout accepts only bounded enumerated persisted values", () => {
  assert.deepEqual(parseReaderLayout(["standard", "narrow"]), ["standard", "narrow"]);
  assert.deepEqual(parseReaderLayout(["large", "wide"]), ["large", "wide"]);
  for (const bad of [null, {}, [], ["small"], ["small", "wide", "extra"],
    ["huge", "narrow"], ["large", "100vw"], ["small", null],
    ["small", "wide; background:url(https://example.com)"]]) {
    assert.throws(() => parseReaderLayout(bad), /Invalid saved reading layout/);
  }
  assert.equal(isReaderTextSize("small"), true);
  assert.equal(isReaderTextSize("21px"), false);
  assert.equal(isReaderWidth("wide"), true);
  assert.equal(isReaderWidth(undefined), false);
});

test("isolated preview changes size and width but never interpolates untrusted CSS", () => {
  const article = "<h1>Physics</h1><p>Body</p>";
  const narrow = isolatedReaderDocument(article, "small", "narrow");
  const wide = isolatedReaderDocument(article, "large", "wide");
  const standard = isolatedReaderDocument(article, "standard", "standard");
  assert.match(narrow, /font:15px\/1\.6/);
  assert.match(narrow, /max-width:58ch/);
  assert.match(wide, /font:20px\/1\.6/);
  assert.match(wide, /max-width:96ch/);
  assert.match(standard, /font:17px\/1\.6/);
  assert.match(standard, /max-width:74ch/);
  assert.match(wide, /default-src 'none'/);
  assert.match(wide, /frame-src 'none'/);
  assert.match(wide, /<h1>Physics<\/h1>/);
  const attack = "large; background:url(https://example.com)";
  const safe = isolatedReaderDocument(article, attack, attack);
  assert.equal(safe, standard);
  assert.equal(safe.includes(attack), false);
  assert.equal(safe.includes("https://example.com"), false);
});


test("sandboxed preview honors explicit and system themes without CSS injection", () => {
  const html = "<p>Physics</p>";
  const light = isolatedReaderDocument(html, "standard", "standard", "light");
  const dark = isolatedReaderDocument(html, "standard", "standard", "dark");
  const system = isolatedReaderDocument(html, "standard", "standard", "system");
  assert.match(light, /html\{background:#ffffff\}/);
  assert.match(light, /color:#202122/);
  assert.match(dark, /html\{background:#202122\}/);
  assert.match(dark, /color:#eaecf0/);
  assert.match(system, /prefers-color-scheme: dark/);
  assert.match(system, /color:#eaecf0/);
  assert.doesNotMatch(light, /prefers-color-scheme/);
  assert.doesNotMatch(dark, /prefers-color-scheme/);
  const injection = "dark; background:url(https://example.com)";
  const safe = isolatedReaderDocument(html, "standard", "standard", injection);
  assert.equal(safe, light);
  assert.doesNotMatch(safe, /example.com/);
  assert.match(safe, /default-src 'none'/);
});

test("online article documents load only Wikimedia images and the hash-pinned link script", async () => {
  const { LINK_MESSAGE_KEY, LINK_SCRIPT, LINK_SCRIPT_HASH, IMAGE_SOURCES, PACK_IMAGE_SOURCES } = await import("../src/readerLayout.ts");
  const { createHash } = await import("node:crypto");
  const { readFileSync } = await import("node:fs");
  const digest = createHash("sha256").update(LINK_SCRIPT).digest("base64");
  assert.equal(LINK_SCRIPT_HASH, `'sha256-${digest}'`);
  // The srcdoc frame inherits the app window's CSP, which must allow the
  // same script hash and image hosts (and nothing broader).
  const csp = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url))).app.security.csp;
  assert.match(csp, new RegExp(`script-src 'self' ${LINK_SCRIPT_HASH.replace(/[+/=]/g, "\\$&")};`));
  assert.ok(csp.includes(`img-src 'self' data: ${IMAGE_SOURCES} ${PACK_IMAGE_SOURCES};`), csp);
  assert.doesNotMatch(csp, /unsafe-inline'[^;]*script|script-src[^;]*unsafe/);

  const html = "<p>Physics</p>";
  const online = isolatedReaderDocument(html, "standard", "standard", "light", { images: true, links: true });
  assert.match(online, /img-src https:\/\/upload\.wikimedia\.org https:\/\/thumb\.wikimedia\.org https:\/\/wikimedia\.org;/);
  assert.ok(online.includes(`script-src ${LINK_SCRIPT_HASH}`));
  assert.ok(online.includes(`<script>${LINK_SCRIPT}</script>`));
  assert.match(online, new RegExp(LINK_MESSAGE_KEY));
  assert.doesNotMatch(online, /pointer-events:none/);
  assert.match(online, /\.infobox\{float:right/);
  // Offline or text-only: no images, no script, inert links.
  const offline = isolatedReaderDocument(html, "standard", "standard", "light", { images: false });
  assert.match(offline, /img-src 'none'/);
  assert.match(offline, /script-src 'none'/);
  assert.doesNotMatch(offline, /<script/);
  assert.match(offline, /a\{pointer-events:none\}/);
  for (const bad of [1, "yes", null]) {
    const doc = isolatedReaderDocument(html, "standard", "standard", "light", { links: bad });
    assert.match(doc, /script-src 'none'/);
    const images = isolatedReaderDocument(html, "standard", "standard", "light", { images: bad });
    assert.match(images, /img-src 'none'/);
  }
  // A pack article loads only the pack's own images, never Wikimedia's.
  const pack = isolatedReaderDocument(html, "standard", "standard", "light", { images: "pack", links: true });
  assert.match(pack, /img-src packimage: http:\/\/packimage\.localhost;/);
  assert.doesNotMatch(pack, /wikimedia\.org/);
  assert.match(pack, /img\{max-width:100%;height:auto\}/);
});

test("SEC-001: article frames are sandboxed with scripts only, never same-origin", () => {
  assert.equal(ARTICLE_FRAME_SANDBOX, "allow-scripts");
  const sources = readdirSync(new URL("../src", import.meta.url))
    .filter((name) => /\.(tsx?|html)$/.test(name))
    .map((name) => [name, readFileSync(new URL(`../src/${name}`, import.meta.url), "utf8")]);
  for (const [name, text] of sources) {
    // No frame anywhere may get same-origin access or more than scripts.
    // (In a string, that is; comments may explain why not.)
    assert.ok(!/["'`][^"'`\n]*(allow-same-origin|allow-top-navigation|allow-popups|allow-forms)/.test(text), name);
    for (const match of text.matchAll(/<iframe\b[\s\S]*?(\/>|<\/iframe>)/g)) {
      assert.match(match[0], /sandbox=\{ARTICLE_FRAME_SANDBOX\}/, `${name}: every iframe uses the article sandbox`);
    }
  }
  const reader = sources.find(([name]) => name === "OnlineReader.tsx")[1];
  assert.match(reader, /sandbox=\{ARTICLE_FRAME_SANDBOX\}/);
});

test("the floating reader-actions button never covers the page content", () => {
  const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  const rule = (selector) => {
    const match = css.match(new RegExp(`(?:^|\\n)${selector.replace(/[.]/g, "\\.")} \\{([^}]*)\\}`));
    assert.ok(match, `${selector} rule`);
    return match[1];
  };
  const px = (declarations, property) => {
    const match = declarations.match(new RegExp(`(?:^|[;\\s])${property}:\\s*(\\d+)px`));
    assert.ok(match, `${property} in ${declarations}`);
    return Number(match[1]);
  };
  const hub = rule(".hub");
  const fab = rule(".fab");
  // The hub is fixed to the viewport's right edge, so the page must keep that
  // strip clear at every window width (min 700), whichever text size is set.
  const needed = px(hub, "right") + px(fab, "width");
  const columns = rule(".columns");
  assert.match(columns, /padding:\s*32px 40px 125px/);
  const gutter = columns.match(/padding-right:\s*(\d+)px/);
  assert.ok(gutter && Number(gutter[1]) > needed, "the article columns reserve room for the button");
  const narrow = css.match(/@media \(max-width: 800px\) \{[^\n]*\}/)?.[0] ?? "";
  const narrowPadding = narrow.match(/\.columns \{[^}]*padding:\s*\d+px (\d+)px/)?.[1];
  assert.ok(Number(narrowPadding) > needed, "the narrow layout keeps the gutter too");
});

test("at 320 to 480 px the text column is not narrowed to keep clear of the button", () => {
  // REM-016.3 (2026-12-23): at 320 px the 112 px right gutter left the reader
  // a column of about 180 px. Narrow windows (or 200% zoom and up) lay the
  // button over the page instead, with room below to scroll the text past it.
  const css = readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  // The declarations in force for a one-line selector at a given width.
  const at = (width, selector) => {
    const found = {};
    const apply = (declarations) => {
      for (const declaration of declarations.split(";")) {
        const [property, value] = declaration.split(":").map((part) => part.trim());
        if (!value) continue;
        const sides = value.split(/\s+/);
        if (property === "padding") {
          [found["padding-top"], found["padding-right"] = sides[0], found["padding-bottom"] = sides[0],
            found["padding-left"] = sides[1] ?? sides[0]] = sides;
        } else found[property] = value;
      }
    };
    const own = new RegExp(`(?:^|[{}])\\s*${selector.replace(/\./g, "\\.")} \\{([^}]*)\\}`, "g");
    for (const line of css.split(/\r?\n/)) {
      const media = line.match(/^@media \(max-width: (\d+)px\) \{(.*)\}$/);
      if (line.startsWith("@media") && !(media && width <= Number(media[1]))) continue;
      for (const match of (media ? media[2] : line).matchAll(own)) apply(match[1]);
    }
    return found;
  };
  for (const width of [320, 400, 480]) {
    const columns = at(width, ".columns");
    const sides = parseInt(columns["padding-left"], 10) + parseInt(columns["padding-right"], 10);
    assert.ok(width - sides >= width - 40, `${width} px: ${sides} px of side padding`);
    const clearance = parseInt(at(width, ".hub").bottom, 10) + parseInt(at(width, ".fab").height, 10);
    assert.ok(parseInt(columns["padding-bottom"], 10) >= clearance, "the end of the page scrolls above the button");
    // Keyboard focus scrolled into view must not end up under the button.
    assert.ok(parseInt(at(width, "html")["scroll-padding-bottom"], 10) >= clearance);
    assert.ok(parseInt(at(width, ".fab").width, 10) >= 48, "still a comfortable target");
  }
  // Wider windows keep the gutter beside the button.
  assert.equal(at(700, ".columns")["padding-right"], "112px");
});

test("in dark mode images get a white backing so black line drawings stay readable", () => {
  // REM-019.1 (2026-12-23): a transparent black SVG diagram (Hypotenuse.svg)
  // sat on the dark page and could hardly be seen. Android's reader already
  // backs images with white in dark mode (`:root.dark img{background:#fff}`).
  const article = "<p><img src=\"foundation-media://local/media/x\"></p>";
  const style = (doc) => doc.slice(doc.indexOf("<style>"), doc.indexOf("</style>"));
  const dark = style(isolatedReaderDocument(article, "standard", "standard", "dark", { images: "pack" }));
  const light = style(isolatedReaderDocument(article, "standard", "standard", "light", { images: "pack" }));
  const system = style(isolatedReaderDocument(article, "standard", "standard", "system", { images: "pack" }));
  assert.match(dark, /img\{background:#fff\}/);
  assert.doesNotMatch(light, /img\{background:#fff\}/);
  // Following the system: only inside its dark media query.
  const query = system.slice(system.indexOf("@media (prefers-color-scheme: dark)"));
  assert.match(query, /img\{background:#fff\}/);
  assert.doesNotMatch(system.replace(query, ""), /img\{background:#fff\}/);
});

test("an element infobox's micro periodic table is drawn as small cells, not a wide blank grid", () => {
  // Found on the desktop (2026-12-23): Wikipedia's own stylesheet for this
  // table is stripped, so Sulfur and Silicon showed a 32-column table of
  // element names that was mostly empty near the top of the article.
  const article = "<table class=\"infobox ib-element\"><tr><td><table class=\"periodic-table-32-micro\"><tbody><tr>"
    + "<td><a href=\"#\" title=\"Hydrogen\"><span>Hydrogen</span></a></td><td colspan=\"30\"></td>"
    + "<td><a class=\"mw-selflink selflink\"><span>Helium</span></a></td></tr></tbody></table></td></tr></table>";
  for (const theme of ["light", "dark"]) {
    const doc = isolatedReaderDocument(article, "standard", "standard", theme, { images: "pack" });
    const style = doc.slice(doc.indexOf("<style>"), doc.indexOf("</style>"));
    assert.match(style, /table\.periodic-table-32-micro\{[^}]*display:table/);
    assert.match(style, /\.periodic-table-32-micro td\{[^}]*width:4px[^}]*height:4px[^}]*font-size:0/);
    assert.match(style, /\.periodic-table-32-micro td\[colspan\][^{]*\{[^}]*background:none/);
    assert.match(style, /\.periodic-table-32-micro td:has\(\.selflink\)\{[^}]*background:/);
    // The names stay in the page for screen readers and search.
    assert.match(doc, /<span>Hydrogen<\/span>/);
  }
});
