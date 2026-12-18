/**
 * REM-014: what an article pack's text and image volumes say about what is
 * available, and the repairs offered for it. Pure: no React, no IPC. The
 * state and the repair actions come from the shared Rust layer; this module
 * only words them.
 */

import { parseReaderArticle } from "./readerResponse.ts";

export type VolumeStatus = "present" | "not-installed" | "file-missing" | "damaged" | "failed-verification" | "other-source";
export type RepairKind = "download-official-volume" | "import-volume-file" | "restore-volume-file";

export interface VolumeDependency {
  /** The volume's lineage, e.g. `enwiki/images/biology/02`. */
  lineage: string;
  status: VolumeStatus;
}

export interface RepairAction {
  kind: RepairKind;
  lineage: string;
}

/** An image an article uses that cannot be shown. */
export interface UnavailableImage {
  file: string;
  sha256: string;
  /** The volume that should hold it; null for an older pack with no per-image map. */
  volume: VolumeDependency | null;
}

export interface PackAvailability {
  kind: "articles" | "images";
  textInstalled: boolean;
  imagesComplete: boolean;
  volumes: VolumeDependency[];
}

const STATUSES: readonly VolumeStatus[] = ["present", "not-installed", "file-missing", "damaged", "failed-verification", "other-source"];
const KINDS: readonly RepairKind[] = ["download-official-volume", "import-volume-file", "restore-volume-file"];

function invalid(): never {
  throw new Error("Invalid offline pack data");
}
function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}
function str(value: unknown, max: number): string {
  if (typeof value !== "string" || value.length > max) invalid();
  return value;
}
function list(value: unknown): unknown[] {
  if (!Array.isArray(value) || value.length > 4096) invalid();
  return value;
}

export function parseVolume(value: unknown): VolumeDependency {
  const volume = record(value);
  const status = volume.status;
  if (!STATUSES.includes(status as VolumeStatus)) invalid();
  return { lineage: str(volume.lineage, 256), status: status as VolumeStatus };
}

export function parseVolumes(value: unknown): VolumeDependency[] {
  return list(value).map(parseVolume);
}

export function parseRepairActions(value: unknown): RepairAction[] {
  return list(value).map((entry) => {
    const action = record(entry);
    if (!KINDS.includes(action.kind as RepairKind)) invalid();
    return { kind: action.kind as RepairKind, lineage: str(action.lineage, 256) };
  });
}

export function parseUnavailableImages(value: unknown): UnavailableImage[] {
  return list(value).map((entry) => {
    const image = record(entry);
    return {
      file: str(image.file, 512),
      sha256: str(image.sha256, 64),
      volume: image.volume === null || image.volume === undefined ? null : parseVolume(image.volume),
    };
  });
}

/** A visual the pack deliberately left out under an accepted category (REM-014.2). */
export type OmittedImage = { file: string; category: OmissionCategory; label: string; reason: string };
export type OmissionCategory = "no-licence" | "unverifiable" | "too-large" | "not-convertible" | "map-not-drawn";
const OMISSION_CATEGORIES: readonly OmissionCategory[] = ["no-licence", "unverifiable", "too-large", "not-convertible", "map-not-drawn"];

export function parseOmittedImages(value: unknown): OmittedImage[] {
  return list(value).map((entry) => {
    const image = record(entry);
    const category = str(image.category, 32) as OmissionCategory;
    if (!OMISSION_CATEGORIES.includes(category)) invalid();
    return { file: str(image.file, 512), category, label: str(image.label, 128), reason: str(image.reason, 256) };
  });
}

/**
 * One line naming what the pack left out of this article, by category
 * (labels come from Rust); null when nothing was left out. No repair is
 * offered: no volume holds these.
 */
export function omittedLine(omitted: OmittedImage[]): string | null {
  if (omitted.length === 0) return null;
  const counts = new Map<string, number>();
  for (const image of omitted) counts.set(image.label, (counts.get(image.label) ?? 0) + 1);
  return `Left out of this pack: ${[...counts].map(([label, n]) => `${label} (${n})`).join(", ")}.`;
}

