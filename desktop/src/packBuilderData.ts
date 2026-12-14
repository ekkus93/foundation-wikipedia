/** PUI-001: the Pack Builder's data, read strictly from the native side. */
import { formatBytes } from "./offlineArticle.ts";

export const BUILDER_DESTINATIONS = ["Installed", "Official Packs", "My Packs", "Create Pack", "Source Data"] as const;
export type BuilderDestination = (typeof BUILDER_DESTINATIONS)[number];

export interface BuilderSource {
  id: string;
  project: string;
  generation: string;
  member: string;
  memberSha256: string;
  bytes: number;
  importedAt: number;
  verifiedAt: number;
  present: boolean;
}

export interface BuilderDefinition {
  file: string;
  definitionId: string | null;
  packId: string | null;
  name: string | null;
  project: string | null;
  generation: string | null;
  member: string | null;
  titles: number;
  sha256: string | null;
  sourceImported: boolean;
  /** PUI-002: category roots, when the definition chooses by category. */
  categoryRoots: number | null;
  tablesImported: boolean;
  /** The definition as saved, for the wizard to edit. */
  saved: unknown;
  problem: string | null;
}

export type JobState = "queued" | "running" | "cancelled" | "failed" | "succeeded";

export interface BuilderJob {
  jobId: string;
  definitionId: string | null;
  packId: string | null;
  state: JobState | null;
  interrupted: boolean;
  stage: string | null;
  articlesDone: number;
  articlesTotal: number;
  /** PUI-004: bytes the current or last run downloaded so far. */
  downloadedBytes: number;
  updatedAt: number;
  error: string | null;
  /** Total size of the finished set of packs. */
  artifactBytes: number | null;
  /** REM-002: a finished, verified set (article packs and image volumes). */
  hasPack: boolean;
  /** How many files that set has; all of them are needed. */
  packFiles: number;
  articles: number | null;
  images: number | null;
  installedBytes: number | null;
  /** What the finished build measured. */
  report: BuildReport | null;
  problem: string | null;
}

/** PUI-004: sizes and counts a finished build measured. */
export interface BuildReport {
  articles: number;
  imageReferences: number;
  images: number;
  sourceBytes: number;
  downloadedBytes: number;
  articleBytes: number;
  mediaBytes: number;
  indexBytes: number;
  packBytes: number;
  installedBytes: number;
  deduplicatedBytes: number;
  mapsDrawn: number;
  notices: string[];
}

/** PUI-004: an estimate before building, from counted and measured numbers only. */
export interface BuildEstimate {
  articles: number;
  sourceBytes: number;
  basedOnBuilds: number;
  basedOnArticles: number;
  images: number | null;
  downloadBytes: number | null;
  packBytes: number | null;
  installedBytes: number | null;
  deduplicatedBytes: number | null;
  workingBytes: number | null;
  freeBytes: number | null;
}

/** One `builder-job-progress` event. */
export interface JobProgress {
  jobId: string;
  stage: string;
  done: number;
  total: number;
  downloadedBytes: number;
}

/** One line of a build's durable log. */
export interface JobLogLine {
  time: number;
  event: string;
  detail: string;
}

export interface BuilderOverview {
  location: string;
  sources: BuilderSource[];
  definitions: BuilderDefinition[];
  jobs: BuilderJob[];
  sourcesBytes: number;
  jobsBytes: number;
  freeBytes: number | null;
}

export interface OfficialPack {
  packId: string;
  /** An article pack, or an image volume article packs share (ADR 0012). */
  kind: "articles" | "images";
  project: string;
  snapshot: string;
  /** Its place in a series, e.g. `enwiki/biology/03`. */
  lineage: string;
  version: number;
  title: string;
  bytes: number;
  /** This pack plus the image volumes it needs that are not installed. */
  downloadBytes: number;
  downloadedBytes: number;
  requiredFreeBytes: number;
  installed: boolean;
  /** UPD-002: the installed version this one replaces, if any. */
  updatesVersion: number | null;
}

export interface OfficialCatalog {
  publisher: string;
  sequence: number;
  generated: string;
  packs: OfficialPack[];
  freeBytes: number | null;
}

