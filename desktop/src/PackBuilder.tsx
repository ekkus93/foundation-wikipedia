import { useContext, useEffect, useState } from "react";
import { WorkOfflineContext, workOfflineHint } from "./readerOfflineMode";
import { invokeChanging } from "./libraryChanges";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import OfflinePacksSettings from "./OfflinePacksSettings";
import TabList, { panelId, tabId } from "./TabList";
import { formatBytes } from "./offlineArticle";
import { ErrorMessage } from "./ErrorMessage";
import {
  BUILDER_DESTINATIONS,
  estimateSummary,
  jobActions,
  jobStatus,
  officialSpace,
  parseBuildEstimate,
  parseBuilderOverview,
  parseJobLog,
  parseJobProgress,
  parseOfficialCatalog,
  officialInstallText,
  comparisonSummary,
  parsePackComparison,
  rebaseInputProblem,
  rebaseText,
  type PackComparison,
  progressPercent,
  reportLines,
  snapshotDate,
  sourceStatus,
  type BuildEstimate,
  type BuilderDestination,
  type BuilderJob,
  type BuilderOverview,
  type JobLogLine,
  type JobProgress,
  type OfficialCatalog,
  type OfficialPack,
} from "./packBuilderData";
import {
  MAX_DEPTH,
  MAX_PAGE_LIMIT,
  TABLE_NAMES,
  PAGELINKS,
  TEMPLATELINKS,
  MAX_RELATED_LINKS,
  relatedProblems,
  type DraftRelated,
  categoryRoot,
  definitionFromDraft,
  draftFromDefinition,
  draftProblems,
  groupedWarnings,
  largestCategories,
  leaveOutCategory,
  newDraftFrom,
  overLimit,
  parseCuratedTiles,
  parseDefinitionPreview,
  parsePageIds,
  possibleLeaks,
  PACK_POLICY,
  recursionWarnings,
  type CuratedTile,
  type DefinitionDraft,
  type DefinitionPreview,
  type DraftCategories,
} from "./packDefinitionDraft";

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
  const [reviewPaths, setReviewPaths] = useState<string[] | null>(null);
  const [focus, setFocus] = useState<Focus | null>(null);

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
      <TabList id="builder" label="Pack Builder" names={BUILDER_DESTINATIONS} selected={destination}
        onSelect={(name) => { setDestination(name); setNotice(null); setReviewPaths(null); }} />
      {notice && <p role="status" className="pack-builder-notice">{notice}</p>}
      {error && <p role="alert"><ErrorMessage message={error} /></p>}
      <div role="tabpanel" id={panelId("builder")} aria-labelledby={tabId("builder", destination)}>
        {destination === "Installed" && <OfflinePacksSettings reviewPaths={reviewPaths} />}
        {destination === "Official Packs" && <OfficialPacks />}
        {destination === "My Packs" && <MyPacks overview={overview} busy={busy} run={run} onReload={load}
          onInspect={(paths) => { setReviewPaths(paths); setDestination("Installed"); }}
          onOpenDefinition={(definitionId, action) => { setFocus({ definitionId, action }); setDestination("Create Pack"); }} />}
        {destination === "Create Pack" && <CreatePack overview={overview} busy={busy} run={run}
          focus={focus} onFocusUsed={() => setFocus(null)} onStarted={() => setDestination("My Packs")} />}
        {destination === "Source Data" && <SourceData overview={overview} busy={busy} run={run} />}
      </div>
    </section>
  );
}

