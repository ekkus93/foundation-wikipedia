import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import OfflinePacksSettings from "./OfflinePacksSettings";
import { formatBytes } from "./offlineArticle";
import {
  BUILDER_DESTINATIONS,
  jobStatus,
  officialSpace,
  parseBuilderOverview,
  parseOfficialCatalog,
  snapshotDate,
  sourceStatus,
  type BuilderDestination,
  type BuilderOverview,
  type OfficialCatalog,
} from "./packBuilderData";

function problemText(problem: unknown, fallback: string): string {
  return typeof problem === "string" ? problem : fallback;
}

/** PUI-001: the top-level Pack Builder area. */
export default function PackBuilder({ onClose }: { onClose: () => void }) {
  const [destination, setDestination] = useState<BuilderDestination>("Installed");
  const [overview, setOverview] = useState<BuilderOverview | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [reviewPath, setReviewPath] = useState<string | null>(null);

  async function load() {
    try {
      setOverview(parseBuilderOverview(await invoke("builder_overview")));
      setError(null);
    } catch (problem) {
      setError(problemText(problem, "The Pack Builder folder is unavailable."));
    }
  }

  useEffect(() => { void load(); }, []);

  async function run(work: () => Promise<string | null>) {
    setBusy(true);
    setNotice(null);
    try {
      const message = await work();
      if (message) setNotice(message);
    } catch (problem) {
      setNotice(problemText(problem, "That did not work."));
    } finally {
      setBusy(false);
      await load();
    }
  }

  return (
    <section className="pack-builder" aria-labelledby="pack-builder-title">
      <header className="pack-builder-header">
        <h1 id="pack-builder-title">Pack Builder</h1>
        <button type="button" onClick={onClose}>← Reader</button>
      </header>
      <nav className="pack-builder-tabs" role="tablist" aria-label="Pack Builder">
        {BUILDER_DESTINATIONS.map((name) => (
          <button key={name} type="button" role="tab" aria-selected={destination === name}
            onClick={() => { setDestination(name); setNotice(null); setReviewPath(null); }}>{name}</button>
        ))}
      </nav>
      {notice && <p role="status" className="pack-builder-notice">{notice}</p>}
      {error && <p role="alert">{error}</p>}
      <div role="tabpanel" aria-label={destination}>
        {destination === "Installed" && <OfflinePacksSettings reviewPath={reviewPath} />}
        {destination === "Official Packs" && <OfficialPacks />}
        {destination === "My Packs" && <MyPacks overview={overview} busy={busy} run={run}
          onInspect={(path) => { setReviewPath(path); setDestination("Installed"); }} />}
        {destination === "Create Pack" && <CreatePack overview={overview} busy={busy} run={run} />}
        {destination === "Source Data" && <SourceData overview={overview} busy={busy} run={run} />}
      </div>
    </section>
  );
}

type Run = (work: () => Promise<string | null>) => Promise<void>;
interface ViewProps { overview: BuilderOverview | null; busy: boolean; run: Run }

function StorageLine({ overview }: { overview: BuilderOverview }) {
  return (
    <p className="pack-builder-storage">
      Sources {formatBytes(overview.sourcesBytes)} · builds {formatBytes(overview.jobsBytes)}
      {overview.freeBytes !== null && <> · {formatBytes(overview.freeBytes)} free on this disk</>}
      <br /><small>Folder: {overview.location} (the <code>wiki-pack workspace</code> command reads the same folder)</small>
    </p>
  );
}

