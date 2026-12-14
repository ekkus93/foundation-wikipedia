import test from "node:test";
import assert from "node:assert/strict";
import {
  BUILDER_DESTINATIONS,
  estimateSummary,
  jobActions,
  jobStatus,
  parseBuildEstimate,
  parseJobLog,
  parseJobProgress,
  progressPercent,
  reportLines,
  officialSpace,
  parseBuilderOverview,
  officialInstallText,
  comparisonSummary,
  parsePackComparison,
  rebaseInputProblem,
  rebaseText,
  parseOfficialCatalog,
  snapshotDate,
  sourceStatus,
} from "../src/packBuilderData.ts";

const sourceRecord = (over = {}) => ({
  id: "simplewiki-2026-11-01",
  record: {
    schema: 1, project: "simplewiki", generation: "2026-11-01", inventory_sha256: "1".repeat(64),
    member: "simplewiki-2026-11-01-p1p1289025.xml.bz2", member_sha256: "4".repeat(64),
    bytes: 487570250, imported_at: 1764547200, verified_at: 1764633600,
  },
  present: true,
  ...over,
});
const definitionInfo = (over = {}) => ({
  file: "science.json",
  definition: {
    schema: 1, definition_id: "science", pack_id: "science", name: "Science sample", project: "simplewiki",
    language: "en", source: { generation: "2026-11-01", inventory_sha256: "1".repeat(64), member: "m.xml.bz2", member_sha256: "4".repeat(64) },
    include: ["Moon"], exclude: [],
  },
  sha256: "a".repeat(64), titles: 10, source_imported: true, tables_imported: false, problem: null,
  ...over,
});
const jobInfo = (over = {}) => ({
  job_id: "science-1", definition_id: "science", pack_id: "science", state: "succeeded", interrupted: false,
  stage: "done", articles_done: 10, articles_total: 10, downloaded_bytes: 29_300_000, updated_at: 1764633600, error: null,
  report: {
    pack_id: "science", definition_id: "science", definition_sha256: "a".repeat(64), project: "simplewiki", generation: "2026-11-01",
    articles: 10, image_references: 98, images: 91, source_bytes: 487_570_250, downloaded_bytes: 29_300_000,
    article_bytes: 900_000, media_bytes: 17_000_000, index_bytes: 120_000, pack_bytes: 18_600_000,
    installed_bytes: 19_000_000, deduplicated_bytes: 1_400_000, maps_drawn: 0, notices: ["Earth: kept online"],
  },
  artifacts: { files: [
    { path: "/data/pack-builder/jobs/science-1/output/science-images-01.wpack", file: "science-images-01.wpack", kind: "images" },
    { path: "/data/pack-builder/jobs/science-1/output/science-01.wpack", file: "science-01.wpack", kind: "articles" },
  ] },
  artifact_bytes: 18_600_000, problem: null,
  ...over,
});
const overview = (over = {}) => ({
  location: "/data/pack-builder",
  sources: [sourceRecord()],
  definitions: [definitionInfo()],
  jobs: [jobInfo()],
  storage: { sources_bytes: 487570250, jobs_bytes: 50_000_000, definitions_bytes: 900 },
  freeBytes: 57_000_000_000,
  ...over,
});

test("the five destinations are the spec's, in order", () => {
  assert.deepEqual([...BUILDER_DESTINATIONS], ["Installed", "Official Packs", "My Packs", "Create Pack", "Source Data"]);
});

