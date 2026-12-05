import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  TABLE_NAMES,
  categoryRoot,
  cleanTitles,
  definitionFromDraft,
  draftFromDefinition,
  draftProblems,
  groupedWarnings,
  largestCategories,
  leaveOutCategory,
  newDraftFrom,
  PACK_POLICY,
  possibleLeaks,
  overLimit,
  parseCuratedTiles,
  parseDefinitionPreview,
  parsePageIds,
  recursionWarnings,
} from "../src/packDefinitionDraft.ts";

// The committed curated definitions, in the form the native side writes
// (serde: every field, `exclude` included, and table names sorted).
const native = (definition) => {
  const copy = { ...definition, exclude: definition.exclude ?? [] };
  const { categories, ...rest } = copy;
  if (!categories) return { ...rest };
  const tables = Object.fromEntries(Object.entries(categories.tables).sort(([a], [b]) => (a < b ? -1 : 1)));
  return { ...rest, categories: { ...categories, tables } };
};
const committed = (id) =>
  native(JSON.parse(readFileSync(new URL(`../../tools/wiki-pack/definitions/simplewiki-${id}.json`, import.meta.url), "utf8")));

test("a saved definition reopens and saves back with every rule (PUI-002 accept)", () => {
  for (const id of ["mathematics", "physics", "computer-science"]) {
    const saved = committed(id);
    assert.deepEqual(definitionFromDraft(draftFromDefinition(saved)), saved);
    // Same field order too, so the definition's SHA-256 is unchanged.
    assert.equal(JSON.stringify(definitionFromDraft(draftFromDefinition(saved))), JSON.stringify(saved));
  }
  const science = native(JSON.parse(readFileSync(new URL("../../tools/wiki-pack/definitions/simplewiki-science-sample.json", import.meta.url), "utf8")));
  assert.equal(JSON.stringify(definitionFromDraft(draftFromDefinition(science))), JSON.stringify(science));
});

test("edits to categories, depth, limits, titles and page IDs survive a save and reopen", () => {
  const draft = draftFromDefinition(committed("physics"));
  draft.name = "Physics and optics";
  draft.categories.roots.push(categoryRoot("optics"));
  draft.categories.depth = 0;
  draft.categories.pageLimit = 300;
  draft.categories.includePageIds = [42];
  draft.categories.excludePageIds = [7, 9];
  draft.include = ["Moon", " Moon ", "", "Tide"];
  draft.exclude = ["Calendar"];
  const saved = JSON.parse(JSON.stringify(definitionFromDraft(draft)));
  assert.deepEqual(saved.include, ["Moon", "Tide"]);
  assert.deepEqual(saved.categories.roots, ["Category:Physics", "Category:Optics"]);
  assert.deepEqual(saved.categories.include_page_ids, [42]);
  const reopened = draftFromDefinition(saved);
  assert.equal(reopened.name, "Physics and optics");
  assert.deepEqual(reopened.categories, { ...draft.categories });
  assert.deepEqual(reopened.include, ["Moon", "Tide"]);
  assert.deepEqual(draftProblems(reopened), []);
});

test("problems are named before saving, as the native side would refuse them", () => {
  const good = draftFromDefinition(committed("mathematics"));
  assert.deepEqual(draftProblems(good), []);
  const bad = (change) => draftProblems({ ...good, ...change(structuredClone(good)) });
  assert.ok(bad(() => ({ definitionId: "Bad ID" })).some((p) => p.startsWith("Definition ID")));
  assert.ok(bad((d) => ({ categories: { ...d.categories, roots: [] } })).some((p) => p.startsWith("Categories")));
  assert.ok(bad((d) => ({ categories: { ...d.categories, depth: 11 } })).some((p) => p.startsWith("Subcategory levels")));
  assert.ok(bad((d) => ({ categories: { ...d.categories, pageLimit: 501 } })).some((p) => p.startsWith("Most articles")));
  assert.ok(bad((d) => ({ categories: { ...d.categories, tables: { ...d.categories.tables, redirect: "x" } } }))
    .some((p) => p.startsWith("Category tables")));
  assert.ok(bad(() => ({ categories: null, include: [] })).some((p) => p.startsWith("Choose categories")));
  assert.ok(bad(() => ({ source: { ...good.source, member: "enwiki-x.xml.bz2" } })).some((p) => p.startsWith("Dump file")));
});