function OfficialPacks() {
  const [catalog, setCatalog] = useState<OfficialCatalog | null>(null);
  const [checked, setChecked] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [working, setWorking] = useState<string | null>(null);
  const [progress, setProgress] = useState<[number, number] | null>(null);

  async function load(refresh: boolean) {
    setStatus(null);
    if (refresh) setWorking("catalog");
    try {
      setCatalog(parseOfficialCatalog(await invoke("builder_official_catalog", { refresh })));
    } catch (problem) {
      setStatus(problemText(problem, "The official catalog is unavailable."));
    } finally {
      setChecked(true);
      setWorking(null);
    }
  }

  useEffect(() => { void load(false); }, []);

  async function install(packId: string) {
    setWorking(packId);
    setStatus(null);
    setProgress(null);
    const stop = await listen<[number, number]>("official-download-progress", (event) => setProgress(event.payload));
    try {
      const installed = await invoke<string>("builder_install_official", { packId });
      setStatus(`Installed ${installed} as a Verified publisher pack. Activate it under Installed.`);
    } catch (problem) {
      setStatus(problemText(problem, "The pack was not installed."));
    } finally {
      stop();
      setWorking(null);
      setProgress(null);
      await load(false);
    }
  }

  return (
    <div className="pack-builder-view">
      <p>Packs published by the project, listed in a catalog signed by the publisher key built into this app. A pack installs only after its signature and every byte verify.</p>
      <button type="button" disabled={working !== null} onClick={() => void load(true)}>Check for official packs</button>
      {working !== null && <p role="status">
        {working === "catalog" ? "Checking the official catalog…" : `Downloading ${working}…`}
        {progress && progress[1] > 0 && ` ${formatBytes(progress[0])} of ${formatBytes(progress[1])}`}
        {working !== "catalog" && <button type="button" onClick={() => void invoke("builder_cancel_download")}>Cancel</button>}
      </p>}
      {status && <p role="status">{status}</p>}
      {checked && catalog === null && !status && <p>No catalog has been checked yet. Checking contacts the project's release host on GitHub.</p>}
      {catalog && <>
        <p>Catalog {catalog.sequence} from {catalog.publisher}, published {snapshotDate(catalog.generated)}.</p>
        <ul className="installed-packs">
          {catalog.packs.map((pack) => {
            const space = officialSpace(pack, catalog.freeBytes);
            return (
              <li key={pack.packId}>
                <strong>{pack.title}</strong> <span>({pack.packId})</span>
                <div className="pack-trust"><strong>Verified publisher</strong><span>Signed by the project's publisher key.</span></div>
                <span>{pack.project} · Wikimedia snapshot {snapshotDate(pack.snapshot)} · {formatBytes(pack.bytes)} download</span>
                {pack.downloadedBytes > 0 && !pack.installed && <span> · {formatBytes(pack.downloadedBytes)} already downloaded</span>}
                <div>
                  {pack.installed ? <span>Installed</span> : <>
                    <button type="button" disabled={working !== null || !space.fits} onClick={() => void install(pack.packId)}>
                      {pack.downloadedBytes > 0 ? "Resume download and install" : "Download and install"}</button>
                    <small> {space.note}</small>
                  </>}
                </div>
              </li>
            );
          })}
        </ul>
      </>}
    </div>
  );
}

function MyPacks({ overview, busy, run, onInspect }: ViewProps & { onInspect: (path: string) => void }) {
  if (!overview) return <p>Loading…</p>;
  return (
    <div className="pack-builder-view">
      <p>Packs you built from your definitions. Built packs are custom: they install as <strong>Custom — integrity verified</strong>, never as official.</p>
      {overview.jobs.length === 0 ? <p>No builds yet. Build a saved definition with <code>wiki-pack job create</code> and <code>wiki-pack job run</code>; building from here comes with the Create Pack wizard.</p> : (
        <ul className="installed-packs">
          {overview.jobs.map((job) => (
            <li key={job.jobId}>
              <strong>{job.packId ?? job.jobId}</strong> <span>(build {job.jobId}{job.definitionId ? `, definition ${job.definitionId}` : ""})</span>
              <div><span>{jobStatus(job)}</span></div>
              {job.installedBytes !== null && job.hasPack && <div><small>Installs as about {formatBytes(job.installedBytes)}.</small></div>}
              {job.hasPack && <button type="button" disabled={busy} onClick={() => void run(async () => {
                onInspect(await invoke<string>("builder_job_pack", { jobId: job.jobId }));
                return null;
              })}>Inspect and install…</button>}
            </li>
          ))}
        </ul>
      )}
      <StorageLine overview={overview} />
    </div>
  );
}

function CreatePack({ overview, busy, run }: ViewProps) {
  if (!overview) return <p>Loading…</p>;
  return (
    <div className="pack-builder-view">
      <p>A pack starts from a definition: a name, a wiki edition, a pinned Wikimedia dump and the articles to include. Definitions are kept separately from the packs built from them.</p>
      <button type="button" disabled={busy} onClick={() => void run(async () => {
        const added = await invoke<string | null>("builder_add_definition");
        return added ? `Saved definition ${added}.` : null;
      })}>Add a definition file…</button>
      <h3>Saved definitions</h3>
      {overview.definitions.length === 0 ? <p>No definitions yet.</p> : (
        <ul className="installed-packs">
          {overview.definitions.map((definition) => (
            <li key={definition.file}>
              {definition.problem !== null ? <>
                <strong>{definition.file}</strong>
                <div role="note">Not a valid definition: {definition.problem}</div>
              </> : <>
                <strong>{definition.name}</strong> <span>({definition.definitionId})</span>
                <div><span>{definition.project} · dump {definition.generation} · {definition.titles} articles</span></div>
                <div><span>{definition.sourceImported ? "Source imported." : "Source not imported yet: import it under Source Data."}</span></div>
              </>}
            </li>
          ))}
        </ul>
      )}
      <p><small>The guided wizard (topics, review and estimate) is the next part of the Pack Builder.</small></p>
    </div>
  );
}

function SourceData({ overview, busy, run }: ViewProps) {
  const [imported, setImported] = useState<number | null>(null);
  if (!overview) return <p>Loading…</p>;
  const waiting = overview.definitions.filter((definition) => definition.problem === null && !definition.sourceImported);
  return (
    <div className="pack-builder-view">
      <p>Wikimedia public dump files imported for building packs. Each is checked against the SHA-256 its definition pins before it can be used.</p>
      {overview.sources.length === 0 ? <p>No sources imported.</p> : (
        <ul className="installed-packs">
          {overview.sources.map((source) => (
            <li key={source.id}>
              <strong>{source.project} · {source.generation}</strong>
              <div><span>{source.member} · {formatBytes(source.bytes)}</span></div>
              <div><span>{sourceStatus(source)}</span></div>
              <button type="button" disabled={busy} onClick={() => void run(async () => (
                await invoke<boolean>("builder_verify_source", { id: source.id })
                  ? `${source.id} matches its SHA-256.`
                  : `${source.id} is missing or does not match its SHA-256. Import it again.`
              ))}>Verify</button>
            </li>
          ))}
        </ul>
      )}
      {waiting.length > 0 && <>
        <h3>Waiting for a source</h3>
        <ul className="installed-packs">
          {waiting.map((definition) => (
            <li key={definition.file}>
              <strong>{definition.name}</strong> needs <code>{definition.member}</code> ({definition.project}, dump {definition.generation}).
              <div><button type="button" disabled={busy} onClick={() => void run(async () => {
                setImported(0);
                const stop = await listen<number>("builder-import-progress", (event) => setImported(event.payload));
                try {
                  const id = await invoke<string | null>("builder_import_source", { definitionId: definition.definitionId });
                  return id ? `Imported ${id}; its SHA-256 matched.` : null;
                } finally {
                  stop();
                  setImported(null);
                }
              })}>Import the downloaded file…</button></div>
            </li>
          ))}
        </ul>
      </>}
      {imported !== null && <p role="status">Copying and checking… {formatBytes(imported)}</p>}
      <p><small>Download dump files from dumps.wikimedia.org (or a mirror) with your browser or <code>wiki-pack fetch-public-member</code>; nothing here downloads them.</small></p>
      <StorageLine overview={overview} />
    </div>
  );
}