test("the overview is read strictly", () => {
  const parsed = parseBuilderOverview(overview());
  assert.equal(parsed.sources[0].member, "simplewiki-2026-11-01-p1p1289025.xml.bz2");
  assert.equal(parsed.definitions[0].name, "Science sample");
  assert.equal(parsed.definitions[0].generation, "2026-11-01");
  assert.equal(parsed.jobs[0].hasPack, true);
  assert.equal(parsed.freeBytes, 57_000_000_000);
  const broken = parseBuilderOverview(overview({
    definitions: [definitionInfo({ definition: null, sha256: null, titles: 0, source_imported: false, problem: "expected value" })],
    jobs: [jobInfo({ state: null, report: null, artifacts: null, artifact_bytes: null, problem: "job.json is damaged" })],
    freeBytes: null,
  }));
  assert.equal(broken.definitions[0].definitionId, null);
  assert.equal(broken.definitions[0].problem, "expected value");
  assert.equal(broken.freeBytes, null);
  for (const bad of [
    null,
    overview({ sources: {} }),
    overview({ jobs: [jobInfo({ state: "exploded" })] }),
    overview({ storage: { sources_bytes: -1, jobs_bytes: 0 } }),
    overview({ sources: [sourceRecord({ present: "yes" })] }),
  ]) {
    assert.throws(() => parseBuilderOverview(bad));
  }
});

test("statuses say what happened and what can be done", () => {
  const parsed = parseBuilderOverview(overview());
  assert.equal(sourceStatus(parsed.sources[0]), "Imported 2025-12-01 · SHA-256 last checked 2025-12-02");
  assert.match(sourceStatus({ ...parsed.sources[0], present: false }), /Missing or changed/);
  assert.equal(jobStatus(parsed.jobs[0]), "Built: 10 articles, 91 images, 19 MB in 2 pack files.");
  const job = parsed.jobs[0];
  assert.match(jobStatus({ ...job, interrupted: true, state: "running" }), /Interrupted/);
  assert.match(jobStatus({ ...job, state: "failed", error: "HTTP 503" }), /Failed: HTTP 503/);
  assert.match(jobStatus({ ...job, state: "running", stage: "images", articlesDone: 3 }), /3 of 10 articles/);
  assert.match(jobStatus({ ...job, hasPack: false }), /missing or no longer verify/);
  assert.match(jobStatus({ ...job, problem: "bad" }), /Damaged job/);
});

test("official packs show the space they need", () => {
  const catalog = parseOfficialCatalog({
    publisher: "Foundation Library", sequence: 1, generated: "20261116", freeBytes: 1_000_000,
    packs: [{ packId: "test-sample", kind: "articles", project: "enwiki", snapshot: "20261101",
      lineage: "enwiki/test/01", version: 1, title: "Test", bytes: 9000, downloadBytes: 12_000,
      downloadedBytes: 0, requiredFreeBytes: 20_000, installed: false, updatesVersion: null }],
  });
  assert.equal(snapshotDate(catalog.packs[0].snapshot), "2026-11-01");
  assert.deepEqual(officialSpace(catalog.packs[0], catalog.freeBytes), { fits: true, note: "Needs 20 KB free; 1.0 MB available." });
  assert.equal(officialSpace(catalog.packs[0], 5_000).fits, false);
  assert.equal(officialSpace(catalog.packs[0], null).note, "Needs 20 KB free.");
  assert.equal(catalog.packs[0].updatesVersion, null);
  assert.equal(catalog.packs[0].downloadBytes, 12_000);
  assert.equal(parseOfficialCatalog(null), null);
  assert.throws(() => parseOfficialCatalog({ publisher: "x", sequence: -1, generated: "x", packs: [], freeBytes: null }));
});

test("an official update names the version it replaces (UPD-002)", () => {
  const entry = { packId: "science-01", kind: "articles", project: "enwiki", snapshot: "20261201",
    lineage: "enwiki/science/01", version: 3, title: "Science 1", bytes: 9000, downloadBytes: 9000,
    downloadedBytes: 0, requiredFreeBytes: 18_000, installed: false, updatesVersion: 2 };
  const catalog = parseOfficialCatalog({ publisher: "foundation", sequence: 2, generated: "20261203",
    freeBytes: null, packs: [entry] });
  assert.equal(catalog.packs[0].updatesVersion, 2);
  assert.match(officialInstallText(catalog.packs[0]), /from version 2 to 3/);
  assert.match(officialInstallText({ ...catalog.packs[0], updatesVersion: null }), /Verified publisher/);
  for (const bad of [{ updatesVersion: "2" }, { kind: "video" }, { version: -1 }]) {
    assert.throws(() => parseOfficialCatalog({ publisher: "x", sequence: 1, generated: "x",
      freeBytes: null, packs: [{ ...entry, ...bad }] }));
  }
});

