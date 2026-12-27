import { useEffect, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { EDITIONS, isEdition, loadDefaultEdition, saveDefaultEdition } from "./defaultEdition";
import type { ReaderOfflineMode } from "./readerOfflineMode";

/** STATE-002 settings pages that previously had no content. */

function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} bytes`;
}

export function GeneralSettings() {
  const [edition, setEdition] = useState(loadDefaultEdition);
  const [message, setMessage] = useState<string | null>(null);
  return <section aria-label="General settings">
    <label>Default Wikipedia edition for new tabs{" "}
      <select value={edition} onChange={(event) => {
        if (!isEdition(event.target.value)) return;
        setEdition(event.target.value);
        setMessage(saveDefaultEdition(event.target.value)
          ? "Saved. New tabs start with this edition."
          : "This choice could not be saved; it applies until the app closes.");
      }}>
        {EDITIONS.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
      </select>
    </label>
    {message && <p role="status">{message}</p>}
    <p>Each tab can still switch edition in the reader. Installed packs keep their own edition.</p>
  </section>;
}

interface StorageUsage {
  packs: [string, number][];
  downloads: number;
  staging: number;
  legacy: number;
  personal_data: number;
}

function parseUsage(value: unknown): StorageUsage {
  const item = value as Record<string, unknown>;
  const count = (n: unknown) => (typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : 0);
  const packs = Array.isArray(item?.packs) ? item.packs.slice(0, 10_000)
    .filter((pack): pack is [string, number] => Array.isArray(pack) && typeof pack[0] === "string")
    .map(([id, bytes]) => [id.slice(0, 256), count(bytes)] as [string, number]) : [];
  return {
    packs, downloads: count(item?.downloads), staging: count(item?.staging), legacy: count(item?.legacy),
    personal_data: count(item?.personal_data),
  };
}

export function StorageSettings({ onOpenPacks }: { onOpenPacks: () => void }) {
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    void invoke<unknown>("offline_storage_usage")
      .then((value) => setUsage(parseUsage(value)))
      .catch(() => setError("Storage use could not be measured."));
  }, []);
  const packTotal = usage?.packs.reduce((sum, [, bytes]) => sum + bytes, 0) ?? 0;
  return <section aria-label="Storage">
    {error && <p role="alert">{error}</p>}
    {!usage && !error && <p role="status">Measuring…</p>}
    {usage && <>
      <h2>Offline packs: {formatBytes(packTotal)}</h2>
      {usage.packs.length === 0 ? <p>No offline packs are installed.</p>
        : <ul>{usage.packs.map(([id, bytes]) => <li key={id}>{id}: {formatBytes(bytes)}</li>)}</ul>}
      <button type="button" onClick={onOpenPacks}>Manage packs…</button>
      <h2>Other data</h2>
      <ul>
        <li>Partial pack downloads (kept to resume): {formatBytes(usage.downloads)}</li>
        <li>Interrupted installs (cleared automatically): {formatBytes(usage.staging)}</li>
        {usage.legacy > 0 && <li>Packs in the old format (not read; remove them under Manage packs): {formatBytes(usage.legacy)}</li>}
        <li>Personal reading data (bookmarks, history, chats, settings): {formatBytes(usage.personal_data)}</li>
      </ul>
      <p>Online articles are not stored; their images are cached only by the system web view.</p>
    </>}
  </section>;
}

export function PrivacySettings({ offlineMode, onOpenHistory }: { offlineMode: ReaderOfflineMode; onOpenHistory: () => void }) {
  const offline = useSyncExternalStore(offlineMode.subscribe, offlineMode.getSnapshot, offlineMode.getSnapshot);
  return <section aria-label="Privacy and network">
    <label><input type="checkbox" checked={offline} onChange={(event) => offlineMode.setOffline(event.target.checked)} />
      {" "}Work offline (no network requests; installed packs and saved articles still work)</label>
    <h2>What goes over the network</h2>
    <ul>
      <li>Online reading: searches and article requests go to Wikipedia (wikipedia.org); images and formulas load from Wikimedia servers. Nothing is requested while Work offline is on.</li>
      <li>Links to other sites open in your browser only after you confirm each one.</li>
      <li>Audio and video are not stored in packs. They play online only when you open one, after a one-time notice; they stream from Wikimedia's media servers (upload.wikimedia.org), which see your IP address and the file played. Nothing is saved, and nothing is requested while Work offline is on.</li>
      <li>AI chat: your question and the article text are not sent until you review a request and choose Send (preparing the review for a local or local-network model only asks that server which models it has). A local or local-network model receives the question and the listed passages; a hosted provider (Anthropic or OpenAI) receives them over the internet. While Work offline is on, no request is made to a model server, on this computer or elsewhere, or to a hosted provider: no chat, model list or connection test, and an answer still being written is stopped.</li>
      <li>Installed packs, search in packs and saved data stay on this computer. The app sends no analytics or usage data.</li>
    </ul>
    <h2>Saved data</h2>
    <p>Bookmarks, visit history (off by default) and chat answers (saved only with history on) stay in a private folder on this computer. API keys stay in your system's secure credential storage.</p>
    <button type="button" onClick={onOpenHistory}>History & Saved Content…</button>
  </section>;
}

export function AdvancedSettings() {
  const [location, setLocation] = useState<string | null>(null);
  const [check, setCheck] = useState<string | null>(null);
  useEffect(() => {
    void invoke<string>("app_data_location").then((path) => setLocation(typeof path === "string" ? path : null)).catch(() => {});
  }, []);
  return <section aria-label="Advanced">
    <h2>Data folder</h2>
    <p>{location ?? "Unknown"}</p>
    <p>Offline packs are in its <code>offline-library</code> folder and personal reading data in <code>reader-state</code>. Use the app's own controls to change them.</p>
    <h2>Check installed packs</h2>
    <button type="button" onClick={() => void invoke<unknown>("list_offline_packs").then((packs) => {
      const list = Array.isArray(packs) ? packs as Array<Record<string, unknown>> : [];
      const missing = list.filter((pack) => pack?.available === false).length;
      setCheck(list.length === 0 ? "No packs are installed."
        : missing === 0 ? `${list.length} pack${list.length === 1 ? "" : "s"} listed; every pack's file is present. Each article and image is verified again when it is read.`
          : `${missing} of ${list.length} packs' files are missing; restore them or remove the packs in Wikipedia & Offline Data.`);
    }).catch(() => setCheck("Installed packs could not be checked."))}>Check</button>
    {check && <p role="status">{check}</p>}
  </section>;
}