test("recursion warnings grow with depth", () => {
  const draft = draftFromDefinition(committed("physics"));
  assert.equal(recursionWarnings({ ...draft, categories: { ...draft.categories, depth: 0 } }).length, 0);
  assert.match(recursionWarnings(draft)[0], /One level of subcategories/);
  const deep = recursionWarnings({ ...draft, categories: { ...draft.categories, depth: 3, roots: ["Category:A", "Category:B"] } });
  assert.match(deep[0], /Following 3 levels/);
  assert.match(deep[1], /overlap/);
  assert.deepEqual(recursionWarnings({ ...draft, categories: null }), []);
});

test("category names, titles and page IDs are read as people type them", () => {
  assert.equal(categoryRoot("  category:computer_science "), "Category:Computer science");
  assert.equal(categoryRoot("Optics"), "Category:Optics");
  assert.equal(categoryRoot("  "), "");
  assert.deepEqual(cleanTitles([" A", "A", "", "B "]), ["A", "B"]);
  assert.deepEqual(parsePageIds("1, 2\n3 2"), [1, 2, 3]);
  assert.deepEqual(parsePageIds(""), []);
  assert.equal(parsePageIds("1, x"), null);
  assert.equal(parsePageIds("0"), null);
  assert.equal(parsePageIds("4294967296"), null);
});

test("a new definition from a tile keeps its dump and tables but not its rules", () => {
  const base = draftFromDefinition(committed("physics"));
  const fresh = newDraftFrom(base, "my-topic", "My topic");
  assert.equal(fresh.definitionId, "my-topic");
  assert.deepEqual(fresh.categories.roots, []);
  assert.deepEqual(fresh.categories.tables, base.categories.tables);
  assert.deepEqual(Object.keys(fresh.categories.tables).sort(), [...TABLE_NAMES].sort());
});

test("tiles and previews from the native side are read strictly", () => {
  const tiles = parseCuratedTiles([{ topicId: "physics", label: "Physics", articles: 447, definition: committed("physics") }]);
  assert.equal(tiles[0].draft.categories.depth, 1);
  assert.throws(() => parseCuratedTiles([{ topicId: "physics", label: "Physics", articles: -1, definition: committed("physics") }]));
  const preview = parseDefinitionPreview({
    pages: 3, categoryPages: 3, leftOutByTitle: [], namedAdditions: [], pageLimit: 500, manifestSha256: "a".repeat(64), warnings: ["Depth limit reached: Category:Physics"], disambiguations: [],
    redirectsResolved: 1, redirectsDropped: [], titles: ["Force", "Lever", "Tide"],
    categories: [
      { name: "Category:Physics stubs", depth: 1, articles: 9, subcategories: 0, hidden: true, leftOut: false, possibleLeak: "x" },
      { name: "Category:Mechanics", depth: 1, articles: 2, subcategories: 0, hidden: false, leftOut: false, possibleLeak: null },
      { name: "Category:Physics", depth: 0, articles: 5, subcategories: 2, hidden: false, leftOut: false, possibleLeak: null },
    ],
  });
  assert.deepEqual(largestCategories(preview).map((c) => c.name), ["Category:Physics", "Category:Mechanics", "Category:Physics stubs"]);
  assert.throws(() => parseDefinitionPreview({ pages: 1 }));
});

test("a preview over the definition's limit says so and how far", () => {
  const base = { manifestSha256: "a".repeat(64), categories: [], warnings: [], disambiguations: [], redirectsResolved: 0, redirectsDropped: [], titles: [], categoryPages: 0, leftOutByTitle: [], namedAdditions: [] };
  assert.equal(overLimit(parseDefinitionPreview({ ...base, pages: 500, pageLimit: 500 })), null);
  assert.match(overLimit(parseDefinitionPreview({ ...base, pages: 1662, pageLimit: 500 })), /1662 articles, more than the 500/);
});

test("depth-limit warnings are folded into one line", () => {
  const many = Array.from({ length: 10 }, (_, i) => `Depth limit reached: Category:C${i}`);
  const grouped = groupedWarnings([...many, "Disambiguation article: 4 (Energy)"]);
  assert.equal(grouped.length, 2);
  assert.match(grouped[0], /in 10 categories: C0, C1, .*C7 and 2 more\./);
  assert.equal(grouped[1], "Disambiguation article: 4 (Energy)");
  assert.deepEqual(groupedWarnings(["Depth limit reached: Category:Physics"]), ["Subcategories not followed (depth limit) in 1 category: Physics."]);
});