test("a rebuild compares articles and images with the earlier pack (UPD-003)", () => {
  const raw = {
    old: { pack_id: "noble-gases", project: "simplewiki", snapshot: "20261001", articles: 9, images: 19 },
    new: { pack_id: "noble-gases-20261101", project: "simplewiki", snapshot: "20261101", articles: 9, images: 20 },
    added: [], removed: [],
    revised: [{ page_id: 4, title: "Argon", old_revision_id: 100, new_revision_id: 120 }],
    unchanged: 8, images_added: 1, images_removed: 0, images_kept: 19,
  };
  const comparison = parsePackComparison(raw);
  assert.equal(comparison.revised[0].title, "Argon");
  assert.equal(comparisonSummary(comparison),
    "Compared with noble-gases (dump 2026-10-01): 1 article revised, 0 added, 0 removed, 8 unchanged; 1 image added, 0 removed, 19 kept.");
  assert.equal(parsePackComparison(null), null);
  assert.throws(() => parsePackComparison({ ...raw, unchanged: -1 }));
  assert.match(rebaseText({ generation: "2026-11-01", member: "m.xml.bz2", packId: "noble-gases-20261101",
    previousPackId: "noble-gases", previousGeneration: "2026-10-01" }), /selection is unchanged.*noble-gases is kept/);
  assert.equal(rebaseInputProblem("2026-11-01", "a".repeat(64)), null);
  assert.match(rebaseInputProblem("20261101", "a".repeat(64)), /YYYY-MM-DD/);
  assert.match(rebaseInputProblem("2026-11-01", "A".repeat(64)), /SHA-256/);
});

test("no two source files differ only in letter case (macOS and Windows would see one)", async () => {
  const { readdirSync } = await import("node:fs");
  for (const dir of ["src", "scripts", "src-tauri/src"]) {
    const seen = new Map();
    for (const name of readdirSync(new URL(`../${dir}`, import.meta.url))) {
      const key = name.toLowerCase();
      assert.equal(seen.get(key), undefined, `${dir}/${name} collides with ${dir}/${seen.get(key)}`);
      seen.set(key, name);
    }
  }
});

const estimateDto = (over = {}, free = 57_000_000_000) => ({
  estimate: {
    articles: 447, source_bytes: 487_570_250, based_on_builds: 1, based_on_articles: 10,
    images: 4067, download_bytes: 1_309_710_000, pack_bytes: 831_420_000, installed_bytes: 849_300_000,
    deduplicated_bytes: 62_580_000, working_bytes: 2_990_430_000, ...over,
  },
  freeBytes: free,
});

