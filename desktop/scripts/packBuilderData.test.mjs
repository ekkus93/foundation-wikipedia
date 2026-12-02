import test from "node:test";
import assert from "node:assert/strict";
import {
  BUILDER_DESTINATIONS,
  jobStatus,
  officialSpace,
  parseBuilderOverview,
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
  stage: "done", articles_done: 10, articles_total: 10, updated_at: 1764633600, error: null,
  report: { articles: 10, images: 91, installed_bytes: 19_000_000 },
  artifact: "/data/pack-builder/jobs/science-1/pack.wpack", artifact_bytes: 18_600_000, problem: null,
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
    jobs: [jobInfo({ state: null, report: null, artifact: null, artifact_bytes: null, problem: "job.json is damaged" })],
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
  assert.equal(jobStatus(parsed.jobs[0]), "Built: 10 articles, 91 images, 19 MB pack.");
  const job = parsed.jobs[0];
  assert.match(jobStatus({ ...job, interrupted: true, state: "running" }), /Interrupted/);
  assert.match(jobStatus({ ...job, state: "failed", error: "HTTP 503" }), /Failed: HTTP 503/);
  assert.match(jobStatus({ ...job, state: "running", stage: "images", articlesDone: 3 }), /3 of 10 articles/);
  assert.match(jobStatus({ ...job, hasPack: false }), /missing or no longer verifies/);
  assert.match(jobStatus({ ...job, problem: "bad" }), /Damaged job/);
});

test("official packs show the space they need", () => {
  const catalog = parseOfficialCatalog({
    publisher: "Foundation Library", sequence: 1, generated: "20261116", freeBytes: 1_000_000,
    packs: [{ packId: "test-sample", project: "enwiki", snapshot: "20261101", title: "Test", bytes: 9000,
      downloadedBytes: 0, requiredFreeBytes: 20_000, installed: false }],
  });
  assert.equal(snapshotDate(catalog.packs[0].snapshot), "2026-11-01");
  assert.deepEqual(officialSpace(catalog.packs[0], catalog.freeBytes), { fits: true, note: "Needs 20 KB free; 1.0 MB available." });
  assert.equal(officialSpace(catalog.packs[0], 5_000).fits, false);
  assert.equal(officialSpace(catalog.packs[0], null).note, "Needs 20 KB free.");
  assert.equal(parseOfficialCatalog(null), null);
  assert.throws(() => parseOfficialCatalog({ publisher: "x", sequence: -1, generated: "x", packs: [], freeBytes: null }));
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
