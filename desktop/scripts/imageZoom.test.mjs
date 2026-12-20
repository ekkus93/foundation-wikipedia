// REM-014.3: desktop image zoom. Pure logic is tested directly; the wiring
// (frame script -> message -> viewer, link never followed, no network
// commands) is pinned by reading source, since node cannot mount React or the
// sandboxed frame.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  MAX_ZOOM, MIN_ZOOM, PAN_STEP, anchoredPan, clampPan, clampZoom, fittedSize, parseClickedImage, stepZoom, toggleZoom,
  viewerImageAllowed, viewerKeyAction, viewerLabel, wheelZoom,
} from "../src/imageZoom.ts";
import { IMAGE_MESSAGE_KEY, LINK_SCRIPT, isolatedReaderDocument } from "../src/readerLayout.ts";

const read = (path) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");
const stripComments = (text) => text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:])\/\/.*$/gm, "$1");

test("zoom is clamped to its range, and bad numbers fall back to fit", () => {
  assert.equal(clampZoom(0.2), MIN_ZOOM);
  assert.equal(clampZoom(100), MAX_ZOOM);
  assert.equal(clampZoom(3), 3);
  for (const bad of [NaN, Infinity, -Infinity]) assert.equal(clampZoom(bad), MIN_ZOOM);
});

test("zoom steps in and out, stopping at both ends", () => {
  assert.ok(stepZoom(1, "in") > 1);
  assert.equal(stepZoom(1, "out"), MIN_ZOOM);
  assert.equal(stepZoom(MAX_ZOOM, "in"), MAX_ZOOM);
  assert.ok(Math.abs(stepZoom(stepZoom(2, "in"), "out") - 2) < 1e-9);
  let z = 1;
  for (let i = 0; i < 50; i++) z = stepZoom(z, "in");
  assert.equal(z, MAX_ZOOM);
});

test("the wheel zooms in when scrolling up and out when scrolling down", () => {
  assert.ok(wheelZoom(2, -100) > 2);
  assert.ok(wheelZoom(2, 100) < 2);
  assert.equal(wheelZoom(1, 100000), MIN_ZOOM);
  assert.equal(wheelZoom(2, NaN), 2);
});

test("double-click zooms in from fit and back to fit from any zoom", () => {
  assert.ok(toggleZoom(1) > 1);
  assert.equal(toggleZoom(toggleZoom(1)), MIN_ZOOM);
  assert.equal(toggleZoom(5), MIN_ZOOM);
});

test("panning stays within the image: none at fit, half the overflow when zoomed", () => {
  const view = { width: 800, height: 600 };
  const fit = { width: 800, height: 400 };
  assert.deepEqual(clampPan({ x: 500, y: -500 }, 1, view, fit), { x: 0, y: 0 });
  // At 2x the image is 1600x800: 400 px of horizontal and 100 of vertical slack each side.
  assert.deepEqual(clampPan({ x: 999, y: 999 }, 2, view, fit), { x: 400, y: 100 });
  assert.deepEqual(clampPan({ x: -999, y: -999 }, 2, view, fit), { x: -400, y: -100 });
  assert.deepEqual(clampPan({ x: 30, y: -20 }, 2, view, fit), { x: 30, y: -20 });
  assert.deepEqual(clampPan({ x: NaN, y: Infinity }, 2, view, fit), { x: 0, y: 0 });
});

test("zooming at a point keeps that point under the cursor", () => {
  assert.deepEqual(anchoredPan({ x: 0, y: 0 }, 1, 2, { x: 100, y: 50 }), { x: -100, y: -50 });
  assert.deepEqual(anchoredPan({ x: 0, y: 0 }, 1, 2, { x: 0, y: 0 }), { x: 0, y: 0 });
  // The image point under the anchor is (anchor - pan) / zoom and is unchanged.
  const before = { x: 40, y: -10 }, anchor = { x: 120, y: 30 };
  const after = anchoredPan(before, 2, 4, anchor);
  assert.ok(Math.abs((anchor.x - before.x) / 2 - (anchor.x - after.x) / 4) < 1e-9);
  assert.ok(Math.abs((anchor.y - before.y) / 2 - (anchor.y - after.y) / 4) < 1e-9);
});

test("fit size keeps proportions; rasters are not blown up, vectors fill the view", () => {
  const view = { width: 1000, height: 500 };
  assert.deepEqual(fittedSize({ width: 2000, height: 1000 }, view, false), { width: 1000, height: 500 });
  assert.deepEqual(fittedSize({ width: 100, height: 100 }, view, false), { width: 200, height: 200 });
  assert.deepEqual(fittedSize({ width: 100, height: 100 }, view, true), { width: 500, height: 500 });
  assert.deepEqual(fittedSize({ width: 0, height: 0 }, view, true), view);
  assert.deepEqual(fittedSize({ width: 10, height: 10 }, { width: 0, height: 0 }, true), { width: 0, height: 0 });
});

