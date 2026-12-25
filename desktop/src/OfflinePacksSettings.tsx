import { useContext, useEffect, useRef, useState } from "react";
import { WorkOfflineContext, workOfflineHint } from "./readerOfflineMode";
import { invokeChanging } from "./libraryChanges";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { parseSavedArticles, savedSummary, type SavedOfflineArticle } from "./offlineArticle";
import PackNoticesView from "./PackNoticesView";
import { escapeCancels, focusOnMount, useReturnFocus } from "./focus";
import { parseOfficialCatalog } from "./packBuilderData";
import { ErrorMessage } from "./ErrorMessage";
import {
  actionLabel, actionNote, packAvailabilityLines, parseRepairActions, parseVolumes,
  type RepairAction, type VolumeDependency,
} from "./packAvailability";

type PackKind = "articles" | "images";

/** A verified pack awaiting the user's confirmation. */
interface PackReview {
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
  /** Installing it restores an installed pack that is missing or damaged. */
  restores: boolean;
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
  /** Article packs: every image volume they name, with its state (REM-014). */
  volumes: VolumeDependency[];
  textInstalled: boolean;
  imagesComplete: boolean;
  /** What can be done about each volume that is not present. */
  repairActions: RepairAction[];
  /** False when the pack's file has gone or it failed verification. */
  available: boolean;
  /** Why it is not read. */
  condition: PackCondition;
}

type PackCondition = "ready" | "missing" | "failed-verification" | "damaged";
const CONDITIONS: readonly PackCondition[] = ["ready", "missing", "failed-verification", "damaged"];
const condition = (value: unknown): PackCondition => {
  if (!CONDITIONS.includes(value as PackCondition)) throw new Error("Invalid offline pack data");
  return value as PackCondition;
};
/** What to do about a pack that is not read. */
const CONDITION_NOTES: Record<Exclude<PackCondition, "ready">, string> = {
  missing: "This pack's file is missing, so its articles are not shown. Restore the storage it was on, import the same pack file again to restore it, or remove the pack.",
  "failed-verification": "This pack failed verification with this app's publisher keys, so its articles are not shown. It is kept so it can be checked; remove it, or install a verified copy.",
  damaged: "This pack's file is damaged, so its articles are not shown. Import the same pack file again to restore it, or remove the pack.",
};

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

/** Packs awaiting confirmation together (one file, a folder or a built set). */
interface SetReview {
  /** In install order: image volumes first. */
  packs: PackReview[];
  /** Files among them that are installed already (skipped). */
  alreadyInstalled: string[];
}

/** Validate the native set-review DTO before showing it. */
export function parseSetReview(value: unknown): SetReview {
  const record = value as Record<string, unknown>;
  if (typeof value !== "object" || value === null) throw new Error("Invalid offline pack data");
  const packs = record.packs;
  const installed = record.already_installed;
  if (!Array.isArray(packs) || packs.length > 4096 || !Array.isArray(installed) || installed.length > 4096) {
    throw new Error("Invalid offline pack data");
  }
  return {
    packs: packs.map(parsePackReview),
    alreadyInstalled: installed.map((name) => text(name, 512)),
  };
}