test("PUI-004: an estimate states counted and measured numbers only", () => {
  const scaled = estimateSummary(parseBuildEstimate(estimateDto()));
  assert.equal(scaled.fits, true);
  assert.match(scaled.lines[0], /^447 articles counted; the dump file \(488 MB\)/);
  assert.match(scaled.lines[1], /About 4067 images and 1\.3 GB to download \(scaled from 1 earlier build of 10 articles from this wiki\)/);
  assert.match(scaled.lines[2], /Pack about 831 MB; installed about 849 MB, after about 63 MB saved/);
  assert.equal(scaled.space, "Needs about 3.0 GB free while it builds; 57 GB available.");

  // Nothing built from this wiki yet: no sizes are invented.
  const unknown = estimateSummary(parseBuildEstimate(estimateDto({
    based_on_builds: 0, based_on_articles: 0, images: null, download_bytes: null, pack_bytes: null,
    installed_bytes: null, deduplicated_bytes: null, working_bytes: null,
  })));
  assert.equal(unknown.fits, true);
  assert.match(unknown.lines[1], /not known yet/);
  assert.ok(!unknown.lines.join(" ").match(/About \d/));
  assert.equal(unknown.space, "57 GB free on this disk.");

  const tight = estimateSummary(parseBuildEstimate(estimateDto({}, 1_000_000_000)));
  assert.equal(tight.fits, false);
  assert.match(tight.space, /but only 1\.0 GB is available/);
  assert.throws(() => parseBuildEstimate(estimateDto({ articles: -1 })));
  assert.throws(() => parseBuildEstimate({ estimate: null, freeBytes: null }));
});

test("PUI-004: a finished build shows what it measured", () => {
  const job = parseBuilderOverview(overview()).jobs[0];
  assert.equal(job.downloadedBytes, 29_300_000);
  assert.deepEqual(reportLines(job.report), [
    "10 articles; 91 images (98 shown in all).",
    "Downloaded 29 MB besides the 488 MB dump file.",
    "Articles 900 KB · images 17 MB · search index 120 KB.",
    "Pack 19 MB; installs as 19 MB. Storing shared images once saved 1.4 MB.",
  ]);
  assert.deepEqual(job.report.notices, ["Earth: kept online"]);
  assert.throws(() => parseBuilderOverview(overview({ jobs: [jobInfo({ report: { articles: 1 } })] })));
});

test("PUI-004: each build offers what can be done with it now", () => {
  const job = parseBuilderOverview(overview()).jobs[0];
  assert.deepEqual(jobActions(job), { cancel: false, runAgain: false, resume: false, finished: true });
  assert.deepEqual(jobActions({ ...job, state: "running", hasPack: false }), { cancel: true, runAgain: false, resume: false, finished: false });
  assert.deepEqual(jobActions({ ...job, state: "running", interrupted: true, hasPack: false }), { cancel: false, runAgain: false, resume: true, finished: false });
  for (const state of ["cancelled", "failed"]) {
    assert.deepEqual(jobActions({ ...job, state, hasPack: false }), { cancel: false, runAgain: true, resume: false, finished: false });
  }
  assert.equal(jobActions({ ...job, hasPack: false }).finished, false, "a pack that no longer verifies is not offered");
  assert.deepEqual(jobActions({ ...job, problem: "damaged", state: null }), { cancel: false, runAgain: false, resume: false, finished: false });
});

test("PUI-004: progress events and the build log are read strictly", () => {
  assert.deepEqual(parseJobProgress({ jobId: "physics-1", stage: "Article 3 of 447: Force", done: 2, total: 447, downloadedBytes: 1234 }),
    { jobId: "physics-1", stage: "Article 3 of 447: Force", done: 2, total: 447, downloadedBytes: 1234 });
  assert.throws(() => parseJobProgress({ jobId: "x", stage: "y", done: -1, total: 0, downloadedBytes: 0 }));
  assert.equal(progressPercent(2, 447), 0);
  assert.equal(progressPercent(447, 447), 100);
  assert.equal(progressPercent(5, 0), null);
  const lines = parseJobLog([
    { time: 1764633600, event: "run started", detail: { attempt: 2, cached_downloads: 25 } },
    { time: 1764633700, event: "failed", detail: { error: "HTTP 503 for Moon" } },
    { time: 1764633800, event: "cancel requested", detail: {} },
  ]);
  assert.deepEqual(lines.map((line) => `${line.event}: ${line.detail}`), [
    "run started: attempt 2, cached downloads 25",
    "failed: HTTP 503 for Moon",
    "cancel requested: ",
  ]);
  assert.throws(() => parseJobLog([{ time: "now", event: "x" }]));
});
