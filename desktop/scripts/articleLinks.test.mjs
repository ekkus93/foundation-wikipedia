import test from "node:test";
import assert from "node:assert/strict";
import { classifyReaderLink, extractWikiArticleLinks, normalizeWikiHref, localNetworkHost } from "../src/articleLinks.ts";

test("accepts only same-edition article links and normalizes titles", () => {
  assert.equal(normalizeWikiHref("./Albert_Einstein", "enwiki"), "Albert Einstein");
  assert.equal(normalizeWikiHref("/wiki/Gravit%C3%A4t#History", "dewiki"), "Gravität");
  assert.equal(normalizeWikiHref("https://fr.wikipedia.org/wiki/Physique", "frwiki"), "Physique");
  assert.equal(normalizeWikiHref("//ja.wikipedia.org/wiki/%E6%95%B0%E5%AD%A6", "jawiki"), "数学");
});

test("rejects external, unsafe, cross-edition and non-article destinations", () => {
  for (const href of [
    "javascript:alert(1)", "data:text/html,evil", "https://en.wikipedia.org.evil.test/wiki/Physics",
    "https://de.wikipedia.org/wiki/Physics", "http://en.wikipedia.org/wiki/Physics",
    "https://evil@en.wikipedia.org/wiki/Physics", "/w/index.php?title=Physics",
    "./File:Example.svg", "./Category:Physics", "./Talk:Physics", "#Section",
    "./Physics?redirect=no", "./%ZZ", "./%2e%2e/Secret", "./Physics\\evil",
    "/wiki/Physics/../Chemistry", "/wiki/Physics/%2e%2e/Chemistry",
    "https://en.wikipedia.org/wiki/%2e/Physics",
    "//en.wikipedia.org/wiki/Physics/.%2e/Chemistry",
    "./Physics/%2F/Chemistry", "./Physics/%5c/Chemistry",
    "./Physics/%252f/Chemistry", "./Physics/%255c/Chemistry",
    "./Physics/%252e%252e/Chemistry",
    "./Physics/%25252f/Chemistry", "./Physics/%2525255c/Chemistry",
    "./Physics/%25252e%25252e/Chemistry",
    "https://en.wikipedia.org/wiki/Physics/%252e%252e/Chemistry",
    " ./Physics", "./Physics\n", "/wiki/", "./Physics:Special",
  ]) assert.equal(normalizeWikiHref(href, "enwiki"), null, href);
  assert.equal(normalizeWikiHref("./Physics", "xxwiki"), null);
});

test("rejects links that cannot pass the exact-title transport boundary", () => {
  for (const href of [
    "./" + "é".repeat(257), "./" + "猫".repeat(171),
    "./Physics%E2%80%8B", "./Physics%E2%81%A0",
    "./Physics%E2%81%AA", "./Physics%EF%BB%BF",
    "./Physics%EF%B7%90", "./Physics%EF%BF%BE",
    "./Physics%F4%8F%BF%BF", "./Physics\uD800",
  ]) {
    assert.equal(normalizeWikiHref(href, "enwiki"), null, JSON.stringify(href));
  }
  assert.equal(normalizeWikiHref("./" + "é".repeat(256), "enwiki"), "é".repeat(256));
  assert.equal(normalizeWikiHref("./%E7%8C%AB", "jawiki"), "猫");
  assert.equal(normalizeWikiHref("./%F0%9F%90%88", "enwiki"), "🐈");
});

test("accepts fragments as article-only navigation, not privileged iframe navigation", () => {
  assert.equal(normalizeWikiHref("./Quantum_mechanics#History", "enwiki"), "Quantum mechanics");
});


