/** Fail-closed navigation for untrusted Wikimedia article HTML.
 * The isolated preview iframe remains sandboxed with scripts and clicks disabled.
 * Only validated, same-edition mainspace titles reach the existing Rust adapter.
 */
import { EDITION_IDS } from "./defaultEdition.ts";
import { navigationTitleKey, unsafeNavigationUnicode, validReaderTitleInput, wellFormedTitleUnicode } from "./readerResponse.ts";

export interface WikiArticleLink {
  title: string;
  label: string;
}

const EDITIONS = EDITION_IDS;
const MAX_LINKS = 80;
const MAX_HTML_BYTES = 2_000_000;

export function normalizeWikiHref(href: string, project: string): string | null {
  if (!EDITIONS.has(project) || !href || !wellFormedTitleUnicode(href) || href.length > 2048 || /[\\\\\u0000-\u001f\u007f-\u009f\u061c\u200e-\u200f\u202a-\u202e\u2066-\u2069]/u.test(href) || href.trim() !== href) return null;
  // Do not interpret arbitrary relative URLs, schemes, query-only links or anchors.
  if (!/^(?:\.\/|\/wiki\/|https:\/\/|\/\/)/u.test(href)) return null;
  // WHATWG URL parsing removes dot segments before callers can inspect them.
  // Reject encoded path separators and dot segments in the original href so
  // untrusted markup cannot disguise a different article as its destination.
  // Match arbitrarily nested percent escapes, not only double encoding.
  const rawPath = href.startsWith("./") ? href.slice(2).split(/[?#]/u, 1)[0] : href.split(/[?#]/u, 1)[0];
  if (/%(?:25)*(?:2f|5c)|%(?:25)+(?:2e)/iu.test(rawPath) || rawPath.split("/").some((segment) => /^(?:\.|%2e){1,2}$/iu.test(segment))) return null;
  const lang = project.slice(0, -4);
  let url: URL;
  try {
    url = new URL(href, `https://${lang}.wikipedia.org/wiki/`);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.hostname !== `${lang}.wikipedia.org` || url.username || url.password || url.port || url.search) return null;
  if (!url.pathname.startsWith("/wiki/")) return null;
  const rawTitle = url.pathname.slice("/wiki/".length);
  if (!rawTitle || rawTitle.length > 1536) return null;
  let title: string;
  try {
    title = decodeURIComponent(rawTitle).replaceAll("_", " ");
  } catch {
    return null;
  }
  // A colon indicates a namespace/interwiki prefix, not an article link.
  if (!title || title.length > 512 || title.trim() !== title || /[:?#\\\\\u0000-\u001f\u007f-\u009f\u061c\u200e-\u200f\u202a-\u202e\u2066-\u2069]/u.test(title)) return null;
  if (title.split("/").some((segment) => segment === "." || segment === "..")) return null;
  // An extracted link must be fetchable by the exact-title Rust adapter.
  // UTF-16 length alone misses oversized UTF-8 titles and the stricter
  // invisible/noncharacter policy at the transport boundary.
  if (!validReaderTitleInput(title)) return null;
  return title;
}

/** Parse untrusted HTML in a detached template, not DOMParser.
 * DOMParser documents can fetch img/iframe resources even when scripts are inert.
 * Template contents stay uninstantiated and must never be appended to the DOM.
 */
export function extractWikiArticleLinks(html: string, project: string): WikiArticleLink[] {
  // The budget is in UTF-8 bytes, not UTF-16 code units; non-ASCII HTML can exceed it.
  if (!EDITIONS.has(project) || html.length > MAX_HTML_BYTES) return [];
  if (new TextEncoder().encode(html).byteLength > MAX_HTML_BYTES) return [];
  const template = document.createElement("template");
  template.innerHTML = html;
  const links: WikiArticleLink[] = [];
  const seen = new Set<string>();
  for (const anchor of template.content.querySelectorAll("a[href]")) {
    const title = normalizeWikiHref(anchor.getAttribute("href") ?? "", project);
    if (!title) continue;
    const titleKey = navigationTitleKey(title);
    if (seen.has(titleKey)) continue;
    seen.add(titleKey);
    // Link text is untrusted display content. Strip identity-spoofing format
    // controls, Unicode noncharacters and malformed UTF-16 before display;
    // preserve legitimate ZWNJ/ZWJ and truncate on scalar boundaries.
    const cleanLabel = Array.from(anchor.textContent ?? "", (scalar) => {
      const cp = scalar.codePointAt(0)!;
      if (cp <= 0x1f || (cp >= 0x7f && cp <= 0x9f) ||
          cp === 0x2028 || cp === 0x2029) return " ";
      if ((cp >= 0xd800 && cp <= 0xdfff) || unsafeNavigationUnicode(scalar)) return "";
      return scalar;
    }).join("").trim().replace(/\s+/gu, " ");
    const label = Array.from(cleanLabel).slice(0, 160).join("") || title;
    links.push({ title, label });
    if (links.length >= MAX_LINKS) break;
  }
  return links;
}

/** What a link clicked inside the article frame should do (DUI-001). */
export type ReaderLinkAction =
  | { kind: "article"; title: string }
  | { kind: "external"; url: string };

/** Classify a clicked href. Same-edition mainspace articles open in the app;
 * other http(s) destinations (including other Wikipedia pages such as
 * files or categories) are offered to the system browser after the user
 * confirms. Anything else (scripts, data, relative junk) does nothing. */
export function classifyReaderLink(href: unknown, project: string): ReaderLinkAction | null {
  if (typeof href !== "string" || !EDITIONS.has(project) || href.length > 2048) return null;
  // Installed-pack articles link to the reserved in-app origin (see the
  // Rust pack sanitizer); they always mean an article in the same pack.
  const packTitle = packArticleTitle(href);
  if (packTitle) return { kind: "article", title: packTitle };
  const title = normalizeWikiHref(href, project);
  if (title) return { kind: "article", title };
  if (!wellFormedTitleUnicode(href) || unsafeNavigationUnicode(href) || href.trim() !== href) return null;
  const lang = project.slice(0, -4);
  let url: URL;
  try {
    if (/^https?:\/\//iu.test(href)) url = new URL(href);
    else if (href.startsWith("//")) url = new URL(`https:${href}`);
    else if (/^\/(?:wiki|w)\//u.test(href)) url = new URL(href, `https://${lang}.wikipedia.org/`);
    else return null;
  } catch {
    return null;
  }
  if ((url.protocol !== "https:" && url.protocol !== "http:") || url.username || url.password || !url.hostname) return null;
  if (localNetworkHost(url.hostname)) return null;
  return { kind: "external", url: url.href };
}

/**
 * SEC-001: hosts on this computer or its local network (IP literals in any
 * spelling, `localhost`, local-only names). An article has no reason to
 * link there, and a click could send a request to a router or printer.
 * The native side applies the same rule before opening the browser.
 */
export function localNetworkHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.$/u, "");
  if (host.startsWith("[")) return true;
  const numeric = host.split(".").every((label) => /^(?:0x[0-9a-f]+|[0-9]+)$/u.test(label));
  return numeric || host === "localhost"
    || [".localhost", ".local", ".internal", ".lan", ".home.arpa"].some((suffix) => host.endsWith(suffix));
}

const PACK_ARTICLE_PREFIX = "https://foundation.invalid/wiki/";

/** The title of an in-pack article link, or null. */
function packArticleTitle(href: string): string | null {
  if (!href.startsWith(PACK_ARTICLE_PREFIX)) return null;
  const raw = href.slice(PACK_ARTICLE_PREFIX.length).split("#", 1)[0];
  if (!raw || raw.includes("?") || raw.length > 1536) return null;
  let title: string;
  try {
    title = decodeURIComponent(raw).replaceAll("_", " ");
  } catch {
    return null;
  }
  return validReaderTitleInput(title) ? title : null;
}

const AUDIO_OR_VIDEO = /\.(?:webm|ogv|ogg|oga|opus|mp3|wav|flac|mid|mpg|mpeg|mp4)$/iu;

/** Whether `url` is the Wikimedia Commons page of an audio or video file:
 * the "Play online" link the readers show in place of a player (MOBPACK-003). */
export function isCommonsAudioOrVideo(url: string): boolean {
  try {
    const parsed = new URL(url);
    return parsed.protocol === "https:" && parsed.hostname === "commons.wikimedia.org"
      && parsed.pathname.startsWith("/wiki/File:") && AUDIO_OR_VIDEO.test(decodeURIComponent(parsed.pathname));
  } catch {
    return false;
  }
}

/** Why an outside link is not offered while there is no connection; `null`
 * when it can be offered for the browser. */
export function outsideLinkBlocked(url: string, online: boolean): string | null {
  if (online) return null;
  return isCommonsAudioOrVideo(url)
    ? "Playing this needs an Internet connection."
    : "This link needs an Internet connection.";
}