const MAX_TEXT = 4096;
const MAX_LIST = 1000;
const JOB_STATES: readonly JobState[] = ["queued", "running", "cancelled", "failed", "succeeded"];

function invalid(): never {
  throw new Error("Invalid Pack Builder data");
}
function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}
function text(value: unknown): string {
  if (typeof value !== "string" || value.length > MAX_TEXT) invalid();
  return value;
}
function optionalText(value: unknown): string | null {
  return value === null || value === undefined ? null : text(value);
}
function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) invalid();
  return value;
}
function optionalCount(value: unknown): number | null {
  return value === null || value === undefined ? null : count(value);
}
function flag(value: unknown): boolean {
  if (typeof value !== "boolean") invalid();
  return value;
}
function list<T>(value: unknown, item: (entry: unknown) => T): T[] {
  if (!Array.isArray(value) || value.length > MAX_LIST) invalid();
  return value.map(item);
}

function source(value: unknown): BuilderSource {
  const outer = record(value);
  const inner = record(outer.record);
  return {
    id: text(outer.id),
    project: text(inner.project),
    generation: text(inner.generation),
    member: text(inner.member),
    memberSha256: text(inner.member_sha256),
    bytes: count(inner.bytes),
    importedAt: count(inner.imported_at),
    verifiedAt: count(inner.verified_at),
    present: flag(outer.present),
  };
}

function definition(value: unknown): BuilderDefinition {
  const info = record(value);
  const parsed = info.definition === null || info.definition === undefined ? null : record(info.definition);
  const pinned = parsed ? record(parsed.source) : null;
  return {
    file: text(info.file),
    definitionId: parsed ? text(parsed.definition_id) : null,
    packId: parsed ? text(parsed.pack_id) : null,
    name: parsed ? text(parsed.name) : null,
    project: parsed ? text(parsed.project) : null,
    generation: pinned ? text(pinned.generation) : null,
    member: pinned ? text(pinned.member) : null,
    titles: count(info.titles),
    sha256: optionalText(info.sha256),
    sourceImported: flag(info.source_imported),
    categoryRoots: parsed && parsed.categories !== undefined && parsed.categories !== null
      ? list(record(parsed.categories).roots, text).length
      : null,
    tablesImported: flag(info.tables_imported),
    saved: parsed,
    problem: optionalText(info.problem),
  };
}

function report(value: unknown): BuildReport {
  const info = record(value);
  return {
    articles: count(info.articles),
    imageReferences: count(info.image_references),
    images: count(info.images),
    sourceBytes: count(info.source_bytes),
    downloadedBytes: count(info.downloaded_bytes),
    articleBytes: count(info.article_bytes),
    mediaBytes: count(info.media_bytes),
    indexBytes: count(info.index_bytes),
    packBytes: count(info.pack_bytes),
    installedBytes: count(info.installed_bytes),
    deduplicatedBytes: count(info.deduplicated_bytes),
    mapsDrawn: count(info.maps_drawn),
    notices: list(info.notices, text),
  };
}

function job(value: unknown): BuilderJob {
  const info = record(value);
  const state = info.state;
  if (state !== null && state !== undefined && (typeof state !== "string" || !JOB_STATES.includes(state as JobState))) invalid();
  const measured = info.report === null || info.report === undefined ? null : report(info.report);
  return {
    jobId: text(info.job_id),
    definitionId: optionalText(info.definition_id),
    packId: optionalText(info.pack_id),
    state: (state ?? null) as JobState | null,
    interrupted: flag(info.interrupted),
    stage: optionalText(info.stage),
    articlesDone: count(info.articles_done),
    articlesTotal: count(info.articles_total),
    downloadedBytes: count(info.downloaded_bytes),
    updatedAt: count(info.updated_at),
    error: optionalText(info.error),
    artifactBytes: optionalCount(info.artifact_bytes),
    hasPack: packFiles(info.artifacts) > 0,
    packFiles: packFiles(info.artifacts),
    articles: measured ? measured.articles : null,
    images: measured ? measured.images : null,
    installedBytes: measured ? measured.installedBytes : null,
    report: measured,
    problem: optionalText(info.problem),
  };
}