test("the viewer never opens a raster smaller than the article drew it", () => {
  const view = { width: 1000, height: 500 };
  // A 32-pixel image drawn at 220 in the article opens at 220, not at 2x (64).
  assert.deepEqual(fittedSize({ width: 32, height: 32 }, view, false, 2, { width: 220, height: 220 }), { width: 220, height: 220 });
  // Still capped by the viewport.
  assert.deepEqual(fittedSize({ width: 32, height: 32 }, view, false, 2, { width: 900, height: 900 }), { width: 500, height: 500 });
  // Drawn smaller than 2x: the usual 2x limit still applies.
  assert.deepEqual(fittedSize({ width: 100, height: 100 }, view, false, 2, { width: 50, height: 50 }), { width: 200, height: 200 });
  // No drawn size: unchanged.
  assert.deepEqual(fittedSize({ width: 32, height: 32 }, view, false, 2, { width: 0, height: 0 }), { width: 64, height: 64 });
});

test("keys: + - 0 Escape and arrows map to actions; others and modified keys do not", () => {
  assert.deepEqual(viewerKeyAction("+"), { kind: "zoom-in" });
  assert.deepEqual(viewerKeyAction("="), { kind: "zoom-in" });
  assert.deepEqual(viewerKeyAction("-"), { kind: "zoom-out" });
  assert.deepEqual(viewerKeyAction("0"), { kind: "reset" });
  assert.deepEqual(viewerKeyAction("Escape"), { kind: "close" });
  assert.deepEqual(viewerKeyAction("ArrowLeft"), { kind: "pan", dx: PAN_STEP, dy: 0 });
  assert.deepEqual(viewerKeyAction("ArrowRight"), { kind: "pan", dx: -PAN_STEP, dy: 0 });
  assert.deepEqual(viewerKeyAction("ArrowUp"), { kind: "pan", dx: 0, dy: PAN_STEP });
  assert.deepEqual(viewerKeyAction("ArrowDown"), { kind: "pan", dx: 0, dy: -PAN_STEP });
  for (const key of ["a", "Enter", " ", "Tab"]) assert.equal(viewerKeyAction(key), null);
  assert.equal(viewerKeyAction("+", { ctrl: true }), null);
  assert.equal(viewerKeyAction("0", { meta: true }), null);
});

test("the viewer shows only pack or Wikimedia image URLs, never anything else", () => {
  for (const ok of [
    "packimage://localhost/enwiki/abc.svg", "http://packimage.localhost/enwiki/abc.png",
    "https://upload.wikimedia.org/wikipedia/commons/a/a1/X.svg", "https://thumb.wikimedia.org/x/320px-X.png",
  ]) assert.equal(viewerImageAllowed(ok), true, ok);
  for (const bad of [
    "", "data:image/svg+xml;base64,AAAA", "blob:https://x/1", "javascript:alert(1)", "file:///etc/passwd",
    "https://example.com/x.png", "https://upload.wikimedia.org.evil.example/x.png", "https://wikimedia.org@evil.example/x.png",
    "http://packimage.localhost.evil.example/x", "/relative.png", "https://upload.wikimedia.org/a b.png",
    `https://upload.wikimedia.org/${"a".repeat(5000)}`,
  ]) assert.equal(viewerImageAllowed(bad), false, bad);
});

test("a clicked-image message is validated and trimmed; caption and alt are not invented", () => {
  const src = "https://upload.wikimedia.org/wikipedia/commons/a/a1/Triangle.svg";
  assert.deepEqual(parseClickedImage({ src, alt: " A  right\ntriangle ", caption: "", width: 300.4, height: 200 }),
    { src, alt: "A right triangle", caption: "", width: 300, height: 200, shownWidth: 0, shownHeight: 0 });
  assert.deepEqual(parseClickedImage({ src, width: 32, height: 32, shownWidth: 220.2, shownHeight: -3 }),
    { src, alt: "", caption: "", width: 32, height: 32, shownWidth: 220, shownHeight: 0 });
  const long = parseClickedImage({ src, alt: "x".repeat(900), caption: "y".repeat(5000), width: -1, height: "wide" });
  assert.equal(long.alt.length, 500);
  assert.equal(long.caption.length, 1000);
  assert.equal(long.width, 0);
  assert.equal(long.height, 0);
  assert.deepEqual(parseClickedImage({ src }), { src, alt: "", caption: "", width: 0, height: 0, shownWidth: 0, shownHeight: 0 });
  for (const bad of [null, "x", 3, [], {}, { src: 5 }, { src: "https://example.com/x.png" }]) assert.equal(parseClickedImage(bad), null);
});