/** One line about a volume that is not present; null for a present one. */
export function volumeLine(volume: VolumeDependency): string | null {
  const name = volume.lineage;
  switch (volume.status) {
    case "present": return null;
    case "not-installed": return `Image volume ${name} is not installed.`;
    case "file-missing": return `Image volume ${name} is installed, but its file is missing.`;
    case "damaged": return `Image volume ${name} is damaged.`;
    case "failed-verification": return `Image volume ${name} failed verification with this app's publisher keys.`;
    case "other-source": return `Image volume ${name} is present, but from another source; not used.`;
  }
}

/** What a pack's row says about its text and its images. */
export function packAvailabilityLines(pack: PackAvailability): { text: string; images: string | null; volumeLines: string[] } {
  const text = pack.textInstalled ? "Text installed." : "Text is not available.";
  if (pack.kind === "images") return { text: "Image volume installed.", images: null, volumeLines: [] };
  const volumeLines = pack.volumes.map(volumeLine).filter((line): line is string => line !== null);
  if (pack.imagesComplete && volumeLines.length === 0) {
    return { text, images: pack.volumes.length === 0 ? null : "All its image volumes are installed.", volumeLines };
  }
  // Never says the pack is complete: some of its images are not shown.
  return { text, images: "Images incomplete: some of this pack's images are not shown.", volumeLines };
}

/** The label of a repair button. */
export function actionLabel(action: RepairAction): string {
  switch (action.kind) {
    case "download-official-volume": return `Download ${action.lineage}…`;
    case "import-volume-file": return `Import ${action.lineage} from a file`;
    case "restore-volume-file": return `Restore ${action.lineage} from its file`;
  }
}

/** Why an action's confirmation or limit matters: shown beside the button. */
export function actionNote(action: RepairAction): string | null {
  return action.kind === "download-official-volume"
    ? "Downloads from the project's release host; needs a connection."
    : null;
}

/** The banner above an article that has images it cannot show; null when it has none. */
export function unavailableImagesBanner(images: UnavailableImage[]): { summary: string; volumeLines: string[]; volumes: VolumeDependency[] } | null {
  if (images.length === 0) return null;
  const volumes: VolumeDependency[] = [];
  let unknown = 0;
  for (const image of images) {
    if (image.volume === null) unknown += 1;
    else if (!volumes.some((seen) => seen.lineage === image.volume!.lineage)) volumes.push(image.volume);
  }
  const noun = images.length === 1 ? "image in this article cannot" : "images in this article cannot";
  const volumeLines = volumes.map(volumeLine).filter((line): line is string => line !== null);
  if (unknown > 0) volumeLines.push(`${unknown} ${unknown === 1 ? "image is" : "images are"} in an image volume this pack does not name.`);
  return { summary: `${images.length} ${noun} be shown.`, volumeLines, volumes };
}

/**
 * The actions for an article's banner: the installed packs' own repair
 * actions for those volumes (they know whether a download is offered), or,
 * when no pack names them, importing or restoring the file.
 */
export function bannerActions(volumes: VolumeDependency[], packActions: RepairAction[]): RepairAction[] {
  const actions: RepairAction[] = [];
  const add = (action: RepairAction) => {
    if (!actions.some((seen) => seen.kind === action.kind && seen.lineage === action.lineage)) actions.push(action);
  };
  for (const volume of volumes) {
    if (volume.status === "present") continue;
    const known = packActions.filter((action) => action.lineage === volume.lineage);
    if (known.length > 0) known.forEach(add);
    else add({
      kind: volume.status === "file-missing" || volume.status === "damaged" ? "restore-volume-file" : "import-volume-file",
      lineage: volume.lineage,
    });
  }
  return actions;
}

/** An installed-pack article from the native side: the usual four parts, its unavailable images, then what its pack left out. */
export function parsePackArticle(input: unknown, expectedPageId?: number): { article: [number, number, string, string]; unavailable: UnavailableImage[]; omitted: OmittedImage[] } {
  if (!Array.isArray(input) || input.length !== 6) invalid();
  const [pageId, revisionId, title, html] = parseReaderArticle(input.slice(0, 4), expectedPageId);
  return { article: [pageId, revisionId, title, html], unavailable: parseUnavailableImages(input[4]), omitted: parseOmittedImages(input[5]) };
}