export function parseBuilderOverview(value: unknown): BuilderOverview {
  const overview = record(value);
  const storage = record(overview.storage);
  return {
    location: text(overview.location),
    sources: list(overview.sources, source),
    definitions: list(overview.definitions, definition),
    jobs: list(overview.jobs, job),
    sourcesBytes: count(storage.sources_bytes),
    jobsBytes: count(storage.jobs_bytes),
    freeBytes: optionalCount(overview.freeBytes),
  };
}

export function parseOfficialCatalog(value: unknown): OfficialCatalog | null {
  if (value === null) return null;
  const catalog = record(value);
  return {
    publisher: text(catalog.publisher),
    sequence: count(catalog.sequence),
    generated: text(catalog.generated),
    packs: list(catalog.packs, (entry) => {
      const pack = record(entry);
      const kind = text(pack.kind);
      if (kind !== "articles" && kind !== "images") throw new Error("Invalid pack kind");
      return {
        packId: text(pack.packId),
        kind,
        project: text(pack.project),
        snapshot: text(pack.snapshot),
        lineage: text(pack.lineage),
        version: count(pack.version),
        title: text(pack.title),
        bytes: count(pack.bytes),
        downloadBytes: count(pack.downloadBytes),
        downloadedBytes: count(pack.downloadedBytes),
        requiredFreeBytes: count(pack.requiredFreeBytes),
        installed: flag(pack.installed),
        updatesVersion: optionalCount(pack.updatesVersion),
      };
    }),
    freeBytes: optionalCount(catalog.freeBytes),
  };
}

/** `20261101` or `2026-11-01` as `2026-11-01`. */
export function snapshotDate(value: string): string {
  return /^\d{8}$/.test(value) ? `${value.slice(0, 4)}-${value.slice(4, 6)}-${value.slice(6)}` : value;
}

/** A date from seconds since the epoch, as `YYYY-MM-DD` (UTC). */
export function dayOf(seconds: number): string {
  return new Date(seconds * 1000).toISOString().slice(0, 10);
}

export function sourceStatus(source: BuilderSource): string {
  return source.present
    ? `Imported ${dayOf(source.importedAt)} · SHA-256 last checked ${dayOf(source.verifiedAt)}`
    : "Missing or changed since import: verify it or import it again.";
}

/** The number of files in a job's verified set (`artifacts`), 0 if none. */
function packFiles(artifacts: unknown): number {
  if (artifacts === null || artifacts === undefined) return 0;
  const files = (artifacts as { files?: unknown }).files;
  if (typeof artifacts !== "object" || !Array.isArray(files) || files.length > 4096) invalid();
  return files.length;
}

export function jobStatus(job: BuilderJob): string {
  if (job.problem !== null) return `Damaged job: ${job.problem}`;
  if (job.interrupted) return "Interrupted (its process stopped). It can be resumed.";
  switch (job.state) {
    case "queued": return "Waiting to start.";
    case "running": return `Building: ${job.stage ?? "working"} (${job.articlesDone} of ${job.articlesTotal} articles).`;
    case "cancelled": return "Cancelled. It can be run again and resumes where it stopped.";
    case "failed": return `Failed: ${job.error ?? "unknown error"}. It can be run again.`;
    case "succeeded":
      return job.hasPack
        ? `Built: ${job.articles ?? 0} articles, ${job.images ?? 0} images, ${formatBytes(job.artifactBytes ?? 0)} in ${job.packFiles} pack file${job.packFiles === 1 ? "" : "s"}.`
        : "Built, but its pack files are missing or no longer verify.";
    default: return "Unknown state.";
  }
}

/** Whether there is room for an official pack, and the words to say so. */
export function officialSpace(pack: OfficialPack, freeBytes: number | null): { fits: boolean; note: string } {
  const need = formatBytes(pack.requiredFreeBytes);
  if (freeBytes === null) return { fits: true, note: `Needs ${need} free.` };
  return freeBytes >= pack.requiredFreeBytes
    ? { fits: true, note: `Needs ${need} free; ${formatBytes(freeBytes)} available.` }
    : { fits: false, note: `Needs ${need} free, but only ${formatBytes(freeBytes)} is available.` };
}

