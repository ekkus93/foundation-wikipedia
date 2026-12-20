// REM-014.3: pure logic for the article image viewer (zoom, pan, keys, and
// the message an article frame sends when an image is clicked). The viewer
// itself is ImageViewer.tsx; nothing here touches the DOM or the network.
import { IMAGE_SOURCES, PACK_IMAGE_SOURCES } from "./readerLayout.ts";

export const MIN_ZOOM = 1;
export const MAX_ZOOM = 8;
/** Each zoom button press multiplies or divides the zoom by this. */
export const ZOOM_FACTOR = 1.25;
/** Zoom a double-click (or double-tap) jumps to from the fitted view. */
export const DOUBLE_CLICK_ZOOM = 2.5;
/** Pixels one arrow-key press pans. */
export const PAN_STEP = 60;

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return MIN_ZOOM;
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

export function stepZoom(zoom: number, direction: "in" | "out"): number {
  return clampZoom(direction === "in" ? zoom * ZOOM_FACTOR : zoom / ZOOM_FACTOR);
}

/** Wheel zoom: scrolling up (negative deltaY) zooms in, smoothly. */
export function wheelZoom(zoom: number, deltaY: number): number {
  if (!Number.isFinite(deltaY)) return clampZoom(zoom);
  return clampZoom(zoom * Math.exp(-deltaY * 0.0015));
}

/** Double-click: fitted view zooms in; any zoomed view returns to fit. */
export function toggleZoom(zoom: number): number {
  return zoom > MIN_ZOOM + 1e-6 ? MIN_ZOOM : DOUBLE_CLICK_ZOOM;
}

export interface Size { width: number; height: number }
export interface Offset { x: number; y: number }

/** Keep the zoomed image covering the viewport: at most half the overflow
 * in each direction from centre, and no offset where it fits. `fitted` is
 * the image's size at zoom 1. */
export function clampPan(pan: Offset, zoom: number, viewport: Size, fitted: Size): Offset {
  const limit = (view: number, fit: number) => Math.max(0, (fit * clampZoom(zoom) - view) / 2);
  const mx = limit(viewport.width, fitted.width);
  const my = limit(viewport.height, fitted.height);
  const clamp = (value: number, max: number) => (Number.isFinite(value) ? Math.min(max, Math.max(-max, value)) + 0 : 0);
  return { x: clamp(pan.x, mx), y: clamp(pan.y, my) };
}

/** Pan that keeps the point under `anchor` (relative to the viewport
 * centre) fixed while the zoom changes from `from` to `to`. */
export function anchoredPan(pan: Offset, from: number, to: number, anchor: Offset): Offset {
  if (!(from > 0) || !Number.isFinite(to)) return pan;
  const k = to / from;
  return { x: anchor.x - (anchor.x - pan.x) * k, y: anchor.y - (anchor.y - pan.y) * k };
}

/** Size of the image at zoom 1: as large as fits the viewport, keeping its
 * proportions. A raster is never enlarged past `maxUpscale` (blurry), unless
 * the article already drew it larger (`shown`): the viewer never opens it
 * smaller than the page showed it. A vector (`natural` unknown or `vector`)
 * fills the viewport. */
export function fittedSize(natural: Size, viewport: Size, vector: boolean, maxUpscale = 2,
  shown: Size = { width: 0, height: 0 }): Size {
  if (!(viewport.width > 0 && viewport.height > 0)) return { width: 0, height: 0 };
  if (!(natural.width > 0 && natural.height > 0)) return { width: viewport.width, height: viewport.height };
  const fit = Math.min(viewport.width / natural.width, viewport.height / natural.height);
  const drawn = shown.width > 0 && shown.height > 0
    ? Math.min(shown.width / natural.width, shown.height / natural.height) : 0;
  const scale = vector ? fit : Math.min(fit, Math.max(maxUpscale, drawn));
  return { width: natural.width * scale, height: natural.height * scale };
}

export type ViewerKeyAction =
  | { kind: "zoom-in" }
  | { kind: "zoom-out" }
  | { kind: "reset" }
  | { kind: "close" }
  | { kind: "pan"; dx: number; dy: number };

/** Keyboard mapping for the open viewer; null for keys it leaves alone. */
export function viewerKeyAction(key: string, modifiers: { ctrl?: boolean; alt?: boolean; meta?: boolean } = {}): ViewerKeyAction | null {
  if (modifiers.ctrl || modifiers.alt || modifiers.meta) return null;
  switch (key) {
    case "+": case "=": return { kind: "zoom-in" };
    case "-": case "_": return { kind: "zoom-out" };
    case "0": return { kind: "reset" };
    case "Escape": return { kind: "close" };
    // The image moves the way the arrow points at the part you want to see:
    // ArrowLeft reveals content further left, so the image shifts right.
    case "ArrowLeft": return { kind: "pan", dx: PAN_STEP, dy: 0 };
    case "ArrowRight": return { kind: "pan", dx: -PAN_STEP, dy: 0 };
    case "ArrowUp": return { kind: "pan", dx: 0, dy: PAN_STEP };
    case "ArrowDown": return { kind: "pan", dx: 0, dy: -PAN_STEP };
    default: return null;
  }
}

/** What the article frame reports for a clicked image. */
export interface ClickedImage {
  src: string;
  alt: string;
  /** The figure's caption text, empty when the article gave none. */
  caption: string;
  /** Natural size when known; 0 otherwise. */
  width: number;
  height: number;
  /** Size the article draws it at; 0 when unknown. */
  shownWidth: number;
  shownHeight: number;
}

const MAX_SRC = 4096;
const MAX_ALT = 500;
const MAX_CAPTION = 1000;

/** The viewer shows only what the article frame could already show: a pack
 * image, or a Wikimedia image host when online images are on. Anything else
 * (data:, blob:, other hosts, relative URLs) is refused so the viewer can
 * never be made to fetch something the frame's CSP would block. */
export function viewerImageAllowed(src: string): boolean {
  if (src.length === 0 || src.length > MAX_SRC) return false;
  const prefixes = [...PACK_IMAGE_SOURCES.split(" "), ...IMAGE_SOURCES.split(" ")];
  return prefixes.some((p) => {
    const origin = p.endsWith(":") ? p : `${p}/`;
    return src.startsWith(origin) && !/[\s"'<>\\]/.test(src);
  });
}

export function parseClickedImage(value: unknown): ClickedImage | null {
  if (typeof value !== "object" || value === null) return null;
  const r = value as Record<string, unknown>;
  if (typeof r.src !== "string" || !viewerImageAllowed(r.src)) return null;
  const text = (v: unknown, max: number) => (typeof v === "string" ? v.replace(/\s+/g, " ").trim().slice(0, max) : "");
  const dim = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v > 0 && v < 100_000 ? Math.round(v) : 0);
  return {
    src: r.src, alt: text(r.alt, MAX_ALT), caption: text(r.caption, MAX_CAPTION), width: dim(r.width), height: dim(r.height),
    shownWidth: dim(r.shownWidth), shownHeight: dim(r.shownHeight),
  };
}

/** Accessible name for the dialog: caption, else alt text, else a fallback. */
export function viewerLabel(image: Pick<ClickedImage, "alt" | "caption">): string {
  const named = image.caption || image.alt;
  return named ? `Image: ${named}` : "Image";
}