test("extracts article links from an uninstantiated template rather than DOMParser", () => {
  const originalDocument = globalThis.document;
  let templateCreated = 0;
  let parsed = "";
  const anchor = (href, label) => ({
    getAttribute: (name) => name === "href" ? href : null,
    textContent: label,
  });
  const nodes = [
    anchor("./Physics", " Physics "),
    anchor("javascript:alert(1)", "unsafe"),
    anchor("./Physics", "duplicate"),
    anchor("./physics", "case alias"),
    anchor("./Gravit%C3%A4t", " Gravität "),
    anchor("./Chemistry", "Che\u202emistry"),
    anchor("./Biology", "Bio\u0085logy"),
    anchor("./Mathematics", "رياضيات"),
  ];
  globalThis.document = {
    createElement(tag) {
      assert.equal(tag, "template");
      templateCreated += 1;
      return {
        set innerHTML(html) { parsed = html; },
        content: {
          querySelectorAll(selector) {
            assert.equal(selector, "a[href]");
            return nodes;
          },
        },
      };
    },
  };
  try {
    const html = '<img src="https://example.invalid/track"><a href="./Physics">Physics</a>';
    assert.deepEqual(extractWikiArticleLinks(html, "enwiki"), [
      { title: "Physics", label: "Physics" },
      { title: "Gravität", label: "Gravität" },
      { title: "Chemistry", label: "Chemistry" },
      { title: "Biology", label: "Bio logy" },
      { title: "Mathematics", label: "رياضيات" },
    ]);
    assert.equal(parsed, html);
    assert.equal(templateCreated, 1);
    assert.deepEqual(extractWikiArticleLinks(html, "unknown"), []);
    assert.deepEqual(extractWikiArticleLinks("x".repeat(2_000_001), "enwiki"), []);
    // UTF-16 length is below the quota, but UTF-8 payload size exceeds 2 MB.
    assert.deepEqual(extractWikiArticleLinks("é".repeat(1_000_001), "enwiki"), []);
    assert.deepEqual(extractWikiArticleLinks("😀".repeat(600_000), "enwiki"), []);
    assert.equal(templateCreated, 1, "invalid inputs must not parse HTML");
  } finally {
    if (originalDocument === undefined) delete globalThis.document;
    else globalThis.document = originalDocument;
  }
});

test("sanitizes spoofed display labels without splitting supplementary Unicode", () => {
  const originalDocument = globalThis.document;
  const anchors = [
    ["./Physics", "Phy\u200bs\u2060i\ufeffcs\ufdd0\u{10ffff}"],
    ["./Chemistry", "Che\u202emistry"],
    ["./Biology", "Bio\u0085logy"],
    ["./Astronomy", "Astro\uD800nomy"],
    ["./Zoology", "🐈".repeat(160) + "z"],
    ["./Persian", "می\u200cروم"],
    ["./Indic", "क्\u200dष"],
    ["./Empty", "\u200b\ufeff"],
    ["./Spacing", "  Physics   \t\n and \u00a0  mathematics  "],
    ["./LineBreak", "A\u2028\u2029B"],
    ["./Literal", "C\\\\s+D"],
  ];
  globalThis.document = {
    createElement: () => ({
      set innerHTML(_value) {},
      content: { querySelectorAll: () => anchors.map(([href, textContent]) => ({
        getAttribute: () => href,
        textContent,
      })) },
    }),
  };
  try {
    assert.deepEqual(extractWikiArticleLinks("<a>fixture</a>", "enwiki"), [
      { title: "Physics", label: "Physics" },
      { title: "Chemistry", label: "Chemistry" },
      { title: "Biology", label: "Bio logy" },
      { title: "Astronomy", label: "Astronomy" },
      { title: "Zoology", label: "🐈".repeat(160) },
      { title: "Persian", label: "می\u200cروم" },
      { title: "Indic", label: "क्\u200dष" },
      { title: "Empty", label: "Empty" },
      { title: "Spacing", label: "Physics and mathematics" },
      { title: "LineBreak", label: "A B" },
      { title: "Literal", label: "C\\\\s+D" },
    ]);
  } finally {
    if (originalDocument === undefined) delete globalThis.document;
    else globalThis.document = originalDocument;
  }
});

test("rejects directional-format and C1 control characters in article-link destinations", () => {
  for (const href of [
    "./Phy\\u202esics",
    "./Physics\\u2066",
    "./Physics\\u2069",
    "./Physics\\u0085",
    "./Physics\u061c", "./Physics\u200e", "./Physics\u200f",
    "./Physics%D8%9C", "./Physics%E2%80%8E", "./Physics%E2%80%8F",
    "./Physics%E2%80%AE",
    "./Physics%E2%81%A6",
    "/wiki/Physics%E2%81%A9",
    "https://en.wikipedia.org/wiki/Physics%E2%80%AC",
  ]) {
    assert.equal(normalizeWikiHref(href, "enwiki"), null, href);
  }
  // Natural right-to-left letters without directional format controls are legitimate.
  assert.equal(normalizeWikiHref("./%D7%A4%D7%99%D7%96%D7%99%D7%A7%D7%94", "enwiki"), "פיזיקה");
});

