import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { invokeChanging } from "./libraryChanges";
import { keepFocus } from "./focus";
import { listen } from "@tauri-apps/api/event";
import type { ReaderArticleContext } from "./OnlineReader";
import type { ReaderOfflineMode } from "./readerOfflineMode";
import { ErrorMessage } from "./ErrorMessage";
import {
  formatBytes,
  offlineActions,
  parseOfflineStatus,
  parseSaveOutcome,
  savedMessage,
  savedSummary,
  type OfflineArticleStatus,
} from "./offlineArticle";

interface Props {
  article: ReaderArticleContext;
  offlineMode: ReaderOfflineMode;
  onClose: () => void;
  onManagePacks: () => void;
}

/** UX-004: where the open article is available offline, and saving or
 * removing it with all its images. */
export default function OfflineArticlePanel({ article, offlineMode, onClose, onManagePacks }: Props) {
  const headingId = useId();
  const workOffline = useSyncExternalStore(offlineMode.subscribe, offlineMode.getSnapshot, offlineMode.getSnapshot);
  const [status, setStatus] = useState<OfflineArticleStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [downloaded, setDownloaded] = useState(0);
  const [busy, setBusy] = useState(false);
  const panelRef = useRef<HTMLElement>(null);

  async function refresh() {
    try {
      const raw = await invoke("offline_article_status", {
        project: article.project,
        pageId: article.pageId,
        // A page shown from live Wikipedia is held only in memory.
        cached: article.source === "online",
      });
      setStatus(parseOfflineStatus(raw));
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "Offline status unavailable.");
    }
  }

  useEffect(() => {
    setStatus(null);
    setResult(null);
    setError(null);
    void refresh();
  }, [article.project, article.pageId, article.revisionId, article.source]);

  useEffect(() => {
    panelRef.current?.focus();
  }, []);
  useEffect(() => keepFocus(panelRef.current), []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !saving) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, saving]);

  async function save() {
    setSaving(true);
    setDownloaded(0);
    setError(null);
    setResult(null);
    const stop = await listen<number>("offline-save-progress", (event) => {
      if (typeof event.payload === "number") setDownloaded(event.payload);
    });
    try {
      const outcome = parseSaveOutcome(await invokeChanging("save_offline_article", {
        project: article.project,
        pageId: article.pageId,
      }));
      setResult(savedMessage(outcome));
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "The article could not be saved.");
    } finally {
      stop();
      setSaving(false);
      await refresh();
    }
  }

  // Owner decision 18b: from the installed pack, so no connection is used.
  async function saveFromPack() {
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const outcome = await invokeChanging<unknown>("save_pack_offline_article", {
        project: article.project,
        pageId: article.pageId,
      });
      if (outcome === null) setError("No installed pack holds this article any more.");
      else setResult(savedMessage(parseSaveOutcome(outcome)));
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "The article could not be saved.");
    } finally {
      setBusy(false);
      await refresh();
    }
  }

  async function remove() {
    setBusy(true);
    setError(null);
    setResult(null);
    try {
      const removed = await invokeChanging<boolean>("remove_saved_offline_article", {
        project: article.project,
        pageId: article.pageId,
      });
      setResult(removed
        ? "Saved copy removed. Images an installed pack uses were kept."
        : "This article was not saved.");
    } catch (problem) {
      setError(typeof problem === "string" ? problem : "The saved copy could not be removed.");
    } finally {
      setBusy(false);
      await refresh();
    }
  }

  const actions = status ? offlineActions(status, workOffline, article.source) : null;
  return (
    <section className="offline-article" role="dialog" aria-modal="false" aria-labelledby={headingId}
      tabIndex={-1} ref={panelRef}>
      <header>
        <h2 id={headingId}>Offline</h2>
        <button type="button" aria-label="Close offline panel" onClick={onClose} disabled={saving}>×</button>
      </header>
      <p className="offline-article-title">{article.title}</p>
      {status === null && error === null && <p role="status">Checking…</p>}
      {status && <div className={`offline-status offline-status-${status.availability}`}>
        <strong>{status.label}</strong>
        <span>{status.description}</span>
        {status.saved && <span>Saved copy: {savedSummary(status.saved)}</span>}
        {article.source === "pack" && status.saved && status.packRevision !== null
          && status.saved.revisionId !== status.packRevision
          && <span>This pack has revision {status.packRevision}; updating replaces the saved copy with it.</span>}
        {article.source === "pack" && status.packAddsImages
          && <span>Images missing from the saved copy are now installed; updating adds them.</span>}
        {status.availability === "saved" && status.saved && status.saved.revisionId !== article.revisionId
          && article.source === "online" && <span>Wikipedia now shows revision {article.revisionId}; update the saved copy to keep it.</span>}
      </div>}
      {saving && <p role="status" aria-live="polite">
        Downloading the article and its images… {formatBytes(downloaded)} so far.
        <button type="button" onClick={() => void invoke("cancel_offline_save")}>Cancel</button>
      </p>}
      {result && <p role="status">{result}</p>}
      {error && <p role="alert" className="offline-error"><ErrorMessage message={error} /></p>}
      {actions && !saving && <div className="offline-actions">
        <button type="button" disabled={actions.done || actions.saveBlockedReason !== null || busy}
          onClick={() => void (actions.from === "pack" ? saveFromPack() : save())}>{actions.save}</button>
        {actions.remove && <button type="button" disabled={busy} onClick={() => void remove()}>Remove saved copy</button>}
        <button type="button" onClick={onManagePacks}>Manage packs</button>
      </div>}
      {actions?.saveBlockedReason && <p className="offline-hint">{actions.saveBlockedReason}</p>}
      <label className="offline-toggle">
        <input type="checkbox" checked={workOffline} disabled={saving}
          onChange={(event) => offlineMode.setOffline(event.target.checked)} />
        Work offline (all tabs)
      </label>
    </section>
  );
}