test("leaving out a category is a saved rule, written where the native side writes it", () => {
  const draft = leaveOutCategory(draftFromDefinition(committed("physics")), "Category:Physicists");
  assert.deepEqual(leaveOutCategory(draft, "Category:Physicists"), draft, "only once");
  const saved = definitionFromDraft(draft);
  assert.deepEqual(Object.keys(saved.categories), ["roots", "depth", "page_limit", "exclude_categories", "tables"]);
  assert.deepEqual(saved.categories.exclude_categories, ["Category:Physicists"]);
  assert.deepEqual(draftFromDefinition(JSON.parse(JSON.stringify(saved))).categories.excludeCategories, ["Category:Physicists"]);
  // Without left-out categories the field is absent, as before.
  assert.equal("exclude_categories" in definitionFromDraft(draftFromDefinition(committed("physics"))).categories, false);
});

test("possible leaks are listed largest first, without hidden, left-out or empty categories", () => {
  const category = (name, articles, over = {}) => ({ name, depth: 1, articles, subcategories: 0, hidden: false, leftOut: false, possibleLeak: "about people", ...over });
  const preview = parseDefinitionPreview({
    pages: 10, categoryPages: 10, leftOutByTitle: [], namedAdditions: [], pageLimit: 500, manifestSha256: "a".repeat(64),
    warnings: [], disambiguations: [], redirectsResolved: 0, redirectsDropped: [], titles: [],
    categories: [
      category("Category:Physicists", 30),
      category("Category:Nobel winners", 188),
      category("Category:Physics", 148, { depth: 0, possibleLeak: null }),
      category("Category:Physics stubs", 9, { hidden: true }),
      category("Category:Physics TV", 7, { leftOut: true }),
      category("Category:Empty people", 0),
    ],
  });
  assert.deepEqual(possibleLeaks(preview).map((c) => c.name), ["Category:Nobel winners", "Category:Physicists"]);
});

test("the review states the media and search policy every pack follows", () => {
  assert.match(PACK_POLICY[0], /image, map, diagram and equation.*cannot be turned off/);
  assert.match(PACK_POLICY[1], /Audio and video are not packed.*online, on demand/);
  assert.match(PACK_POLICY[2], /semantic index.*not part of the pack and is never required/);
});

test("leaving out navigation-box links round-trips, needs the templatelinks pin, and drops it when off (PACK-002)", () => {
  const draft = draftFromDefinition(committed("physics"));
  draft.categories.related = { minLinks: 2, maxPages: 15, maxWikiLinks: 2000, skipTemplateLinks: true };
  draft.categories.tables.pagelinks = "ef".repeat(32);
  assert.ok(draftProblems(draft).some((p) => /templatelinks/.test(p)));
  draft.categories.tables.templatelinks = "ab".repeat(32);
  assert.deepEqual(draftProblems(draft), []);
  const saved = JSON.parse(JSON.stringify(definitionFromDraft(draft)));
  assert.deepEqual(Object.keys(saved.categories.related), ["min_links", "max_pages", "max_wiki_links", "skip_template_links"]);
  assert.equal(saved.categories.related.skip_template_links, true);
  assert.equal(Object.keys(saved.categories.tables).length, 7);
  assert.equal(JSON.stringify(definitionFromDraft(draftFromDefinition(saved))), JSON.stringify(saved));
  assert.equal(draftFromDefinition(saved).categories.related.skipTemplateLinks, true);

  // Off again: the flag and the templatelinks pin go, pagelinks stays.
  draft.categories.related.skipTemplateLinks = undefined;
  const plain = definitionFromDraft(draft);
  assert.equal("skip_template_links" in plain.categories.related, false);
  assert.equal("templatelinks" in plain.categories.tables, false);
  assert.equal("pagelinks" in plain.categories.tables, true);

  // A value other than true or false is refused when reading.
  const bad = JSON.parse(JSON.stringify(saved));
  bad.categories.related.skip_template_links = "yes";
  assert.throws(() => draftFromDefinition(bad));
});

