import test from "node:test";
import assert from "node:assert/strict";
import {
  actionLabel, bannerActions, omittedLine, packAvailabilityLines, parseOmittedImages, parsePackArticle, parseRepairActions,
  parseUnavailableImages, parseVolumes, unavailableImagesBanner, volumeLine,
} from "../src/packAvailability.ts";

const L = "enwiki/images/biology/02";
const claimsOffline = /works? (fully )?offline|fully offline|(?<!in)complete(?!d)/i;

test("each volume status has its own wording, and a present volume has none", () => {
  const line = (status) => volumeLine({ lineage: L, status });
  assert.equal(line("present"), null);
  assert.equal(line("not-installed"), `Image volume ${L} is not installed.`);
  assert.equal(line("file-missing"), `Image volume ${L} is installed, but its file is missing.`);
  assert.equal(line("damaged"), `Image volume ${L} is damaged.`);
  assert.match(line("failed-verification"), /failed verification/);
  assert.equal(line("other-source"), `Image volume ${L} is present, but from another source; not used.`);
  assert.equal(new Set(["not-installed", "file-missing", "damaged", "failed-verification", "other-source"].map(line)).size, 5);
});

test("a pack with incomplete images lists each missing volume and never claims completeness", () => {
  const lines = packAvailabilityLines({
    kind: "articles", textInstalled: true, imagesComplete: false,
    volumes: [{ lineage: "a/1", status: "present" }, { lineage: "a/2", status: "not-installed" }, { lineage: "a/3", status: "other-source" }],
  });
  assert.equal(lines.text, "Text installed.");
  assert.match(lines.images, /^Images incomplete/);
  assert.equal(lines.volumeLines.length, 2);
  for (const text of [lines.text, lines.images, ...lines.volumeLines]) assert.doesNotMatch(text, claimsOffline);
});

test("a complete pack says its volumes are installed; an image volume has no image line", () => {
  const done = packAvailabilityLines({ kind: "articles", textInstalled: true, imagesComplete: true, volumes: [{ lineage: "a/1", status: "present" }] });
  assert.equal(done.images, "All its image volumes are installed.");
  assert.deepEqual(done.volumeLines, []);
  assert.equal(packAvailabilityLines({ kind: "articles", textInstalled: true, imagesComplete: true, volumes: [] }).images, null);
  assert.equal(packAvailabilityLines({ kind: "images", textInstalled: false, imagesComplete: true, volumes: [] }).images, null);
  assert.equal(packAvailabilityLines({ kind: "articles", textInstalled: false, imagesComplete: true, volumes: [] }).text, "Text is not available.");
});

test("actions are labelled by kind and lineage", () => {
  assert.equal(actionLabel({ kind: "download-official-volume", lineage: L }), `Download ${L}…`);
  assert.equal(actionLabel({ kind: "import-volume-file", lineage: L }), `Import ${L} from a file`);
  assert.equal(actionLabel({ kind: "restore-volume-file", lineage: L }), `Restore ${L} from its file`);
});

test("the article banner names each volume once and counts images", () => {
  const volume = { lineage: L, status: "not-installed" };
  const banner = unavailableImagesBanner([
    { file: "A.png", sha256: "a", volume }, { file: "B.png", sha256: "b", volume }, { file: "C.png", sha256: "c", volume: null },
  ]);
  assert.equal(banner.summary, "3 images in this article cannot be shown.");
  assert.equal(banner.volumeLines.length, 2);
  assert.equal(banner.volumeLines[0], `Image volume ${L} is not installed.`);
  assert.match(banner.volumeLines[1], /does not name/);
  assert.equal(unavailableImagesBanner([]), null);
  assert.equal(unavailableImagesBanner([{ file: "", sha256: "a", volume }]).summary, "1 image in this article cannot be shown.");
});

test("banner actions prefer the packs' own actions and fall back to import or restore", () => {
  const volumes = [{ lineage: "a/1", status: "not-installed" }, { lineage: "a/2", status: "damaged" }, { lineage: "a/3", status: "present" }];
  const packActions = [
    { kind: "download-official-volume", lineage: "a/1" }, { kind: "import-volume-file", lineage: "a/1" },
    { kind: "download-official-volume", lineage: "a/1" },
  ];
  assert.deepEqual(bannerActions(volumes, packActions), [
    { kind: "download-official-volume", lineage: "a/1" }, { kind: "import-volume-file", lineage: "a/1" },
    { kind: "restore-volume-file", lineage: "a/2" },
  ]);
  assert.deepEqual(bannerActions([{ lineage: "b", status: "other-source" }], []), [{ kind: "import-volume-file", lineage: "b" }]);
});

test("native data is validated", () => {
  assert.deepEqual(parseVolumes([{ lineage: L, status: "damaged" }]), [{ lineage: L, status: "damaged" }]);
  assert.throws(() => parseVolumes([{ lineage: L, status: "gone" }]), /Invalid offline pack data/);
  assert.throws(() => parseRepairActions([{ kind: "format-disk", lineage: L }]), /Invalid/);
  assert.deepEqual(parseUnavailableImages([{ file: "A.png", sha256: "a", volume: null }]), [{ file: "A.png", sha256: "a", volume: null }]);
  const omission = { file: "map:0", category: "map-not-drawn", label: "map not drawn", reason: "Map (online only)" };
  const page = parsePackArticle([1, 2, "T", "<p>x</p>", [{ file: "A.png", sha256: "a", volume: { lineage: L, status: "not-installed" } }], [omission]], 1);
  assert.equal(page.article[2], "T");
  assert.equal(page.unavailable[0].volume.status, "not-installed");
  assert.deepEqual(page.omitted, [omission]);
  assert.throws(() => parsePackArticle([1, 2, "T", "<p>x</p>"], 1), /Invalid/);
  assert.throws(() => parsePackArticle([1, 2, "T", "<p>x</p>", []], 1), /Invalid/);
  assert.throws(() => parseOmittedImages([{ ...omission, category: "decorative" }]), /Invalid/);
});

test("what a pack left out is summarised by category, with no repair", () => {
  assert.equal(omittedLine([]), null);
  const left = (file, category, label) => ({ file, category, label, reason: "note" });
  assert.equal(
    omittedLine([left("File:A.jpg", "too-large", "too large to pack"), left("map:0", "map-not-drawn", "map not drawn"), left("map:1", "map-not-drawn", "map not drawn")]),
    "Left out of this pack: too large to pack (1), map not drawn (2).",
  );
});
