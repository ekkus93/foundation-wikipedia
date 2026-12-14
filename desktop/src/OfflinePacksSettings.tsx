import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { parseSavedArticles, savedSummary, type SavedOfflineArticle } from "./offlineArticle";
import PackNoticesView from "./PackNoticesView";

type PackKind = "articles" | "images";

/** A verified pack awaiting the user's confirmation. */
interface PackReview {
  path: string;
  digest: string;
  packId: string;
  kind: PackKind;
  project: string;
  lineage: string;
  version: number;
  trustLabel: string;
  trustDescription: string;
  articles: number;
  images: number;
  declaredBytes: number;
  licenseNotice: string;
}

interface InstalledPack {
  /** The pack's identity, used to remove it and list its notices. */
  digest: string;
  packId: string;
  kind: PackKind;
  project: string;
  lineage: string;
  version: number;
  trustLabel: string;
  trustDescription: string;
  articles: number;
  images: number;
  bytes: number;
  /** Article packs: image volumes they use that are not installed. */
  missingVolumes: string[];
  /** False when the pack's file has gone; it is not read until it returns. */
  available: boolean;
}

const text = (value: unknown, max = 512): string => {
  if (typeof value !== "string" || value.length > max) throw new Error("Invalid offline pack data");
  return value;
};
const count = (value: unknown): number => {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) throw new Error("Invalid offline pack data");
  return value;
};
const flag = (value: unknown): boolean => {
  if (typeof value !== "boolean") throw new Error("Invalid offline pack data");
  return value;
};
const kind = (value: unknown): PackKind => {
  if (value !== "articles" && value !== "images") throw new Error("Invalid offline pack data");
  return value;
};
const digest = (value: unknown): string => {
  const hex = text(value, 64);
  if (!/^[0-9a-f]{64}$/.test(hex)) throw new Error("Invalid offline pack data");
  return hex;
};

/** Validate the native review DTO before showing it. */
export function parsePackReview(value: unknown, path: string): PackReview {
  const record = value as Record<string, unknown>;
  if (typeof value !== "object" || value === null) throw new Error("Invalid offline pack data");
  return {
    path,
    digest: digest(record.digest),
    packId: text(record.pack_id, 256),
    kind: kind(record.kind),
    project: text(record.project, 64),
    lineage: text(record.lineage, 256),
    version: count(record.version),
    trustLabel: text(record.trust_label, 64),
    trustDescription: text(record.trust_description),
    articles: count(record.articles),
    images: count(record.images),
    declaredBytes: count(record.declared_bytes),
    licenseNotice: text(record.license_notice, 512),
  };
}

/** Validate the native installed-pack list. */
export function parseInstalledPacks(value: unknown): InstalledPack[] {
  if (!Array.isArray(value) || value.length > 10_000) throw new Error("Invalid offline pack data");
  return value.map((item) => {
    const record = item as Record<string, unknown>;
    if (typeof item !== "object" || item === null) throw new Error("Invalid offline pack data");
    const missing = record.missing_volumes;
    if (!Array.isArray(missing) || missing.length > 4096) throw new Error("Invalid offline pack data");
    return {
      digest: digest(record.digest),
      packId: text(record.pack_id, 256),
      kind: kind(record.kind),
      project: text(record.project, 64),
      lineage: text(record.lineage, 256),
      version: count(record.version),
      trustLabel: text(record.trust_label, 64),
      trustDescription: text(record.trust_description),
      articles: count(record.articles),
      images: count(record.images),
      bytes: count(record.bytes),
      missingVolumes: missing.map((volume) => text(volume, 256)),
      available: flag(record.available),
    };
  });
}

function formatBytes(bytes: number): string {
  const mib = bytes / (1024 * 1024);
  return mib >= 1 ? `${mib.toFixed(1)} MB` : `${bytes} bytes`;
}

/** The trust status with its explanation (shared text from Rust). */
function TrustStatus({ label, description }: { label: string; description: string }) {
  return (
    <div className="pack-trust" aria-label={`Trust status: ${label}. ${description}`}>
      <strong>{label}</strong>
      <span>{description}</span>
    </div>
  );
}