/** Validate one pack of a review. */
function parsePackReview(value: unknown): PackReview {
  const record = value as Record<string, unknown>;
  if (typeof value !== "object" || value === null) throw new Error("Invalid offline pack data");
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
    declaredBytes: count(record.declared_bytes),
    licenseNotice: text(record.license_notice, 512),
    restores: flag(record.restores),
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
      volumes: parseVolumes(record.volumes),
      textInstalled: flag(record.text_installed),
      imagesComplete: flag(record.images_complete),
      repairActions: parseRepairActions(record.repair_actions),
      available: flag(record.available),
      condition: condition(record.condition),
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
    <div className="pack-trust" role="group" aria-label="Trust status">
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
export default function OfflinePacksSettings({ reviewPaths = null, repairRequest = null }: {
  reviewPaths?: string[] | null;
  /** An image-volume repair chosen in the reader's article banner. */
  repairRequest?: { id: number; action: RepairAction } | null;
} = {}) {
  const offline = useContext(WorkOfflineContext);
  const [packs, setPacks] = useState<InstalledPack[] | null>(null);
  const [legacy, setLegacy] = useState(false);
  const [searchState, setSearchState] = useState<string>("ready");
  const [rebuildProgress, setRebuildProgress] = useState<[number, number] | null>(null);
  const [rebuildStarted, setRebuildStarted] = useState(false);
  const [stoppingRebuild, setStoppingRebuild] = useState(false);
  const rebuildChannel = useRef<number | null>(null);
  const [review, setReview] = useState<SetReview | null>(null);
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const [confirmLegacy, setConfirmLegacy] = useState(false);
  /** The "Remove…" button to focus again after its confirmation is cancelled. */
  const [returnTo, setReturnTo] = useState<string | null>(null);
  const [noticesFor, setNoticesFor] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  /** The lineage of an official volume awaiting the download confirmation. */
  const [confirmDownload, setConfirmDownload] = useState<string | null>(null);
  const [downloading, setDownloading] = useState<string | null>(null);

  // REM-016.3: what opened a review, download question or notices, so that
  // focus goes back there when it closes.
  const reviewOpener = useRef<HTMLElement | null>(null);
  const noticesOpener = useRef<HTMLElement | null>(null);
  const rememberOpener = () => { reviewOpener.current = document.activeElement as HTMLElement | null; };
  useReturnFocus(review !== null, reviewOpener, !busy);
  useReturnFocus(confirmDownload !== null, reviewOpener, !busy);
  useReturnFocus(noticesFor !== null, noticesOpener);
  const cancelReview = () => { setReview(null); setMessage("Import cancelled. Nothing was installed."); };

  async function refresh() {
    try {
      setPacks(parseInstalledPacks(await invoke<unknown>("list_offline_packs")));
      setLegacy((await invoke<unknown>("has_legacy_offline_packs")) === true);
      setSearchState(text(await invoke<unknown>("offline_search_state", { deep: false }), 32));
    } catch (error) {
      setMessage(String(error));
    }
  }

  useEffect(() => {
    void refresh();
    return () => {
      const channelId = rebuildChannel.current;
      rebuildChannel.current = null;
      if (channelId !== null) void invoke("cancel_offline_search_rebuild", { channelId }).catch(() => {});
    };
  }, []);

  // PUI-001, REM-002: a set built in the Pack Builder, reviewed here like
  // an import.
  useEffect(() => {
    if (reviewPaths === null) return;
    void reviewFiles(reviewPaths);
  }, [reviewPaths]);

  // A repair chosen in the reader opens the same flow as the pack row's button.
  useEffect(() => {
    if (repairRequest === null) return;
    void startRepair(repairRequest.action);
  }, [repairRequest?.id]);

  /** Import and restore open the existing import flow; a download first asks. */
  async function startRepair(action: RepairAction) {
    if (action.kind === "download-official-volume") {
      if (offline) {
        setMessage(workOfflineHint(`download ${action.lineage}, or import its file instead`));
        return;
      }
      setConfirmDownload(action.lineage);
      return;
    }
    await importPack();
  }

  const downloadVolume = (lineage: string) => run(async () => {
    setConfirmDownload(null);
    if (offline) return workOfflineHint(`download ${lineage}`);
    setDownloading(lineage);
    const stop = await listen<[number, number]>("official-download-progress", (event) => {
      const [done, total] = event.payload;
      setMessage(total > 0 ? `Downloading ${lineage}… ${formatBytes(done)} of ${formatBytes(total)}` : `Downloading ${lineage}…`);
    });
    try {
      setMessage("Checking the official catalog…");
      parseOfficialCatalog(await invoke("builder_official_catalog", { refresh: true }));
      const packId = await invoke<unknown>("official_volume_pack_id", { lineage });
      if (typeof packId !== "string" || packId.length === 0 || packId.length > 256) {
        return `The official catalog does not list the image volume ${lineage}. Import its file instead.`;
      }
      await invokeChanging<string>("builder_install_official", { packId });
      await refresh();
      return `Installed the image volume ${lineage}. Its images now show in the articles that use them.`;
    } finally {
      stop();
      setDownloading(null);
    }
  });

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

  const reviewFiles = (paths: string[]) => run(async () => {
    setMessage(paths.length === 1 ? "Verifying pack…" : `Verifying ${paths.length} packs…`);
    const found = parseSetReview(await invoke<unknown>("review_offline_packs", { paths }));
    if (found.packs.length === 0) {
      return found.alreadyInstalled.length === 1
        ? "This pack is already installed."
        : `All ${found.alreadyInstalled.length} packs are already installed.`;
    }
    setReview(found);
    return null;
  });

  const importPack = () => run(async () => {
    const path = await invoke<unknown>("pick_offline_pack");
    if (path === null) return null;
    await reviewFiles([text(path, 4096)]);
    return null;
  });

  const importFolder = () => run(async () => {
    const paths = await invoke<unknown>("pick_offline_pack_folder");
    if (paths === null) return null;
    if (!Array.isArray(paths) || paths.length > 4096) throw new Error("Invalid offline pack data");
    await reviewFiles(paths.map((path) => text(path, 4096)));
    return null;
  });

  const install = (pending: SetReview) => run(async () => {
    setReview(null);
    let installed: unknown;
    try {
      installed = await invokeChanging<unknown>("install_offline_packs");
    } finally {
      // A refused pack does not undo the others, so list them either way.
      await refresh();
    }
    if (!Array.isArray(installed)) throw new Error("Invalid offline pack data");
    installed.forEach(digest);
    const articles = pending.packs.filter((pack) => pack.kind === "articles");
    if (pending.packs.length === 1) {
      return articles.length === 1
        ? `Installed ${pending.packs[0].packId}. Its articles are now found by search.`
        : `Installed the image volume ${pending.packs[0].packId}.`;
    }
    return `Installed ${pending.packs.length} packs (${articles.length} with articles, ${pending.packs.length - articles.length} image volumes). Their articles are now found by search.`;
  });

  const remove = (pack: InstalledPack) => run(async () => {
    setConfirmRemove(null);
    setNoticesFor((open) => (open === pack.digest ? null : open));
    await invokeChanging("remove_offline_pack", { digest: pack.digest });
    await refresh();
    return `Removed ${pack.packId}.`;
  });

  const rebuildSearch = () => run(async () => {
    const progress = new Channel<[number, number]>();
    rebuildChannel.current = progress.id;
    setRebuildProgress([0, 0]);
    progress.onmessage = (counts) => {
      if (rebuildChannel.current === progress.id) {
        setRebuildStarted(true);
        setRebuildProgress(counts);
      } else {
        void invoke("cancel_offline_search_rebuild", { channelId: progress.id }).catch(() => {});
      }
    };
    try {
      return text(await invoke<unknown>("rebuild_offline_search", { progress }), 512);
    } finally {
      if (rebuildChannel.current === progress.id) {
        rebuildChannel.current = null;
        setRebuildProgress(null);
        setRebuildStarted(false);
        setStoppingRebuild(false);
        await refresh();
      }
    }
  });

  async function cancelRebuild() {
    const channelId = rebuildChannel.current;
    if (channelId === null) return;
    setStoppingRebuild(true);
    try {
      await invoke("cancel_offline_search_rebuild", { channelId });
    } catch (error) {
      if (rebuildChannel.current === channelId) {
        setMessage(String(error));
        setStoppingRebuild(false);
      }
    }
  }

  const checkSearch = () => run(async () => {
    const state = text(await invoke<unknown>("offline_search_state", { deep: true }), 32);
    setSearchState(state);
    return state === "ready" ? "Search covers every installed article." : SEARCH_PROBLEMS[state] ?? SEARCH_PROBLEMS.corrupt;
  });

  const removeLegacy = () => run(async () => {
    setConfirmLegacy(false);
    await invokeChanging("remove_legacy_offline_packs");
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
      <button type="button" disabled={busy || review !== null} onClick={() => { rememberOpener(); void importPack(); }}>
        Import a .wpack file
      </button>
      <button type="button" disabled={busy || review !== null} onClick={() => { rememberOpener(); void importFolder(); }}>
        Import a folder of packs
      </button>
      {message && <p role="status"><ErrorMessage message={message} /></p>}
      {downloading !== null && <button type="button" onClick={() => void invoke("builder_cancel_download")}>Cancel download</button>}
      {confirmDownload !== null && (
        <div className="pack-review" role="dialog" aria-label="Download image volume?" ref={focusOnMount}
          onKeyDown={escapeCancels(() => setConfirmDownload(null), busy)}>
          <h3>Download this image volume?</h3>
          <p>{confirmDownload} is published by the project. It downloads from the project's release host on GitHub, so it needs a connection, and installs only after its publisher signature and every byte verify. You can instead import its file with no connection.</p>
          <button type="button" disabled={busy} onClick={() => void downloadVolume(confirmDownload)}>Download</button>
          <button type="button" disabled={busy} onClick={() => setConfirmDownload(null)}>Cancel</button>
        </div>
      )}

      {review && (
        <div className="pack-review" role="dialog" aria-label={review.packs.length === 1 ? "Install pack?" : "Install packs?"} ref={focusOnMount}
          onKeyDown={escapeCancels(cancelReview, busy)}>
          <h3>{review.packs.length === 1 ? "Install this pack?" : `Install these ${review.packs.length} packs?`}</h3>
          {review.packs.length > 1 && (
            <p>All of them are installed, image volumes first; article packs show their images from the volumes.
              {" "}Total {formatBytes(review.packs.reduce((sum, pack) => sum + pack.declaredBytes, 0))}.</p>
          )}
          {review.alreadyInstalled.length > 0 && (
            <p role="note">Already installed, so skipped: {review.alreadyInstalled.join(", ")}.</p>
          )}
          {review.packs.map((pack) => (
            <div key={pack.digest}>
              <TrustStatus label={pack.trustLabel} description={pack.trustDescription} />
              <dl>
                <dt>Pack</dt><dd>{pack.packId} (version {pack.version})</dd>
                <dt>Wikipedia edition</dt><dd>{pack.project}</dd>
                <dt>Contents</dt><dd>{packContents(pack)}</dd>
                <dt>Size</dt><dd>{formatBytes(pack.declaredBytes)}</dd>
                <dt>Licence</dt><dd>{pack.licenseNotice}</dd>
              </dl>
              {pack.restores && <p role="note">This restores the installed copy of this pack, which is missing or damaged.</p>}
            </div>
          ))}
          <button type="button" disabled={busy} onClick={() => void install(review)}>Install</button>
          <button type="button" disabled={busy} onClick={cancelReview}>Cancel</button>
        </div>
      )}

      <h3>Installed packs</h3>
      {packs === null ? <p>Loading…</p> : packs.length === 0 ? <p>No offline packs are installed.</p> : (
        <ul className="installed-packs">
          {packs.map((pack) => (
            <li key={pack.digest}>
              <strong>{pack.packId}</strong> <span>version {pack.version}</span>
              {pack.condition !== "missing" && <TrustStatus label={pack.trustLabel} description={pack.trustDescription} />}
              <span>{pack.project} · {packContents(pack)} · {formatBytes(pack.bytes)}</span>
              {pack.condition !== "ready" && <p role="note">{CONDITION_NOTES[pack.condition]}</p>}
              <PackAvailabilityView pack={pack} busy={busy} onAction={(action) => { rememberOpener(); void startRepair(action); }} />
              <div>
                {pack.kind === "articles" && pack.available && (
                  <button type="button" aria-label={`Licence and credits of ${pack.packId}`} aria-expanded={noticesFor === pack.digest}
                    onClick={(event) => {
                      noticesOpener.current = event.currentTarget;
                      setNoticesFor(noticesFor === pack.digest ? null : pack.digest);
                    }}>Licence and credits</button>
                )}
                {confirmRemove === pack.digest ? (
                  <span onKeyDown={escapeCancels(() => { setConfirmRemove(null); setReturnTo(pack.digest); }, busy)}>
                    <span>Remove {pack.packId}? </span>
                    <button type="button" disabled={busy} aria-label={`Remove ${pack.packId}`}
                      onClick={() => void remove(pack)}>Remove</button>
                    <button type="button" disabled={busy} autoFocus onClick={() => { setConfirmRemove(null); setReturnTo(pack.digest); }}>Cancel</button>
                  </span>
                ) : (
                  <button type="button" disabled={busy} aria-label={`Remove ${pack.packId}…`}
                    autoFocus={returnTo === pack.digest}
                    onClick={() => { setReturnTo(null); setConfirmRemove(pack.digest); }}>Remove…</button>
                )}
              </div>
              {noticesFor === pack.digest && <PackNoticesView digest={pack.digest} name={pack.packId} onClose={() => setNoticesFor(null)} />}
            </li>
          ))}
        </ul>
      )}
      {searchState !== "ready" && (
        <div role="note">
          <h3>Search needs rebuilding</h3>
          <p>{SEARCH_PROBLEMS[searchState] ?? SEARCH_PROBLEMS.corrupt} Articles can still be opened. Rebuilding reads every installed pack again, with no network; it can take a few minutes.</p>
          {rebuildProgress === null ? (
            <button type="button" disabled={busy} onClick={() => void rebuildSearch()}>Rebuild search</button>
          ) : (
            <>
              <p role="status">{stoppingRebuild ? "Stopping search rebuild…" : rebuildProgress[1] > 0
                ? `Rebuilding search (${rebuildProgress[0]} of ${rebuildProgress[1]} articles)`
                : "Preparing to rebuild search…"}</p>
              <progress aria-label="Search rebuild progress" max={rebuildProgress[1] || undefined}
                value={rebuildProgress[1] ? rebuildProgress[0] : undefined} />
              <button type="button" disabled={!rebuildStarted || stoppingRebuild}
                onClick={() => void cancelRebuild()}>Cancel rebuild</button>
            </>
          )}
        </div>
      )}
      {searchState === "ready" && packs !== null && packs.length > 0 && (
        <p><button type="button" disabled={busy} onClick={() => void checkSearch()}>Check search</button></p>
      )}
      {legacy && (
        <div role="note">
          <h3>Packs in the old format</h3>
          <p>Packs installed by an earlier version of the app are still on disk. This version does not read them; install current copies, then remove these to free the space.</p>
          {confirmLegacy ? (
            <span onKeyDown={escapeCancels(() => { setConfirmLegacy(false); setReturnTo("legacy"); }, busy)}>
              <span>Remove every pack in the old format? Installed packs and saved articles, with their images, are kept. </span>
              <button type="button" disabled={busy} onClick={() => void removeLegacy()}>Remove</button>
              <button type="button" disabled={busy} autoFocus onClick={() => { setConfirmLegacy(false); setReturnTo("legacy"); }}>Cancel</button>
            </span>
          ) : (
            <button type="button" disabled={busy} autoFocus={returnTo === "legacy"} onClick={() => { setReturnTo(null); setConfirmLegacy(true); }}>Remove old packs…</button>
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
      await invokeChanging("remove_saved_offline_article", { project: article.project, pageId: article.pageId });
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
      {error && <p role="alert"><ErrorMessage message={error} /></p>}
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

/** REM-014: a pack's text and image state, one line per volume that is not present, and the repairs. */
function PackAvailabilityView({ pack, busy, onAction }: { pack: InstalledPack; busy: boolean; onAction: (action: RepairAction) => void }) {
  const offline = useContext(WorkOfflineContext);
  if (pack.kind === "images") return null;
  const lines = packAvailabilityLines(pack);
  return (
    <div className="pack-availability">
      <p>{lines.text}{lines.images && ` ${lines.images}`}</p>
      {lines.volumeLines.length > 0 && (
        <ul className="pack-volume-lines">
          {lines.volumeLines.map((line) => <li key={line} role="note">{line}</li>)}
        </ul>
      )}
      {pack.repairActions.length > 0 && (
        <div className="pack-repairs">
          {pack.repairActions.map((action) => (
            <span key={`${action.kind}:${action.lineage}`}>
              <button type="button" disabled={busy || (offline && action.kind === "download-official-volume")}
                onClick={() => onAction(action)}>{actionLabel(action)}</button>
              {offline && action.kind === "download-official-volume"
                ? <small> {workOfflineHint("download")}</small>
                : actionNote(action) && <small> {actionNote(action)}</small>}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

/** Why search needs rebuilding (REM-006). */
const SEARCH_PROBLEMS: Record<string, string> = {
  missing: "The search index is missing.",
  incompatible: "The search index is not one this version of the app makes.",
  stale: "The search index was made by an earlier version of the app.",
  incomplete: "The search index is missing some articles.",
  corrupt: "The search index is damaged.",
};
