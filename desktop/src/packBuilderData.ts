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
  updatedAt: number;
  error: string | null;
  artifactBytes: number | null;
  hasPack: boolean;
  articles: number | null;
  images: number | null;
  installedBytes: number | null;
  problem: string | null;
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
  project: string;
  snapshot: string;
  title: string;
  bytes: number;
  downloadedBytes: number;
  requiredFreeBytes: number;
  installed: boolean;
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

function job(value: unknown): BuilderJob {
  const info = record(value);
  const state = info.state;
  if (state !== null && state !== undefined && (typeof state !== "string" || !JOB_STATES.includes(state as JobState))) invalid();
  const report = info.report === null || info.report === undefined ? null : record(info.report);
  return {
    jobId: text(info.job_id),
    definitionId: optionalText(info.definition_id),
    packId: optionalText(info.pack_id),
    state: (state ?? null) as JobState | null,
    interrupted: flag(info.interrupted),
    stage: optionalText(info.stage),
    articlesDone: count(info.articles_done),
    articlesTotal: count(info.articles_total),
    updatedAt: count(info.updated_at),
    error: optionalText(info.error),
    artifactBytes: optionalCount(info.artifact_bytes),
    hasPack: info.artifact !== null && info.artifact !== undefined,
    articles: report ? count(report.articles) : null,
    images: report ? count(report.images) : null,
    installedBytes: report ? count(report.installed_bytes) : null,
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
      return {
        packId: text(pack.packId),
        project: text(pack.project),
        snapshot: text(pack.snapshot),
        title: text(pack.title),
        bytes: count(pack.bytes),
        downloadedBytes: count(pack.downloadedBytes),
        requiredFreeBytes: count(pack.requiredFreeBytes),
        installed: flag(pack.installed),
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
        ? `Built: ${job.articles ?? 0} articles, ${job.images ?? 0} images, ${formatBytes(job.artifactBytes ?? 0)} pack.`
        : "Built, but the pack file is missing or no longer verifies.";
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