/** What a pack holds, in a few words. */
function packContents(pack: { kind: PackKind; articles: number; images: number }): string {
  return pack.kind === "articles"
    ? `${pack.articles} article${pack.articles === 1 ? "" : "s"}`
    : `${pack.images} image${pack.images === 1 ? "" : "s"} for article packs`;
}

/**
 * Settings › Wikipedia & Offline Data: import a `.wpack` (verified and
 * reviewed before installing), and remove installed packs. Every installed
 * pack is searched and read together (ADR 0012); image volumes hold the
 * images article packs share.
 */
export default function OfflinePacksSettings({ reviewPath = null }: { reviewPath?: string | null } = {}) {
  const [packs, setPacks] = useState<InstalledPack[] | null>(null);
  const [legacy, setLegacy] = useState(false);
  const [review, setReview] = useState<PackReview | null>(null);
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const [confirmLegacy, setConfirmLegacy] = useState(false);
  const [noticesFor, setNoticesFor] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  async function refresh() {
    try {
      setPacks(parseInstalledPacks(await invoke<unknown>("list_offline_packs")));
      setLegacy((await invoke<unknown>("has_legacy_offline_packs")) === true);
    } catch (error) {
      setMessage(String(error));
    }
  }

  useEffect(() => {
    void refresh();
  }, []);

  // PUI-001: a pack built in the Pack Builder, reviewed here like an import.
  useEffect(() => {
    if (reviewPath === null) return;
    void run(async () => {
      setMessage("Verifying pack…");
      setReview(parsePackReview(await invoke<unknown>("review_offline_pack", { path: reviewPath }), reviewPath));
      return null;
    });
  }, [reviewPath]);

  async function run(action: () => Promise<string | null>) {
    setBusy(true);
    setMessage(null);
    try {
      setMessage(await action());
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(false);
    }
  }

  const importPack = () => run(async () => {
    const path = await invoke<unknown>("pick_offline_pack");
    if (path === null) return null;
    const chosen = text(path, 4096);
    setMessage("Verifying pack…");
    setReview(parsePackReview(await invoke<unknown>("review_offline_pack", { path: chosen }), chosen));
    return null;
  });

  const install = (pending: PackReview) => run(async () => {
    setReview(null);
    digest(await invoke<unknown>("install_offline_pack", { path: pending.path }));
    await refresh();
    return pending.kind === "articles"
      ? `Installed ${pending.packId}. Its articles are now found by search.`
      : `Installed the image volume ${pending.packId}.`;
  });

  const remove = (pack: InstalledPack) => run(async () => {
    setConfirmRemove(null);
    setNoticesFor((open) => (open === pack.digest ? null : open));
    await invoke("remove_offline_pack", { digest: pack.digest });
    await refresh();
    return `Removed ${pack.packId}.`;
  });

  const removeLegacy = () => run(async () => {
    setConfirmLegacy(false);
    await invoke("remove_legacy_offline_packs");
    await refresh();
    return "Removed the packs in the old format.";
  });

  return (
    <section className="offline-packs" aria-label="Offline packs">
      <h2>Offline packs</h2>
      <p>
        Read Wikipedia without a connection from installed packs. With <em>Work offline</em> on,
        the reader searches every installed pack. Custom packs are checked for integrity before
        installing and are never shown as coming from a verified publisher.
      </p>
      <button type="button" disabled={busy || review !== null} onClick={() => void importPack()}>
        Import a .wpack file
      </button>
      {message && <p role="status">{message}</p>}

      {review && (
        <div className="pack-review" role="dialog" aria-label="Install pack?">
          <h3>Install this pack?</h3>
          <TrustStatus label={review.trustLabel} description={review.trustDescription} />
          <dl>
            <dt>Pack</dt><dd>{review.packId} (version {review.version})</dd>
            <dt>Wikipedia edition</dt><dd>{review.project}</dd>
            <dt>Contents</dt><dd>{packContents(review)}</dd>
            <dt>Size</dt><dd>{formatBytes(review.declaredBytes)}</dd>
            <dt>Licence</dt><dd>{review.licenseNotice}</dd>
          </dl>
          <button type="button" disabled={busy} onClick={() => void install(review)}>Install</button>
          <button type="button" disabled={busy} onClick={() => { setReview(null); setMessage("Import cancelled. Nothing was installed."); }}>Cancel</button>
        </div>
      )}

      <h3>Installed packs</h3>
      {packs === null ? <p>Loading…</p> : packs.length === 0 ? <p>No offline packs are installed.</p> : (
        <ul className="installed-packs">
          {packs.map((pack) => (
            <li key={pack.digest}>
              <strong>{pack.packId}</strong> <span>version {pack.version}</span>
              <TrustStatus label={pack.trustLabel} description={pack.trustDescription} />
              <span>{pack.project} · {packContents(pack)} · {formatBytes(pack.bytes)}</span>
              {!pack.available && <p role="note">This pack's file is missing, so its articles are not shown. Restore the file, or remove the pack.</p>}
              {pack.missingVolumes.length > 0 && <p role="note">Some of its images are in image volumes that are not installed; those images are not shown.</p>}
              <div>
                {pack.kind === "articles" && pack.available && (
                  <button type="button" aria-label={`Licence and credits of ${pack.packId}`} aria-expanded={noticesFor === pack.digest}
                    onClick={() => setNoticesFor(noticesFor === pack.digest ? null : pack.digest)}>Licence and credits</button>
                )}
                {confirmRemove === pack.digest ? (
                  <>
                    <span>Remove {pack.packId}? </span>
                    <button type="button" disabled={busy} aria-label={`Remove ${pack.packId}`}
                      onClick={() => void remove(pack)}>Remove</button>
                    <button type="button" disabled={busy} onClick={() => setConfirmRemove(null)}>Cancel</button>
                  </>
                ) : (
                  <button type="button" disabled={busy} aria-label={`Remove ${pack.packId}…`}
                    onClick={() => setConfirmRemove(pack.digest)}>Remove…</button>
                )}
              </div>
              {noticesFor === pack.digest && <PackNoticesView digest={pack.digest} name={pack.packId} onClose={() => setNoticesFor(null)} />}
            </li>
          ))}
        </ul>
      )}
      {legacy && (
        <div role="note">
          <h3>Packs in the old format</h3>
          <p>Packs installed by an earlier version of the app are still on disk. This version does not read them; install current copies, then remove these to free the space.</p>
          {confirmLegacy ? (
            <>
              <span>Remove every pack in the old format? Installed packs and saved articles, with their images, are kept. </span>
              <button type="button" disabled={busy} onClick={() => void removeLegacy()}>Remove</button>
              <button type="button" disabled={busy} onClick={() => setConfirmLegacy(false)}>Cancel</button>
            </>
          ) : (
            <button type="button" disabled={busy} onClick={() => setConfirmLegacy(true)}>Remove old packs…</button>
          )}
        </div>
      )}
      <SavedArticlesList />
    </section>
  );
}

/** UX-004: articles saved one at a time with the Offline action. */
function SavedArticlesList() {
  const [saved, setSaved] = useState<SavedOfflineArticle[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function load() {
    try {
      setSaved(parseSavedArticles(await invoke("list_saved_offline_articles")));
      setError(null);
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "Saved articles are unavailable.");
    }
  }

  useEffect(() => { void load(); }, []);

  async function remove(article: SavedOfflineArticle) {
    setBusy(true);
    try {
      await invoke("remove_saved_offline_article", { project: article.project, pageId: article.pageId });
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "The saved article could not be removed.");
    } finally {
      setBusy(false);
      await load();
    }
  }

  return (
    <>
      <h3>Saved articles</h3>
      <p>Articles you saved with the reader's Offline action, with their images. Removing one keeps any image an installed pack uses.</p>
      {error && <p role="alert">{error}</p>}
      {saved === null ? (error ? null : <p>Loading…</p>) : saved.length === 0 ? <p>No articles are saved.</p> : (
        <ul className="installed-packs">
          {saved.map((article) => (
            <li key={`${article.project}:${article.pageId}`}>
              <strong>{article.title}</strong> <span>({article.project})</span>
              <div><span>{savedSummary(article)}</span></div>
              <button type="button" disabled={busy} onClick={() => void remove(article)}
                aria-label={`Remove saved article ${article.title}`}>Remove</button>
            </li>
          ))}
        </ul>
      )}
    </>
  );
}
