/** SEC-002: validate a pack's licence and image credits before showing them.
 * The values come from the pack on disk, so they are untrusted: strict
 * shapes, bounded sizes, and only plain `https` links. */

export interface PackCredit {
  file: string;
  creator: string;
  license: string;
  sourceLink: string | null;
  note: string | null;
}

export interface PackNotices {
  licenseName: string;
  licenseLink: string | null;
  totalCredits: number;
  truncated: boolean;
  offset: number;
  credits: PackCredit[];
}

/** Most credits one page may carry; matches the native limit. */
export const MAX_NOTICE_PAGE = 100;
const MAX_TEXT = 1024;
const MAX_LINK = 2048;

function invalid(): never {
  throw new Error("Invalid pack notices");
}

function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}

function text(value: unknown, max = MAX_TEXT): string {
  if (typeof value !== "string" || value.length > max) invalid();
  return value;
}

function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) invalid();
  return value;
}

/** An `https` link without credentials or control characters, or null. */
function link(value: unknown): string | null {
  if (value === null) return null;
  const raw = text(value, MAX_LINK);
  if (/[\u0000-\u001f\u007f-\u009f\s]/.test(raw)) invalid();
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return invalid();
  }
  if (url.protocol !== "https:" || url.username !== "" || url.password !== "" || url.hostname === "") invalid();
  return raw;
}

function optionalText(value: unknown): string | null {
  return value === null ? null : text(value);
}

export function parsePackNotices(value: unknown): PackNotices {
  const item = record(value);
  if (typeof item.truncated !== "boolean") invalid();
  if (!Array.isArray(item.credits) || item.credits.length > MAX_NOTICE_PAGE) invalid();
  const credits = item.credits.map((entry): PackCredit => {
    const credit = record(entry);
    return {
      file: text(credit.file, 512),
      creator: text(credit.creator),
      license: text(credit.license),
      sourceLink: link(credit.source_link),
      note: optionalText(credit.note),
    };
  });
  const totalCredits = count(item.total_credits);
  const offset = count(item.offset);
  if (offset + credits.length > totalCredits) invalid();
  return {
    licenseName: text(item.license_name, 256),
    licenseLink: link(item.license_link),
    totalCredits,
    truncated: item.truncated,
    offset,
    credits,
  };
}

/** One line of what is shown for a credit, e.g. `Gustavb · CC BY-SA 3.0`. */
export function creditLine(credit: PackCredit): string {
  return `${credit.creator} · ${credit.license}`;
}
