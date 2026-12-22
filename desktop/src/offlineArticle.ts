/** UX-004: the Offline action's view of one article. Values come from the
 * native side; they are read with strict shapes so a bad reply shows an
 * error instead of a wrong status. */

export type OfflineAvailability = "pack" | "saved" | "cached" | "online";

export interface SavedOfflineArticle {
  project: string;
  pageId: number;
  revisionId: number;
  title: string;
  savedAt: number;
  images: number;
  totalBytes: number;
}

export interface OfflineArticleStatus {
  availability: OfflineAvailability;
  label: string;
  description: string;
  packRevision: number | null;
  saved: SavedOfflineArticle | null;
  /** The saved copy lacks images that are installed now. */
  packAddsImages: boolean;
}

export interface OfflineSaveOutcome {
  saved: SavedOfflineArticle;
  downloadedBytes: number;
  sharedImageBytes: number;
  replacedRevision: number | null;
  /** Images of the article that were not on this device when it was saved
   * from a pack, so are not in the saved copy. */
  missingImages: number;
}

const AVAILABILITIES: readonly OfflineAvailability[] = ["pack", "saved", "cached", "online"];
const MAX_TEXT = 1024;

function invalid(): never {
  throw new Error("Invalid offline status");
}

function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}

function text(value: unknown): string {
  if (typeof value !== "string" || value.length === 0 || value.length > MAX_TEXT) invalid();
  return value;
}

function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) invalid();
  return value;
}

function optionalCount(value: unknown): number | null {
  return value === null || value === undefined ? null : count(value);
}

export function parseSavedArticle(value: unknown): SavedOfflineArticle {
  const saved = record(value);
  return {
    project: text(saved.project),
    pageId: count(saved.pageId),
    revisionId: count(saved.revisionId),
    title: text(saved.title),
    savedAt: count(saved.savedAt),
    images: count(saved.images),
    totalBytes: count(saved.totalBytes),
  };
}

export function parseOfflineStatus(value: unknown): OfflineArticleStatus {
  const status = record(value);
  const availability = status.availability;
  if (typeof availability !== "string" || !AVAILABILITIES.includes(availability as OfflineAvailability)) invalid();
  if (typeof status.packAddsImages !== "boolean") invalid();
  return {
    availability: availability as OfflineAvailability,
    label: text(status.label),
    description: text(status.description),
    packRevision: optionalCount(status.packRevision),
    saved: status.saved === null || status.saved === undefined ? null : parseSavedArticle(status.saved),
    packAddsImages: status.packAddsImages,
  };
}

export function parseSaveOutcome(value: unknown): OfflineSaveOutcome {
  const outcome = record(value);
  return {
    saved: parseSavedArticle(outcome.saved),
    downloadedBytes: count(outcome.downloadedBytes),
    sharedImageBytes: count(outcome.sharedImageBytes),
    replacedRevision: optionalCount(outcome.replacedRevision),
    missingImages: count(outcome.missingImages),
  };
}

export function parseSavedArticles(value: unknown): SavedOfflineArticle[] {
  if (!Array.isArray(value) || value.length > 10_000) invalid();
  return value.map(parseSavedArticle);
}

/** Bytes as people read them: "812 bytes", "4.2 KB", "1.5 MB". */
export function formatBytes(bytes: number): string {
  if (bytes < 1000) return `${bytes} byte${bytes === 1 ? "" : "s"}`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1000;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

/** One line about a saved copy: size, images and revision. */
export function savedSummary(saved: SavedOfflineArticle): string {
  const images = saved.images === 1 ? "1 image" : `${saved.images} images`;
  return `${formatBytes(saved.totalBytes)} with ${images} · revision ${saved.revisionId}`;
}

/** What the panel offers for an article, given the status, whether the
 * reader is in Work offline mode, and where the article shown came from. */
export function offlineActions(
  status: OfflineArticleStatus,
  workOffline: boolean,
  source: "online" | "pack",
): { save: string; from: "pack" | "online"; done: boolean; remove: boolean; saveBlockedReason: string | null } {
  const remove = status.saved !== null;
  const update = status.saved === null ? "Save offline" : "Update saved copy";
  // An article read from an installed pack is saved from the pack, with no
  // connection; one read online (or from a saved copy) from Wikipedia.
  if (source === "pack" && status.packRevision !== null) {
    const done = status.saved?.revisionId === status.packRevision && !status.packAddsImages;
    return { save: done ? "Saved" : update, from: "pack", done, remove, saveBlockedReason: null };
  }
  return {
    save: update,
    from: "online",
    done: false,
    remove,
    saveBlockedReason: workOffline ? "Turn off Work offline to download it." : null,
  };
}

/** The message after a save. */
export function savedMessage(outcome: OfflineSaveOutcome): string {
  const shared = outcome.sharedImageBytes > 0
    ? ` ${formatBytes(outcome.sharedImageBytes)} of images were already stored and not saved twice.`
    : "";
  const verb = outcome.replacedRevision === null ? "Saved" : "Updated";
  const replaced = outcome.replacedRevision !== null && outcome.replacedRevision !== outcome.saved.revisionId
    ? ` It replaced revision ${outcome.replacedRevision}.`
    : "";
  const missing = outcome.missingImages === 0 ? ""
    : outcome.missingImages === 1 ? " 1 image is not on this device and was not saved."
      : ` ${outcome.missingImages} images are not on this device and were not saved.`;
  return `${verb} offline: ${savedSummary(outcome.saved)}.${replaced}${shared}${missing}`;
}