type Run = (work: () => Promise<string | null>) => Promise<void>;
/** PUI-004: a definition to open in Create Pack, for editing or building again. */
interface Focus { definitionId: string; action: "edit" | "build" }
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
  const offline = useContext(WorkOfflineContext);
  const [catalog, setCatalog] = useState<OfficialCatalog | null>(null);
  const [checked, setChecked] = useState(false);
  const [status, setStatus] = useState<string | null>(null);
  const [working, setWorking] = useState<string | null>(null);
  const [progress, setProgress] = useState<[number, number] | null>(null);

  async function load(refresh: boolean) {
    setStatus(null);
    // Reading the stored catalog is local; checking for a new one is not.
    if (refresh && offline) {
      setStatus(workOfflineHint("check for official packs"));
      return;
    }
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

  async function install(pack: OfficialPack) {
    if (offline) {
      setStatus(workOfflineHint("download official packs"));
      return;
    }
    setWorking(pack.packId);
    setStatus(null);
    setProgress(null);
    const stop = await listen<[number, number]>("official-download-progress", (event) => setProgress(event.payload));
    try {
      // With any image volumes it needs; an update replaces the installed
      // version once the new one is in place.
      await invokeChanging<string>("builder_install_official", { packId: pack.packId });
      setStatus(officialInstallText(pack));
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
      <button type="button" disabled={working !== null || offline} onClick={() => void load(true)}>Check for official packs</button>
      {offline && <p className="builder-offline-note">{workOfflineHint("check for or download official packs")}</p>}
      {working !== null && <p role="status">
        {working === "catalog" ? "Checking the official catalog…" : `Downloading ${working}…`}
        {progress && progress[1] > 0 && ` ${formatBytes(progress[0])} of ${formatBytes(progress[1])}`}
        {working !== "catalog" && <button type="button" onClick={() => void invoke("builder_cancel_download")}>Cancel</button>}
      </p>}
      {status && <p role="status"><ErrorMessage message={status} /></p>}
      {checked && catalog === null && !status && <p>No catalog has been checked yet. Checking contacts the project's release host on GitHub.</p>}
      {catalog && <>
        <p>Catalog {catalog.sequence} from {catalog.publisher}, published {snapshotDate(catalog.generated)}.</p>
        <ul className="installed-packs">
          {catalog.packs.filter((pack) => pack.kind === "articles").map((pack) => {
            const space = officialSpace(pack, catalog.freeBytes);
            return (
              <li key={pack.packId}>
                <strong>{pack.title}</strong> <span>({pack.packId})</span>
                <div className="pack-trust"><strong>Verified publisher</strong><span>Signed by the project's publisher key.</span></div>
                <span>{pack.project} · Wikimedia snapshot {snapshotDate(pack.snapshot)} · version {pack.version} · {formatBytes(pack.installed ? pack.bytes : pack.downloadBytes)} download</span>
                {!pack.installed && pack.downloadBytes > pack.bytes && <span> (with the images it uses)</span>}
                {pack.downloadedBytes > 0 && !pack.installed && <span> · {formatBytes(pack.downloadedBytes)} already downloaded</span>}
                {pack.updatesVersion !== null && !pack.installed && <p>Update for your installed version {pack.updatesVersion}. The new version replaces it once it is installed and verified.</p>}
                <div>
                  {pack.installed ? <span>Installed</span> : <>
                    <button type="button" disabled={working !== null || !space.fits || offline} onClick={() => void install(pack)}>
                      {pack.downloadedBytes > 0 ? "Resume download and install" : pack.updatesVersion !== null ? "Update" : "Download and install"}</button>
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

function MyPacks({ overview, busy, run, onReload, onInspect, onOpenDefinition }: ViewProps & {
  onReload: () => Promise<void>;
  onInspect: (paths: string[]) => void;
  onOpenDefinition: (definitionId: string, action: Focus["action"]) => void;
}) {
  const [live, setLive] = useState<Record<string, JobProgress>>({});
  const [log, setLog] = useState<{ jobId: string; lines: JobLogLine[] } | null>(null);

  // Progress from builds this app runs; they carry on while other views
  // are open, and their durable state is read again when they finish.
  useEffect(() => {
    let alive = true;
    const stops: (() => void)[] = [];
    const keep = (stop: () => void) => { if (alive) stops.push(stop); else stop(); };
    void listen("builder-job-progress", (event) => {
      try {
        const progress = parseJobProgress(event.payload);
        setLive((shown) => ({ ...shown, [progress.jobId]: progress }));
      } catch { /* a malformed event is ignored; the job file is read below */ }
    }).then(keep);
    void listen<{ jobId?: unknown }>("builder-job-finished", (event) => {
      const id = typeof event.payload?.jobId === "string" ? event.payload.jobId : null;
      if (id) setLive((shown) => { const { [id]: _, ...rest } = shown; return rest; });
      void onReload();
    }).then(keep);
    return () => { alive = false; stops.forEach((stop) => stop()); };
  }, []);

  // A build run by another process (the CLI) is followed by reading its job file.
  const running = overview?.jobs.some((job) => job.state === "running" && !job.interrupted) ?? false;
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => void onReload(), 5000);
    return () => clearInterval(timer);
  }, [running]);

  if (!overview) return <p>Loading…</p>;
  return (
    <div className="pack-builder-view">
      <p>Packs you built from your definitions. Built packs are custom: they install as <strong>Custom — integrity verified</strong>, never as official. A build keeps going while you use the rest of the app, and a stopped build resumes with the images it already downloaded.</p>
      {overview.jobs.length === 0 ? <p>No builds yet. Start one from a saved definition under Create Pack (Estimate and build).</p> : (
        <ul className="installed-packs">
          {overview.jobs.map((job) => (
            <JobCard key={job.jobId} job={job} live={live[job.jobId] ?? null} busy={busy} run={run}
              log={log?.jobId === job.jobId ? log.lines : null}
              onLog={(lines) => setLog(lines === null ? null : { jobId: job.jobId, lines })}
              onInspect={onInspect} onOpenDefinition={onOpenDefinition} />
          ))}
        </ul>
      )}
      <StorageLine overview={overview} />
    </div>
  );
}

function JobCard({ job, live, busy, run, log, onLog, onInspect, onOpenDefinition }: {
  job: BuilderJob;
  live: JobProgress | null;
  busy: boolean;
  run: Run;
  log: JobLogLine[] | null;
  onLog: (lines: JobLogLine[] | null) => void;
  onInspect: (paths: string[]) => void;
  onOpenDefinition: (definitionId: string, action: Focus["action"]) => void;
}) {
  const offline = useContext(WorkOfflineContext);
  const actions = jobActions(job);
  const [comparison, setComparison] = useState<PackComparison | "none" | null>(null);
  const [rebasing, setRebasing] = useState(false);
  const building = job.state === "running" && !job.interrupted;
  const stage = live?.stage ?? job.stage ?? "starting";
  const done = live && live.total > 0 ? live.done : job.articlesDone;
  const total = live && live.total > 0 ? live.total : job.articlesTotal;
  const downloaded = live ? live.downloadedBytes : job.downloadedBytes;
  const percent = progressPercent(done, total);
  const name = job.packId ?? job.jobId;
  return (
    <li className="builder-job">
      <strong>{name}</strong> <span>(build {job.jobId}{job.definitionId ? `, definition ${job.definitionId}` : ""})</span>
      {building ? (
        <div className="builder-progress">
          <progress max={100} value={percent ?? undefined} aria-label={`Building ${name}`}
            aria-valuetext={percent === null ? stage : `${percent}%, ${done} of ${total} articles`} />
          <p aria-live="polite">
            <strong>{percent === null ? "Working" : `${percent}%`}</strong> · {stage}
            {downloaded > 0 && <> · {formatBytes(downloaded)} downloaded</>}
          </p>
        </div>
      ) : <div><span>{jobStatus(job)}</span></div>}
      {job.report && actions.finished && (
        <ul className="builder-report" aria-label="Measured">
          {reportLines(job.report).map((line) => <li key={line}>{line}</li>)}
        </ul>
      )}
      {job.report && job.report.notices.length > 0 && (
        <details><summary>{job.report.notices.length} notes from the build</summary>
          <ul>{job.report.notices.slice(0, 50).map((notice) => <li key={notice}>{notice}</li>)}</ul>
        </details>
      )}
      <div>
        {actions.cancel && <button type="button" onClick={() => void run(async () => {
          await invoke("builder_cancel_job", { jobId: job.jobId });
          return "Cancel requested: the build stops after its current step and keeps what it downloaded.";
        })}>Cancel build</button>}
        {(actions.runAgain || actions.resume) && <button type="button" disabled={busy || offline} title={offline ? workOfflineHint("build") : undefined} onClick={() => void run(async () => {
          if (offline) return workOfflineHint("build");
          await invoke("builder_run_job", { jobId: job.jobId, takeover: actions.resume });
          return `Building ${name} again; images already downloaded and verified are reused.`;
        })}>{actions.resume ? "Resume build" : job.state === "queued" ? "Start build" : "Run again"}</button>}
        {actions.finished && <>
          <button type="button" disabled={busy} onClick={() => void run(async () => {
            onInspect(await invoke<string[]>("builder_job_packs", { jobId: job.jobId }));
            return null;
          })}>Inspect and install…</button>
          <button type="button" disabled={busy} onClick={() => void run(async () => {
            const saved = await invoke<string | null>("builder_export_job", { jobId: job.jobId });
            return saved
              ? `Exported and verified the packs into ${saved}. Install them with Import a folder of packs, here or in the Android app.`
              : null;
          })}>Export packs to a folder…</button>
        </>}
        {job.definitionId && !building && <>
          <button type="button" disabled={busy} onClick={() => onOpenDefinition(job.definitionId!, "edit")}>Edit definition</button>
          {actions.finished && <button type="button" disabled={busy} onClick={() => onOpenDefinition(job.definitionId!, "build")}>Build again…</button>}
          {actions.finished && <button type="button" disabled={busy} aria-expanded={rebasing} onClick={() => setRebasing(!rebasing)}>Rebuild from a newer dump…</button>}
          {actions.finished && <button type="button" disabled={busy} onClick={() => void run(async () => {
            const found = parsePackComparison(await invoke("builder_compare_previous", { jobId: job.jobId }));
            setComparison(found ?? "none");
            return null;
          })}>Compare with the earlier build</button>}
        </>}
        {job.problem === null && <button type="button" aria-expanded={log !== null} onClick={() => {
          if (log !== null) { onLog(null); return; }
          void run(async () => { onLog(parseJobLog(await invoke("builder_job_log", { jobId: job.jobId }))); return null; });
        }}>{log === null ? "Diagnostics" : "Hide diagnostics"}</button>}
      </div>
      {rebasing && job.definitionId && <RebuildForm definitionId={job.definitionId} busy={busy} run={run} onDone={() => setRebasing(false)} />}
      {comparison === "none" && <p role="status">No earlier build of this definition from an older dump to compare with.</p>}
      {comparison !== null && comparison !== "none" && <ComparisonView comparison={comparison} />}
      {log !== null && (
        <ol className="builder-log" aria-label={`Build log for ${name}`}>
          {log.map((line, index) => (
            <li key={index}><time>{new Date(line.time * 1000).toISOString().replace("T", " ").slice(0, 19)}</time> {line.event}{line.detail && `: ${line.detail}`}</li>
          ))}
        </ol>
      )}
    </li>
  );
}

function CreatePack({ overview, busy, run, focus, onFocusUsed, onStarted }: ViewProps & {
  focus: Focus | null;
  onFocusUsed: () => void;
  onStarted: () => void;
}) {
  const offline = useContext(WorkOfflineContext);
  const [tiles, setTiles] = useState<CuratedTile[]>([]);
  const [draft, setDraft] = useState<DefinitionDraft | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [preview, setPreview] = useState<{ id: string; result: DefinitionPreview | null; reading: string | null } | null>(null);
  const [copied, setCopied] = useState<number | null>(null);
  const [estimate, setEstimate] = useState<{ id: string; result: BuildEstimate | null; reading: string | null } | null>(null);

  useEffect(() => {
    void invoke("builder_curated_tiles").then((value) => setTiles(parseCuratedTiles(value))).catch(() => setTiles([]));
  }, []);

  // PUI-004: My Packs can open a definition here to edit or build again.
  useEffect(() => {
    if (!focus || !overview) return;
    onFocusUsed();
    const found = overview.definitions.find((d) => d.definitionId === focus.definitionId && d.problem === null);
    if (!found) return;
    if (focus.action === "edit") {
      setEditing(found.definitionId);
      setDraft(draftFromDefinition(found.saved));
    } else {
      void run(async () => { await showEstimate(focus.definitionId); return null; });
    }
  }, [focus, overview]);

  if (!overview) return <p>Loading…</p>;
  if (draft) {
    return (
      <DefinitionWizard
        draft={draft}
        editing={editing}
        busy={busy}
        taken={overview.definitions.flatMap((d) => (d.definitionId && d.definitionId !== editing ? [d.definitionId] : []))}
        onChange={setDraft}
        onCancel={() => { setDraft(null); setEditing(null); }}
        onSave={() => void run(async () => {
          const id = await invoke<string>("builder_save_definition", { definition: definitionFromDraft(draft) });
          setDraft(null);
          setEditing(null);
          // A preview belongs to the rules it was made from.
          setPreview((shown) => (shown?.id === id ? null : shown));
          setEstimate((shown) => (shown?.id === id ? null : shown));
          return `Saved definition ${id}.`;
        })}
      />
    );
  }

  async function showPreview(id: string) {
    setPreview({ id, result: null, reading: "starting" });
    const stop = await listen<string>("builder-preview-progress", (event) => setPreview({ id, result: null, reading: event.payload }));
    try {
      const result = parseDefinitionPreview(await invoke("builder_preview_definition", { definitionId: id }));
      setPreview({ id, result, reading: null });
    } catch (problem) {
      setPreview(null);
      throw problem;
    } finally {
      stop();
    }
  }

  async function showEstimate(id: string) {
    setEstimate({ id, result: null, reading: "counting" });
    const stop = await listen<string>("builder-preview-progress", (event) => setEstimate({ id, result: null, reading: event.payload }));
    try {
      setEstimate({ id, result: parseBuildEstimate(await invoke("builder_estimate", { definitionId: id })), reading: null });
    } catch (problem) {
      setEstimate(null);
      throw problem;
    } finally {
      stop();
    }
  }

  return (
    <div className="pack-builder-view">
      <p>A pack starts from a definition: a name, a wiki edition, a pinned Wikimedia dump and the articles to include — chosen by category, by title, or both. Definitions are kept separately from the packs built from them.</p>
      <h3>Start from a topic</h3>
      <ul className="builder-tiles">
        {tiles.map((tile) => (
          <li key={tile.topicId}>
            <button type="button" className="builder-tile" disabled={busy}
              onClick={() => { setEditing(null); setDraft(tile.draft); }}>
              <strong>{tile.label}</strong>
              <span>Simple English · {tile.articles} articles</span>
              <small>{tile.draft.categories ? summariseRoots(tile.draft.categories.roots) : ""}</small>
            </button>
          </li>
        ))}
      </ul>
      {tiles.length > 0 && (
        <button type="button" disabled={busy} onClick={() => {
          setEditing(null);
          setDraft(newDraftFrom(tiles[0].draft, "my-pack", "My pack"));
        }}>Start a blank definition</button>
      )}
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
                <div><span>{definition.project} · dump {definition.generation} · {definitionContent(definition)}</span></div>
                <div><span>{definition.sourceImported ? "Source imported." : "Source not imported yet: import it under Source Data."}</span></div>
                {definition.categoryRoots !== null && <div><span>{definition.tablesImported ? "Category tables imported." : "Category tables not imported yet."}</span></div>}
                <button type="button" disabled={busy} onClick={() => {
                  setEditing(definition.definitionId);
                  setDraft(draftFromDefinition(definition.saved));
                }}>Edit</button>
                {definition.categoryRoots !== null && !definition.tablesImported && (
                  <button type="button" disabled={busy} onClick={() => void run(async () => {
                    setCopied(0);
                    const stop = await listen<number>("builder-import-progress", (event) => setCopied(event.payload));
                    try {
                      const bytes = await invoke<number | null>("builder_import_tables", { definitionId: definition.definitionId });
                      return bytes === null ? null : `Imported the category tables (${formatBytes(bytes)}); every SHA-256 matched.`;
                    } finally {
                      stop();
                      setCopied(null);
                    }
                  })}>Import category tables…</button>
                )}
                {definition.categoryRoots !== null && definition.tablesImported && definition.definitionId && (
                  <button type="button" disabled={busy || preview?.reading != null}
                    onClick={() => void run(async () => { await showPreview(definition.definitionId!); return null; })}>
                    Preview selection
                  </button>
                )}
                {definition.sourceImported && (definition.categoryRoots === null || definition.tablesImported) && definition.definitionId && (
                  <button type="button" disabled={busy || estimate?.reading != null}
                    onClick={() => void run(async () => { await showEstimate(definition.definitionId!); return null; })}>
                    Estimate and build…
                  </button>
                )}
                {estimate?.id === definition.definitionId && (
                  <EstimatePanel estimate={estimate.result} reading={estimate.reading} busy={busy}
                    onBuild={() => void run(async () => {
                      if (offline) return workOfflineHint("build");
                      const jobId = await invoke<string>("builder_start_build", { definitionId: definition.definitionId });
                      setEstimate(null);
                      onStarted();
                      return `Started build ${jobId}. It keeps going while you use the rest of the app; follow it here.`;
                    })} />
                )}
                {preview?.id === definition.definitionId && (
                  <SelectionPreview preview={preview.result} reading={preview.reading} busy={busy}
                    onLeaveOut={(name) => void run(async () => {
                      const changed = leaveOutCategory(draftFromDefinition(definition.saved), name);
                      await invoke<string>("builder_save_definition", { definition: definitionFromDraft(changed) });
                      await showPreview(definition.definitionId!);
                      return `Left out ${name.replace(/^Category:/, "")}; the preview below is updated.`;
                    })} />
                )}
              </>}
            </li>
          ))}
        </ul>
      )}
      {copied !== null && <p role="status">Copying and checking… {formatBytes(copied)}</p>}
      <p><small>Category tables are five files from the same dump: <code>page</code>, <code>linktarget</code>, <code>categorylinks</code>, <code>redirect</code> and <code>page_props</code> (<code>.sql.gz</code>). Download them from dumps.wikimedia.org into one folder; nothing here downloads them.</small></p>
    </div>
  );
}

function EstimatePanel({ estimate, reading, busy, onBuild }: {
  estimate: BuildEstimate | null;
  reading: string | null;
  busy: boolean;
  onBuild: () => void;
}) {
  const offline = useContext(WorkOfflineContext);
  if (!estimate) return <p role="status">Counting the articles… {reading ?? ""}</p>;
  const summary = estimateSummary(estimate);
  return (
    <div className="builder-preview" role="region" aria-label="Estimate">
      <h4>Estimate</h4>
      <ul>{summary.lines.map((line) => <li key={line}>{line}</li>)}</ul>
      <p className={summary.fits ? undefined : "builder-problems"} role={summary.fits ? undefined : "alert"}>{summary.space}</p>
      <p>Building downloads each article's rendering and every image it shows from Wikipedia and Wikimedia Commons, then writes and verifies the pack. You can cancel at any time; a stopped build resumes with what it already downloaded.</p>
      <button type="button" disabled={busy || !summary.fits || offline} onClick={onBuild}>Build this pack</button>
      {offline && <p className="builder-offline-note">{workOfflineHint("build: building downloads from Wikipedia")}</p>}
    </div>
  );
}

function summariseRoots(roots: string[]): string {
  const names = roots.map((root) => root.replace(/^Category:/, ""));
  return names.length <= 3 ? names.join(", ") : `${names.slice(0, 3).join(", ")} and ${names.length - 3} more`;
}

function definitionContent(definition: BuilderOverview["definitions"][number]): string {
  const parts: string[] = [];
  if (definition.categoryRoots !== null) parts.push(`${definition.categoryRoots} ${definition.categoryRoots === 1 ? "category" : "categories"}`);
  if (definition.titles > 0 || definition.categoryRoots === null) parts.push(`${definition.titles} named articles`);
  return parts.join(" + ");
}

function SelectionPreview({ preview, reading, busy, onLeaveOut }: {
  preview: DefinitionPreview | null;
  reading: string | null;
  busy: boolean;
  onLeaveOut: (category: string) => void;
}) {
  if (!preview) return <p role="status">Reading the category tables… {reading ?? ""}</p>;
  const categories = largestCategories(preview);
  const leaks = possibleLeaks(preview);
  const leftOut = preview.categories.filter((c) => c.leftOut);
  return (
    <div className="builder-preview" role="region" aria-label="Review before building">
      <h4>Review before building</h4>
      {overLimit(preview) && <p role="alert" className="builder-problems">{overLimit(preview)}</p>}
      <p><strong>{preview.pages} articles</strong>: {preview.categoryPages} from {preview.categories.length} categories
        {preview.related.length > 0 && <> + {preview.related.length} related</>}
        {preview.namedAdditions.length > 0 && <> + {preview.namedAdditions.length} named</>}
        {preview.leftOutByTitle.length > 0 && <> ({preview.leftOutByTitle.length} left out by title)</>}
        {preview.redirectsResolved > 0 && <> · {preview.redirectsResolved} redirects resolved</>}
        {preview.disambiguations.length > 0 && <> · {preview.disambiguations.length} disambiguation {preview.disambiguations.length === 1 ? "page" : "pages"}</>}.
        Nothing has been downloaded.</p>
      <h4>Possible topic leaks</h4>
      {leaks.length === 0 ? <p>No category looks off the topic.</p> : <>
        <p>These categories may be about people, media or places connected with the topic, or sit far below it. Leaving one out also leaves out its subcategories; articles another category lists stay.</p>
        <ul className="builder-leaks">
          {leaks.slice(0, 20).map((category) => (
            <li key={category.name}>
              <span><strong>{category.name.replace(/^Category:/, "")}</strong> — {category.articles} articles, level {category.depth}: {category.possibleLeak}</span>
              <button type="button" disabled={busy} onClick={() => onLeaveOut(category.name)}>Leave out</button>
            </li>
          ))}
        </ul>
        {leaks.length > 20 && <p><small>and {leaks.length - 20} more; see all categories below.</small></p>}
      </>}
      {leftOut.length > 0 && <p>Left out: {leftOut.map((c) => c.name.replace(/^Category:/, "")).join(", ")}. Include them again with Edit.</p>}
      {preview.warnings.length > 0 && <>
        <h4>Warnings</h4>
        <ul>{groupedWarnings(preview.warnings).map((warning) => <li key={warning}>{warning}</li>)}</ul>
      </>}
      {preview.related.length > 0 && <>
        <h4>Related articles added</h4>
        <p><small>Linked from several of the topic's articles; most linked first. Check that each belongs in the pack.</small></p>
        <ul className="builder-related-list" aria-label="Related articles added">
          {preview.related.map((page) => (
            <li key={page.title}>{page.title} — linked from {page.links} topic {page.links === 1 ? "article" : "articles"}, {page.wikiLinks} wiki-wide</li>
          ))}
        </ul>
      </>}
      <h4>Images, audio and video, search</h4>
      <ul>{PACK_POLICY.map((line) => <li key={line}>{line}</li>)}</ul>
      <h4>Categories, largest first</h4>
      <ul>
        {categories.slice(0, 30).map((category) => (
          <li key={category.name}>
            {category.name.replace(/^Category:/, "")} — {category.hidden ? "hidden maintenance category, skipped"
              : category.leftOut ? "left out"
              : `${category.articles} articles, ${category.subcategories} subcategories`} (level {category.depth})
          </li>
        ))}
      </ul>
      {categories.length > 30 && <p><small>and {categories.length - 30} more categories.</small></p>}
      <details>
        <summary>All {preview.titles.length + preview.namedAdditions.length} articles</summary>
        <p className="builder-titles">{[...preview.titles, ...preview.namedAdditions].join(" · ")}</p>
      </details>
    </div>
  );
}

const WIZARD_STEPS = ["Basics", "Content", "Advanced"] as const;

function DefinitionWizard({ draft, editing, busy, taken, onChange, onCancel, onSave }: {
  draft: DefinitionDraft;
  editing: string | null;
  busy: boolean;
  taken: string[];
  onChange: (draft: DefinitionDraft) => void;
  onCancel: () => void;
  onSave: () => void;
}) {
  const [step, setStep] = useState<(typeof WIZARD_STEPS)[number]>("Basics");
  const [newRoot, setNewRoot] = useState("");
  const problems = draftProblems(draft);
  if (taken.includes(draft.definitionId.trim())) problems.unshift("Definition ID: another saved definition already uses it; choose another, or edit that one.");
  const warnings = recursionWarnings(draft);
  const topic = draft.categories;
  const set = (change: Partial<DefinitionDraft>) => onChange({ ...draft, ...change });
  const setTopic = (change: Partial<DraftCategories>) => topic && onChange({ ...draft, categories: { ...topic, ...change } });
  const lines = (value: string) => value.split("\n");

  return (
    <div className="pack-builder-view builder-wizard">
      <h3>{editing ? `Edit ${editing}` : "New pack definition"}</h3>
      <TabList id="wizard" label="Definition steps" names={WIZARD_STEPS} selected={step} onSelect={setStep} />
      {step === "Basics" && (
        <div role="tabpanel" id={panelId("wizard")} aria-labelledby={tabId("wizard", "Basics")} className="builder-form">
          <label>Name<input value={draft.name} onChange={(e) => set({ name: e.target.value })} /></label>
          <label>Definition ID<input value={draft.definitionId} readOnly={editing !== null}
            onChange={(e) => set({ definitionId: e.target.value, packId: draft.packId === draft.definitionId ? e.target.value : draft.packId })} /></label>
          <label>Pack ID<input value={draft.packId} onChange={(e) => set({ packId: e.target.value })} /></label>
          <p><small>{draft.project} · dump {draft.source.generation}. The wiki and dump are under Advanced.</small></p>
        </div>
      )}
      {step === "Content" && (
        <div role="tabpanel" id={panelId("wizard")} aria-labelledby={tabId("wizard", "Content")} className="builder-form">
          <fieldset>
            <legend>Categories</legend>
            {topic === null ? (
              <p>This definition names its articles only. <small>Choosing by category needs the dump's category tables (Advanced).</small></p>
            ) : <>
              <ul className="builder-roots">
                {topic.roots.map((root) => (
                  <li key={root}>{root.replace(/^Category:/, "")}
                    <button type="button" aria-label={`Remove ${root}`} onClick={() => setTopic({ roots: topic.roots.filter((r) => r !== root) })}>Remove</button>
                  </li>
                ))}
              </ul>
              <form onSubmit={(e) => {
                e.preventDefault();
                const root = categoryRoot(newRoot);
                if (root && !topic.roots.includes(root)) setTopic({ roots: [...topic.roots, root] });
                setNewRoot("");
              }}>
                <label>Add a category<input value={newRoot} placeholder="e.g. Optics" onChange={(e) => setNewRoot(e.target.value)} /></label>
                <button type="submit" disabled={categoryRoot(newRoot) === ""}>Add</button>
              </form>
              {topic.excludeCategories.length > 0 && <>
                <p>Left out (with their subcategories):</p>
                <ul className="builder-roots" aria-label="Categories left out">
                  {topic.excludeCategories.map((name) => (
                    <li key={name}>{name.replace(/^Category:/, "")}
                      <button type="button" aria-label={`Include ${name} again`}
                        onClick={() => setTopic({ excludeCategories: topic.excludeCategories.filter((n) => n !== name) })}>Include again</button>
                    </li>
                  ))}
                </ul>
              </>}
              <label>Subcategory levels to follow
                <input type="number" min={0} max={MAX_DEPTH} value={topic.depth}
                  onChange={(e) => setTopic({ depth: Number(e.target.value) })} /></label>
              <label>Most articles
                <input type="number" min={1} max={MAX_PAGE_LIMIT} value={topic.pageLimit}
                  onChange={(e) => setTopic({ pageLimit: Number(e.target.value) })} /></label>
              <RelatedField topic={topic} onChange={(related) => setTopic({ related })} onPin={(table, digest) => setTopic({ tables: { ...topic.tables, [table]: digest } })} />
            </>}
          </fieldset>
          {warnings.length > 0 && <ul className="builder-warnings" aria-label="Recursion warnings">{warnings.map((w) => <li key={w}>{w}</li>)}</ul>}
          <label>Articles to add (one title per line)
            <textarea rows={4} value={draft.include.join("\n")} onChange={(e) => set({ include: lines(e.target.value) })} /></label>
          <label>Articles to leave out (one title per line)
            <textarea rows={3} value={draft.exclude.join("\n")} onChange={(e) => set({ exclude: lines(e.target.value) })} /></label>
          {topic !== null && <PageIdField label="Page IDs to add" ids={topic.includePageIds} onChange={(ids) => setTopic({ includePageIds: ids })} />}
          {topic !== null && <PageIdField label="Page IDs to leave out" ids={topic.excludePageIds} onChange={(ids) => setTopic({ excludePageIds: ids })} />}
        </div>
      )}
      {step === "Advanced" && (
        <div role="tabpanel" id={panelId("wizard")} aria-labelledby={tabId("wizard", "Advanced")} className="builder-form">
          <label>Wiki<input value={draft.project} onChange={(e) => set({ project: e.target.value })} /></label>
          <label>Language<input value={draft.language} onChange={(e) => set({ language: e.target.value })} /></label>
          <label>Dump date<input value={draft.source.generation} onChange={(e) => set({ source: { ...draft.source, generation: e.target.value } })} /></label>
          <label>Dump file<input value={draft.source.member} onChange={(e) => set({ source: { ...draft.source, member: e.target.value } })} /></label>
          <label>Dump file SHA-256<input value={draft.source.memberSha256} onChange={(e) => set({ source: { ...draft.source, memberSha256: e.target.value } })} /></label>
          <label>SHA256SUMS SHA-256<input value={draft.source.inventorySha256} onChange={(e) => set({ source: { ...draft.source, inventorySha256: e.target.value } })} /></label>
          <label><input type="checkbox" checked={topic !== null}
            onChange={(e) => set({ categories: e.target.checked ? { roots: [], depth: 0, pageLimit: MAX_PAGE_LIMIT, includePageIds: [], excludePageIds: [], excludeCategories: [], tables: {}, related: null } : null })} />
            Choose articles by category</label>
          {topic !== null && TABLE_NAMES.map((name) => (
            <label key={name}>{name}.sql.gz SHA-256
              <input value={topic.tables[name] ?? ""} onChange={(e) => setTopic({ tables: { ...topic.tables, [name]: e.target.value.trim() } })} /></label>
          ))}
        </div>
      )}
      {problems.length > 0 && <ul className="builder-problems" aria-label="Before saving">{problems.map((p) => <li key={p}>{p}</li>)}</ul>}
      <div>
        <button type="button" disabled={busy || problems.length > 0} onClick={onSave}>Save definition</button>
        <button type="button" disabled={busy} onClick={onCancel}>Cancel</button>
      </div>
      <p><small>After saving, import the category tables and preview the selection to see its size and warnings before anything is downloaded.</small></p>
    </div>
  );
}

/** PACK-002: add the articles most linked from the topic's own. Off by default. */
function RelatedField({ topic, onChange, onPin }: {
  topic: DraftCategories;
  onChange: (related: DraftRelated | null) => void;
  onPin: (table: string, digest: string) => void;
}) {
  const rule = topic.related;
  const number = (value: string) => (value.trim() === "" ? Number.NaN : Number(value));
  const problems = relatedProblems(topic);
  return (
    <fieldset className="builder-related">
      <legend>Related articles</legend>
      <label><input type="checkbox" checked={rule !== null}
        onChange={(e) => onChange(e.target.checked ? { minLinks: 3, maxPages: 50, maxWikiLinks: null } : null)} />
        Add related articles</label>
      {rule === null ? (
        <p><small>Off: only the chosen categories and named articles are packed.</small></p>
      ) : <>
        <p><small>Also adds articles that many of the topic's articles link to, most linked first. Needs the dump's <code>pagelinks</code> table.</small></p>
        <label>Minimum topic articles linking to it
          <input type="number" min={1} max={MAX_RELATED_LINKS} value={Number.isNaN(rule.minLinks) ? "" : rule.minLinks}
            onChange={(e) => onChange({ ...rule, minLinks: number(e.target.value) })} /></label>
        <label>Add at most
          <input type="number" min={1} max={MAX_PAGE_LIMIT} value={Number.isNaN(rule.maxPages) ? "" : rule.maxPages}
            onChange={(e) => onChange({ ...rule, maxPages: number(e.target.value) })} /></label>
        <label>Leave out hubs linked more than this many times wiki-wide (optional)
          <input type="number" min={1} value={rule.maxWikiLinks === null || Number.isNaN(rule.maxWikiLinks) ? "" : rule.maxWikiLinks}
            onChange={(e) => onChange({ ...rule, maxWikiLinks: e.target.value.trim() === "" ? null : number(e.target.value) })} /></label>
        <label>pagelinks.sql.gz SHA-256
          <input value={topic.tables[PAGELINKS] ?? ""} onChange={(e) => onPin(PAGELINKS, e.target.value.trim())} /></label>
        <label><input type="checkbox" checked={rule.skipTemplateLinks === true}
          onChange={(e) => onChange({ ...rule, skipTemplateLinks: e.target.checked ? true : undefined })} />
          Leave out links from navigation boxes</label>
        {rule.skipTemplateLinks === true && <>
          <p><small>A link that is also in a navigation box the article uses is left out too, so some genuinely related articles can go.</small></p>
          <label>templatelinks.sql.gz SHA-256
            <input value={topic.tables[TEMPLATELINKS] ?? ""} onChange={(e) => onPin(TEMPLATELINKS, e.target.value.trim())} /></label>
        </>}
        {problems.length > 0 && <ul className="builder-problems" aria-label="Related articles problems">{problems.map((p) => <li key={p}>{p}</li>)}</ul>}
      </>}
    </fieldset>
  );
}

function PageIdField({ label, ids, onChange }: { label: string; ids: number[]; onChange: (ids: number[]) => void }) {
  const [value, setValue] = useState(ids.join(", "));
  const parsed = parsePageIds(value);
  return (
    <label>{label}
      <input value={value} aria-invalid={parsed === null}
        onChange={(e) => { setValue(e.target.value); const next = parsePageIds(e.target.value); if (next) onChange(next); }} />
      {parsed === null && <small role="alert">Page IDs are whole numbers, separated by commas or spaces.</small>}
    </label>
  );
}

/** UPD-003: pin this definition to a newer dump; the selection is kept. */
function RebuildForm({ definitionId, busy, run, onDone }: { definitionId: string; busy: boolean; run: Run; onDone: () => void }) {
  const [generation, setGeneration] = useState("");
  const [sha256, setSha256] = useState("");
  const [member, setMember] = useState("");
  const problem = rebaseInputProblem(generation, sha256);
  return (
    <form className="builder-rebuild" onSubmit={(event) => {
      event.preventDefault();
      if (problem) return;
      void run(async () => {
        const result = await invoke<{ generation: string; member: string; packId: string; previousPackId: string; previousGeneration: string } | null>(
          "builder_rebase_definition",
          { definitionId, generation: generation.trim(), inventorySha256: sha256.trim(), member: member.trim() || null });
        if (!result) return null;
        onDone();
        return rebaseText(result);
      });
    }}>
      <p>Build the same selection from a newer Wikimedia dump. The dump's checksum list (<code>SHA256SUMS</code>) is downloaded from dumps.wikimedia.org and must match the SHA-256 you enter, taken from a source you trust. The pack you have is kept.</p>
      <label>Dump date<input value={generation} placeholder="2026-12-01" onChange={(e) => setGeneration(e.target.value)} /></label>
      <label>Checksum list SHA-256<input value={sha256} onChange={(e) => setSha256(e.target.value)} /></label>
      <label>Dump file (only if the dump is split into several)<input value={member} onChange={(e) => setMember(e.target.value)} /></label>
      {problem && (generation || sha256) && <p role="alert">{problem}</p>}
      <button type="submit" disabled={busy || problem !== null}>Use this dump</button>
      <button type="button" onClick={onDone}>Cancel</button>
    </form>
  );
}

function ComparisonView({ comparison }: { comparison: PackComparison }) {
  return (
    <div className="builder-comparison">
      <p role="status">{comparisonSummary(comparison)}</p>
      {comparison.revised.length > 0 && <details><summary>Revised articles</summary>
        <ul>{comparison.revised.slice(0, 200).map((a) => <li key={a.pageId}>{a.title} (revision {a.oldRevisionId} → {a.newRevisionId})</li>)}</ul>
      </details>}
      {comparison.added.length > 0 && <details><summary>Added articles</summary>
        <ul>{comparison.added.slice(0, 200).map((a) => <li key={a.pageId}>{a.title}</li>)}</ul>
      </details>}
      {comparison.removed.length > 0 && <details><summary>Removed articles</summary>
        <ul>{comparison.removed.slice(0, 200).map((a) => <li key={a.pageId}>{a.title}</li>)}</ul>
      </details>}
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