/** REM-019.4: the generated notices of everything the app is built from, bundled with the app. */
function OpenSourceLicences() {
  const [notices, setNotices] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  const toggle = () => {
    setOpen(!open);
    if (notices === null) {
      void import("../../android/app/src/main/assets/third_party_notices.txt?raw")
        .then((file) => setNotices(file.default))
        .catch(() => setNotices("The licence notices could not be read."));
    }
  };
  return <>
    <button type="button" aria-expanded={open} onClick={toggle}>Open-source licences</button>
    {open && <pre className="third-party-notices" tabIndex={0} aria-label="Open-source licences">
      {notices ?? "Reading…"}</pre>}
  </>;
}

export function AboutSettings() {
  const [version, setVersion] = useState<string | null>(null);
  useEffect(() => {
    void getVersion().then(setVersion).catch(() => {});
  }, []);
  return <section aria-label="About">
    <p>Foundation Library reader {version ? `version ${version}` : ""} — development preview.</p>
    <p>An independent app for reading Wikipedia articles; it is not made by or affiliated with the Wikimedia Foundation.
      Wikipedia is a trademark of the Wikimedia Foundation.</p>
    <p>The app's own code is open source under the Apache License 2.0. The full text is in Open-source licences below.</p>
    <p>Article text is available under the Creative Commons Attribution-ShareAlike licence (CC BY-SA 4.0)
      from its authors; each article shows the exact revision it came from. Images have their own licences, shown on their Wikimedia pages.</p>
    <p>Chat finds passages on this computer with the all-MiniLM-L6-v2 model (sentence-transformers, Apache License 2.0)
      run by llama.cpp (MIT License, copyright the ggml authors).</p>
    <p>Formulas use the STIX Two Math font (copyright the STIX Fonts Project Authors, SIL Open Font License 1.1);
      its licence text ships with the app.</p>
    <OpenSourceLicences />
  </section>;
}