test("the dialog label is the caption, else the alt text, else just Image", () => {
  assert.equal(viewerLabel({ alt: "alt", caption: "Fig 1" }), "Image: Fig 1");
  assert.equal(viewerLabel({ alt: "alt", caption: "" }), "Image: alt");
  assert.equal(viewerLabel({ alt: "", caption: "" }), "Image");
});

test("the article frame script sends image clicks to the viewer and never follows the wrapping link", () => {
  assert.match(LINK_SCRIPT, new RegExp(`${IMAGE_MESSAGE_KEY}:`));
  const click = LINK_SCRIPT.slice(LINK_SCRIPT.indexOf('addEventListener("click"'));
  const image = click.slice(0, click.indexOf("if(!a)return;"));
  // The image branch runs before the link branch, calls preventDefault, reports the caption, and returns.
  assert.match(image, /closest\("img"\)/);
  assert.match(image, /e\.preventDefault\(\)/);
  assert.match(image, /figcaption/);
  // It reports the size the article draws the image at.
  assert.match(image, /shownWidth:im\.clientWidth\|\|0,shownHeight:im\.clientHeight\|\|0/);
  assert.match(image, /return;\}\}$/);
  // A link around an image with no text (keyboard activation) is an image click too.
  assert.match(image, /a\.querySelector\("img"\)/);
  // Nothing in the script makes a request.
  assert.doesNotMatch(LINK_SCRIPT, /fetch|XMLHttpRequest|new Image|\.src\s*=/);
  const doc = isolatedReaderDocument("<p>x</p>", "standard", "standard", "light", { images: "pack", links: true });
  assert.match(doc, /img\{max-width:100%;height:auto\}img\{cursor:zoom-in\}/);
  assert.doesNotMatch(isolatedReaderDocument("<p>x</p>", "standard", "standard", "light", { images: "pack" }), /zoom-in/);
});

test("OnlineReader opens the viewer from the frame's image message, only for the shown article", () => {
  const reader = stripComments(read("src/OnlineReader.tsx"));
  assert.match(reader, /import ImageViewer from "\.\/ImageViewer"/);
  assert.match(reader, /IMAGE_MESSAGE_KEY in record\) \{/);
  assert.match(reader, /parseClickedImage\(record\[IMAGE_MESSAGE_KEY\]\)/);
  assert.match(reader, /setViewer\(\{ image, frameId \}\)/);
  assert.match(reader, /viewer\.frameId === article\.frameId[\s\S]{0,80}<ImageViewer/);
  // The image branch sits after the frame-ownership check.
  assert.ok(reader.indexOf("frameId !== current.frameId) return;") < reader.indexOf("IMAGE_MESSAGE_KEY in record)"));
});

test("the viewer is an accessible modal dialog that traps and returns focus and handles every control", () => {
  const viewer = stripComments(read("src/ImageViewer.tsx"));
  assert.match(viewer, /role="dialog"/);
  assert.match(viewer, /aria-modal="true"/);
  assert.match(viewer, /aria-label=\{label\}/);
  for (const name of ["Zoom out", "Zoom in", "Reset zoom to fit", "Close image viewer"]) assert.ok(viewer.includes(`aria-label="${name}"`), name);
  assert.match(viewer, /dialog\.current\?\.focus\(\)/);
  assert.match(viewer, /target\.focus\(\)/);
  assert.match(viewer, /viewerKeyAction/);
  assert.match(viewer, /addEventListener\("wheel", onWheel, \{ passive: false \}\)/);
  assert.match(viewer, /onDoubleClick/);
  assert.match(viewer, /setPointerCapture/);
  // Zoom resizes the image (crisp SVG) rather than scaling a bitmap.
  assert.match(viewer, /width: fitted\.width \* zoom/);
  assert.doesNotMatch(viewer, /scale\(/);
});

test("the viewer adds no network path: no invoke, fetch or other image sources", () => {
  for (const file of ["src/ImageViewer.tsx", "src/imageZoom.ts"]) {
    const text = stripComments(read(file));
    assert.doesNotMatch(text, /\binvoke\b|@tauri-apps|\bfetch\s*\(|XMLHttpRequest|WebSocket|new Image\s*\(/, file);
  }
  // The viewer's only image source is the one the frame reported.
  assert.equal((stripComments(read("src/ImageViewer.tsx")).match(/src=/g) ?? []).length, 1);
  assert.match(stripComments(read("src/ImageViewer.tsx")), /src=\{image\.src\}/);
});