export function parseBuildEstimate(value: unknown): BuildEstimate {
  const outer = record(value);
  const estimate = record(outer.estimate);
  return {
    articles: count(estimate.articles),
    sourceBytes: count(estimate.source_bytes),
    basedOnBuilds: count(estimate.based_on_builds),
    basedOnArticles: count(estimate.based_on_articles),
    images: optionalCount(estimate.images),
    downloadBytes: optionalCount(estimate.download_bytes),
    packBytes: optionalCount(estimate.pack_bytes),
    installedBytes: optionalCount(estimate.installed_bytes),
    deduplicatedBytes: optionalCount(estimate.deduplicated_bytes),
    workingBytes: optionalCount(estimate.working_bytes),
    freeBytes: optionalCount(outer.freeBytes),
  };
}

export function parseJobProgress(value: unknown): JobProgress {
  const event = record(value);
  return {
    jobId: text(event.jobId),
    stage: text(event.stage),
    done: count(event.done),
    total: count(event.total),
    downloadedBytes: count(event.downloadedBytes),
  };
}

export function parseJobLog(value: unknown): JobLogLine[] {
  return list(value, (entry) => {
    const line = record(entry);
    const detail = line.detail === undefined || line.detail === null ? {} : record(line.detail);
    const error = typeof detail.error === "string" ? detail.error : null;
    const parts = error !== null ? [error] : Object.entries(detail)
      .filter(([, v]) => typeof v === "number" || typeof v === "string")
      .slice(0, 6)
      .map(([k, v]) => `${k.replace(/_/g, " ")} ${typeof v === "string" && v.length > 80 ? `${v.slice(0, 80)}…` : v}`);
    return { time: count(line.time), event: text(line.event), detail: parts.join(", ") };
  });
}

/** The estimate in words, and whether there is room to build. */
export function estimateSummary(estimate: BuildEstimate): { lines: string[]; fits: boolean; space: string } {
  const lines = [
    `${estimate.articles} articles counted; the dump file (${formatBytes(estimate.sourceBytes)}) is already on this computer.`,
  ];
  if (estimate.basedOnBuilds === 0 || estimate.downloadBytes === null) {
    lines.push("Sizes are not known yet: nothing from this wiki has been built here, so there is nothing measured to scale. They are measured during the build.");
  } else {
    const basis = `scaled from ${estimate.basedOnBuilds} earlier ${estimate.basedOnBuilds === 1 ? "build" : "builds"} of ${estimate.basedOnArticles} articles from this wiki`;
    lines.push(`About ${estimate.images ?? 0} images and ${formatBytes(estimate.downloadBytes)} to download (${basis}).`);
    lines.push(`Pack about ${formatBytes(estimate.packBytes ?? 0)}; installed about ${formatBytes(estimate.installedBytes ?? 0)}, after about ${formatBytes(estimate.deduplicatedBytes ?? 0)} saved by storing shared images once.`);
  }
  const need = estimate.workingBytes;
  const free = estimate.freeBytes;
  if (need === null) {
    return { lines, fits: true, space: free === null ? "Free disk space is unknown." : `${formatBytes(free)} free on this disk.` };
  }
  if (free === null) return { lines, fits: true, space: `Needs about ${formatBytes(need)} free while it builds.` };
  return free >= need
    ? { lines, fits: true, space: `Needs about ${formatBytes(need)} free while it builds; ${formatBytes(free)} available.` }
    : { lines, fits: false, space: `Needs about ${formatBytes(need)} free while it builds, but only ${formatBytes(free)} is available.` };
}

/** What a finished build measured, in words. */
export function reportLines(report: BuildReport): string[] {
  const lines = [
    `${report.articles} articles; ${report.images} images (${report.imageReferences} shown in all).`,
    `Downloaded ${formatBytes(report.downloadedBytes)} besides the ${formatBytes(report.sourceBytes)} dump file.`,
    `Articles ${formatBytes(report.articleBytes)} · images ${formatBytes(report.mediaBytes)} · search index ${formatBytes(report.indexBytes)}.`,
    `Pack ${formatBytes(report.packBytes)}; installs as ${formatBytes(report.installedBytes)}. Storing shared images once saved ${formatBytes(report.deduplicatedBytes)}.`,
  ];
  if (report.mapsDrawn > 0) lines.push(`${report.mapsDrawn} maps drawn for offline use.`);
  return lines;
}