test("clicked links open articles in the app and offer everything else to the browser", async () => {

  assert.deepEqual(classifyReaderLink("/wiki/Moon", "enwiki"), { kind: "article", title: "Moon" });
  assert.deepEqual(classifyReaderLink("https://en.wikipedia.org/wiki/Tide", "enwiki"), { kind: "article", title: "Tide" });
  assert.deepEqual(classifyReaderLink("https://example.org/a?b=1", "enwiki"), { kind: "external", url: "https://example.org/a?b=1" });
  assert.deepEqual(classifyReaderLink("/wiki/File:Moon.jpg", "enwiki"),
    { kind: "external", url: "https://en.wikipedia.org/wiki/File:Moon.jpg" });
  assert.deepEqual(classifyReaderLink("//de.wikipedia.org/wiki/Mond", "enwiki"),
    { kind: "external", url: "https://de.wikipedia.org/wiki/Mond" });
  for (const bad of [
    "javascript:alert(1)", "data:text/html,x", "file:///etc/passwd", "relative/path", "./x?y",
    "https://user:pw@example.org/", " https://example.org/", "https://exa‮mple.org/",
    "mailto:a@b.c", 42, null, "x".repeat(2049),
  ]) {
    assert.equal(classifyReaderLink(bad, "enwiki"), null, String(bad));
  }
  assert.equal(classifyReaderLink("/wiki/Moon", "xxwiki"), null);
});

test("installed-pack article links open within the pack", async () => {

  assert.deepEqual(classifyReaderLink("https://foundation.invalid/wiki/Isaac_Newton", "enwiki"),
    { kind: "article", title: "Isaac Newton" });
  assert.deepEqual(classifyReaderLink("https://foundation.invalid/wiki/%C3%89clair#History", "frwiki"),
    { kind: "article", title: "Éclair" });
  for (const bad of [
    "https://foundation.invalid/wiki/", "https://foundation.invalid/wiki/A?b=c",
    "https://foundation.invalid/wiki/%ZZ", "https://foundation.invalid/wiki/a%0Ab",
  ]) {
    const action = classifyReaderLink(bad, "enwiki");
    assert.notEqual(action?.kind, "article", bad);
  }
});

test("an outside link is not offered without a connection, and audio or video says so", async () => {
  const { isCommonsAudioOrVideo, outsideLinkBlocked } = await import("../src/articleLinks.ts");
  const film = "https://commons.wikimedia.org/wiki/File:Night_of_the_Living_Dead_(1968).webm";
  const page = "https://www.openstreetmap.org/?mlat=48.85&mlon=2.29";
  assert.equal(isCommonsAudioOrVideo(film), true);
  assert.equal(isCommonsAudioOrVideo("https://commons.wikimedia.org/wiki/File:Speech.OGG"), true);
  for (const other of [page, "https://commons.wikimedia.org/wiki/File:Moon.jpg", "http://commons.wikimedia.org/wiki/File:Film.webm", "https://example.org/wiki/File:Film.webm", "not a url"]) {
    assert.equal(isCommonsAudioOrVideo(other), false, other);
  }
  assert.equal(outsideLinkBlocked(film, true), null);
  assert.equal(outsideLinkBlocked(page, true), null);
  assert.equal(outsideLinkBlocked(film, false), "Playing this needs an Internet connection.");
  assert.equal(outsideLinkBlocked(page, false), "This link needs an Internet connection.");
});

test("SEC-001: links to this computer or the local network are never offered", () => {
  for (const local of ["http://192.168.1.1/admin", "https://10.0.0.5:8443/x", "http://127.0.0.1/", "http://2130706433/", "http://0x7f.0x0.0x0.0x1/", "http://[::1]/", "https://[fe80::1]:80/", "http://localhost:8080/", "http://printer.local/", "https://router.lan/", "http://nas.home.arpa/", "http://app.localhost/", "http://intranet.internal/"]) {
    assert.equal(classifyReaderLink(local, "enwiki"), null, local);
  }
  for (const fine of ["https://1password.com/", "https://www.local.com/", "https://lan.example/"]) {
    assert.equal(classifyReaderLink(fine, "enwiki")?.kind, "external", fine);
  }
  assert.equal(localNetworkHost("ROUTER.LAN."), true);
});