test("a related-articles rule round-trips in native field order and is absent when off (PACK-002)", () => {
  const off = definitionFromDraft(draftFromDefinition(committed("physics")));
  assert.equal("related" in off.categories, false);
  assert.equal("pagelinks" in off.categories.tables, false);

  const draft = draftFromDefinition(committed("physics"));
  draft.categories.related = { minLinks: 3, maxPages: 40, maxWikiLinks: 2000 };
  draft.categories.tables.pagelinks = "ef".repeat(32);
  assert.deepEqual(draftProblems(draft), []);
  const saved = JSON.parse(JSON.stringify(definitionFromDraft(draft)));
  assert.deepEqual(Object.keys(saved.categories), ["roots", "depth", "page_limit", "tables", "related"]);
  assert.deepEqual(saved.categories.related, { min_links: 3, max_pages: 40, max_wiki_links: 2000 });
  assert.equal(Object.keys(saved.categories.tables).length, 6);
  assert.equal(JSON.stringify(definitionFromDraft(draftFromDefinition(saved))), JSON.stringify(saved));
  assert.deepEqual(draftFromDefinition(saved).categories.related, { minLinks: 3, maxPages: 40, maxWikiLinks: 2000 });

  // Hubs are kept unless a limit is given; the key is then absent.
  draft.categories.related.maxWikiLinks = null;
  const keepHubs = definitionFromDraft(draft).categories.related;
  assert.deepEqual(keepHubs, { min_links: 3, max_pages: 40 });
  assert.equal(draftFromDefinition(JSON.parse(JSON.stringify(definitionFromDraft(draft)))).categories.related.maxWikiLinks, null);

  // Turning the rule off drops it and the pagelinks pin: the definition is as before.
  draft.categories.related = null;
  assert.equal(JSON.stringify(definitionFromDraft(draft)), JSON.stringify(committed("physics")));
  assert.deepEqual(draftProblems(draft), []);
  // A fresh draft from a tile starts with the rule off.
  assert.equal(newDraftFrom(draft, "x", "X").categories.related, null);
});

test("related-articles limits match the builder and pagelinks must be pinned (PACK-002)", () => {
  const draft = () => {
    const d = draftFromDefinition(committed("physics"));
    d.categories.related = { minLinks: 2, maxPages: 20, maxWikiLinks: null };
    d.categories.tables.pagelinks = "ab".repeat(32);
    return d;
  };
  const problems = (change) => { const d = draft(); change(d.categories); return draftProblems(d); };
  assert.deepEqual(problems(() => {}), []);
  assert.ok(problems((c) => { c.related.minLinks = 0; }).some((p) => /minimum number.*1 to 500/.test(p)));
  assert.ok(problems((c) => { c.related.minLinks = 501; }).some((p) => /minimum number/.test(p)));
  assert.ok(problems((c) => { c.related.minLinks = Number.NaN; }).some((p) => /minimum number/.test(p)));
  assert.ok(problems((c) => { c.related.maxPages = 0; }).some((p) => /at most 1 to 500/.test(p)));
  assert.ok(problems((c) => { c.related.maxPages = 501; }).some((p) => /at most 1 to 500/.test(p)));
  assert.ok(problems((c) => { c.related.maxWikiLinks = 0; }).some((p) => /wiki-wide link limit/.test(p)));
  assert.deepEqual(problems((c) => { c.related.maxWikiLinks = 1; }), []);
  assert.ok(problems((c) => { delete c.tables.pagelinks; }).some((p) => /pagelinks table/.test(p)));
  assert.ok(problems((c) => { c.tables.pagelinks = "xyz"; }).some((p) => /pagelinks table/.test(p)));
  // The five-table message is not repeated for a missing pagelinks pin.
  assert.equal(problems((c) => { delete c.tables.pagelinks; }).some((p) => p.startsWith("Category tables")), false);
  // A saved rule with an unknown shape is refused strictly.
  const saved = JSON.parse(JSON.stringify(definitionFromDraft(draft())));
  saved.categories.related.min_links = "2";
  assert.throws(() => draftFromDefinition(saved));
});

test("the preview lists related articles with both counts and counts them in the total (PACK-002)", () => {
  const base = { manifestSha256: "a".repeat(64), categories: [], warnings: [], disambiguations: [], redirectsResolved: 0, redirectsDropped: [], titles: ["Force", "Moon"], leftOutByTitle: [], namedAdditions: [], pageLimit: 500 };
  const preview = parseDefinitionPreview({ ...base, pages: 2, categoryPages: 1, related: [{ title: "Moon", links: 2, wikiLinks: 3 }] });
  assert.deepEqual(preview.related, [{ title: "Moon", links: 2, wikiLinks: 3 }]);
  assert.equal(preview.pages, preview.categoryPages + preview.related.length);
  // Older previews without the field read as no related articles.
  assert.deepEqual(parseDefinitionPreview({ ...base, pages: 2, categoryPages: 2 }).related, []);
  assert.throws(() => parseDefinitionPreview({ ...base, pages: 2, categoryPages: 1, related: [{ title: "Moon", links: -1, wikiLinks: 3 }] }));
});