/** What can be done with a build now. */
export function jobActions(job: BuilderJob): { cancel: boolean; runAgain: boolean; resume: boolean; finished: boolean } {
  const usable = job.problem === null && job.state !== null;
  const running = usable && job.state === "running" && !job.interrupted;
  return {
    cancel: running || (usable && job.state === "queued"),
    runAgain: usable && (job.state === "cancelled" || job.state === "failed" || job.state === "queued"),
    resume: usable && job.state === "running" && job.interrupted,
    finished: usable && job.state === "succeeded" && job.hasPack,
  };
}

/** Whole-percent progress for a running build, or null when not measurable. */
export function progressPercent(done: number, total: number): number | null {
  if (total <= 0) return null;
  return Math.min(100, Math.floor((done * 100) / total));
}

/** UPD-002: what installing an official pack did, in plain words. */
export function officialInstallText(pack: OfficialPack): string {
  return pack.updatesVersion !== null
    ? `Updated ${pack.title} from version ${pack.updatesVersion} to ${pack.version}. Its articles are read from the new version; the old one was removed once the new one was in place.`
    : `Installed ${pack.title} as a Verified publisher pack. Its articles are now found by search.`;
}

/** UPD-003: an article in a pack comparison. */
export interface ComparedArticle {
  pageId: number;
  title: string;
  revisionId: number;
}

export interface RevisedArticle {
  pageId: number;
  title: string;
  oldRevisionId: number;
  newRevisionId: number;
}

/** UPD-003: a rebuilt pack compared with its earlier build. */
export interface PackComparison {
  oldPackId: string;
  oldSnapshot: string;
  newPackId: string;
  newSnapshot: string;
  added: ComparedArticle[];
  removed: ComparedArticle[];
  revised: RevisedArticle[];
  unchanged: number;
  imagesAdded: number;
  imagesRemoved: number;
  imagesKept: number;
}

/** The Rust `PackComparison` (snake_case), or null when there is no earlier build. */
export function parsePackComparison(value: unknown): PackComparison | null {
  if (value === null) return null;
  const c = record(value);
  const article = (entry: unknown): ComparedArticle => {
    const a = record(entry);
    return { pageId: count(a.page_id), title: text(a.title), revisionId: count(a.revision_id) };
  };
  const old = record(c.old);
  const now = record(c.new);
  return {
    oldPackId: text(old.pack_id),
    oldSnapshot: text(old.snapshot),
    newPackId: text(now.pack_id),
    newSnapshot: text(now.snapshot),
    added: list(c.added, article),
    removed: list(c.removed, article),
    revised: list(c.revised, (entry) => {
      const a = record(entry);
      return {
        pageId: count(a.page_id),
        title: text(a.title),
        oldRevisionId: count(a.old_revision_id),
        newRevisionId: count(a.new_revision_id),
      };
    }),
    unchanged: count(c.unchanged),
    imagesAdded: count(c.images_added),
    imagesRemoved: count(c.images_removed),
    imagesKept: count(c.images_kept),
  };
}

/** One line summing up a comparison. */
export function comparisonSummary(c: PackComparison): string {
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
  return `Compared with ${c.oldPackId} (dump ${snapshotDate(c.oldSnapshot)}): ` +
    `${plural(c.revised.length, "article")} revised, ${c.added.length} added, ${c.removed.length} removed, ` +
    `${c.unchanged} unchanged; ${plural(c.imagesAdded, "image")} added, ${c.imagesRemoved} removed, ${c.imagesKept} kept.`;
}

/** UPD-003: what a rebase changed, in plain words. */
export function rebaseText(r: { generation: string; member: string; packId: string; previousPackId: string; previousGeneration: string }): string {
  return `The definition now uses the ${r.generation} dump (was ${r.previousGeneration}); your selection is unchanged. ` +
    `Import ${r.member} under Source Data, then build: it makes the new pack ${r.packId}, and ${r.previousPackId} is kept.`;
}

/** A plausible dump generation and a SHA-256, before anything is fetched. */
export function rebaseInputProblem(generation: string, sha256: string): string | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(generation.trim())) return "Enter the dump date as YYYY-MM-DD.";
  if (!/^[0-9a-f]{64}$/.test(sha256.trim())) return "Enter the checksum list's SHA-256: 64 lowercase hex digits.";
  return null;
}
