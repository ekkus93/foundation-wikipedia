/**
 * PUI-002: the Create Pack wizard's editable copy of a pack definition.
 * A draft is read strictly from a saved definition and written back in the
 * same shape, so saving, editing and reopening keep every rule. The native
 * side checks the result again before saving it.
 */

export const TABLE_NAMES = ["page", "linktarget", "categorylinks", "redirect", "page_props"] as const;
/** PACK-002: the sixth table a related-articles rule reads, pinned like the five. */
export const PAGELINKS = "pagelinks";
/** PACK-002: the table the related rule reads to leave out navigation-box links. */
export const TEMPLATELINKS = "templatelinks";
/** Builder limits, as `wiki_pack_builder::pack_build` enforces them. */
export const MAX_PAGE_LIMIT = 500;
export const MAX_DEPTH = 10;
export const MAX_ROOTS = 64;
/** Most topic articles that must link to a related article. */
export const MAX_RELATED_LINKS = 500;

export interface DraftSource {
  generation: string;
  inventorySha256: string;
  member: string;
  memberSha256: string;
}

export interface DraftCategories {
  roots: string[];
  depth: number;
  pageLimit: number;
  includePageIds: number[];
  excludePageIds: number[];
  /** PUI-003: categories left out (`Category:Title`). */
  excludeCategories: string[];
  tables: Record<string, string>;
  /** PACK-002: also add the articles most linked from the selection; null is off. */
  related: DraftRelated | null;
}

export interface DraftRelated {
  /** At least this many of the topic's articles link to an added article. */
  minLinks: number;
  /** At most this many articles are added. */
  maxPages: number;
  /** Leave out articles linked from more than this many articles wiki-wide; null keeps hubs. */
  maxWikiLinks: number | null;
  /** Leave out links that come from templates (navigation boxes); needs `templatelinks`. */
  skipTemplateLinks?: boolean;
}

export interface DefinitionDraft {
  definitionId: string;
  packId: string;
  name: string;
  project: string;
  language: string;
  source: DraftSource;
  include: string[];
  exclude: string[];
  categories: DraftCategories | null;
}

export interface CuratedTile {
  topicId: string;
  label: string;
  articles: number;
  draft: DefinitionDraft;
}

export interface PreviewRelated {
  title: string;
  /** Links to it from the topic's articles. */
  links: number;
  /** Links to it from articles across the wiki. */
  wikiLinks: number;
}

export interface PreviewCategory {
  name: string;
  depth: number;
  articles: number;
  subcategories: number;
  hidden: boolean;
  leftOut: boolean;
  /** Why the category may be off the topic, if it looks so. */
  possibleLeak: string | null;
}

export interface DefinitionPreview {
  /** Articles a build would select: the categories' (and related) plus named titles. */
  pages: number;
  categoryPages: number;
  /** PACK-002: articles the related rule adds, already counted in `pages`. */
  related: PreviewRelated[];
  leftOutByTitle: string[];
  namedAdditions: string[];
  /** The definition's own limit; a build stops above it. */
  pageLimit: number;
  manifestSha256: string;
  categories: PreviewCategory[];
  warnings: string[];
  disambiguations: string[];
  redirectsResolved: number;
  redirectsDropped: string[];
  titles: string[];
}

const MAX_LIST = 100_000;

function invalid(): never {
  throw new Error("The Pack Builder sent a definition this app cannot read.");
}
function record(value: unknown): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) invalid();
  return value as Record<string, unknown>;
}
function text(value: unknown): string {
  if (typeof value !== "string") invalid();
  return value;
}
function count(value: unknown): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) invalid();
  return value;
}
function flag(value: unknown): boolean {
  if (typeof value !== "boolean") invalid();
  return value;
}
function texts(value: unknown): string[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > MAX_LIST) invalid();
  return value.map(text);
}
function counts(value: unknown): number[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > MAX_LIST) invalid();
  return value.map(count);
}

function relatedFromNative(value: unknown): DraftRelated | null {
  if (value === undefined || value === null) return null;
  const rule = record(value);
  return {
    minLinks: count(rule.min_links),
    maxPages: count(rule.max_pages),
    maxWikiLinks: rule.max_wiki_links === undefined || rule.max_wiki_links === null ? null : count(rule.max_wiki_links),
    ...skipTemplateLinksFromNative(rule.skip_template_links),
  };
}

function skipTemplateLinksFromNative(value: unknown): { skipTemplateLinks?: true } {
  if (value === undefined || value === false) return {};
  if (value !== true) invalid();
  return { skipTemplateLinks: true };
}

/** Read a saved definition (the native `PackDefinition` JSON). */
export function draftFromDefinition(value: unknown): DefinitionDraft {
  const definition = record(value);
  const source = record(definition.source);
  const raw = definition.categories;
  let categories: DraftCategories | null = null;
  if (raw !== undefined && raw !== null) {
    const topic = record(raw);
    const tables = record(topic.tables);
    categories = {
      roots: texts(topic.roots),
      depth: count(topic.depth),
      pageLimit: count(topic.page_limit),
      includePageIds: counts(topic.include_page_ids),
      excludePageIds: counts(topic.exclude_page_ids),
      excludeCategories: texts(topic.exclude_categories),
      tables: Object.fromEntries(Object.entries(tables).map(([name, digest]) => [name, text(digest)])),
      related: relatedFromNative(topic.related),
    };
  }
  return {
    definitionId: text(definition.definition_id),
    packId: text(definition.pack_id),
    name: text(definition.name),
    project: text(definition.project),
    language: text(definition.language),
    source: {
      generation: text(source.generation),
      inventorySha256: text(source.inventory_sha256),
      member: text(source.member),
      memberSha256: text(source.member_sha256),
    },
    include: texts(definition.include),
    exclude: texts(definition.exclude),
    categories,
  };
}

/**
 * The definition to save, in the native shape and field order. Empty
 * optional lists are left out exactly as the native side writes them, so
 * an unchanged draft saves byte-identical rules.
 */
export function definitionFromDraft(draft: DefinitionDraft): Record<string, unknown> {
  const definition: Record<string, unknown> = {
    schema: 1,
    definition_id: draft.definitionId.trim(),
    pack_id: draft.packId.trim(),
    name: draft.name.trim(),
    project: draft.project.trim(),
    language: draft.language.trim(),
    source: {
      generation: draft.source.generation.trim(),
      inventory_sha256: draft.source.inventorySha256.trim(),
      member: draft.source.member.trim(),
      member_sha256: draft.source.memberSha256.trim(),
    },
    include: cleanTitles(draft.include),
    exclude: cleanTitles(draft.exclude),
  };
  if (draft.categories !== null) {
    const topic = draft.categories;
    const categories: Record<string, unknown> = {
      roots: cleanTitles(topic.roots),
      depth: topic.depth,
      page_limit: topic.pageLimit,
    };
    if (topic.includePageIds.length > 0) categories.include_page_ids = [...topic.includePageIds];
    if (topic.excludePageIds.length > 0) categories.exclude_page_ids = [...topic.excludePageIds];
    const leftOut = cleanTitles(topic.excludeCategories);
    if (leftOut.length > 0) categories.exclude_categories = leftOut;
    // Sorted by name, as the native side keeps them.
    // `pagelinks` is pinned only while a related rule needs it.
    categories.tables = Object.fromEntries(
      Object.entries(topic.tables)
        .filter(([name]) => name !== PAGELINKS || topic.related !== null)
        .filter(([name]) => name !== TEMPLATELINKS || topic.related?.skipTemplateLinks === true)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
    );
    if (topic.related !== null) {
      const rule: Record<string, unknown> = { min_links: topic.related.minLinks, max_pages: topic.related.maxPages };
      if (topic.related.maxWikiLinks !== null) rule.max_wiki_links = topic.related.maxWikiLinks;
      if (topic.related.skipTemplateLinks === true) rule.skip_template_links = true;
      categories.related = rule;
    }
    definition.categories = categories;
  }
  return definition;
}

/** Non-empty trimmed lines, each once, in the order given. */
export function cleanTitles(lines: string[]): string[] {
  const seen = new Set<string>();
  const kept: string[] = [];
  for (const line of lines) {
    const title = line.trim();
    if (title !== "" && !seen.has(title)) {
      seen.add(title);
      kept.push(title);
    }
  }
  return kept;
}

/** A category root as Wikipedia names it: `Category:Title`. */
export function categoryRoot(input: string): string {
  const title = input.trim().replace(/^category:\s*/i, "").replace(/_/g, " ").trim();
  return title === "" ? "" : `Category:${title.charAt(0).toUpperCase()}${title.slice(1)}`;
}

/** Page IDs typed one per line or separated by commas or spaces. */
export function parsePageIds(input: string): number[] | null {
  const parts = input.split(/[\s,]+/).filter((part) => part !== "");
  const ids: number[] = [];
  for (const part of parts) {
    if (!/^\d{1,10}$/.test(part)) return null;
    const id = Number(part);
    if (id < 1 || id > 4_294_967_295) return null;
    if (!ids.includes(id)) ids.push(id);
  }
  return ids;
}

const IDENTIFIER = /^[a-z0-9][a-z0-9_-]{0,63}$/;
const SHA256 = /^[0-9a-f]{64}$/;

/** Problems that would stop the definition from saving, in plain words. */
export function draftProblems(draft: DefinitionDraft): string[] {
  const problems: string[] = [];
  if (!IDENTIFIER.test(draft.definitionId.trim())) problems.push("Definition ID: 1–64 lowercase letters, digits, - or _.");
  if (!IDENTIFIER.test(draft.packId.trim())) problems.push("Pack ID: 1–64 lowercase letters, digits, - or _.");
  const name = draft.name.trim();
  if (name === "" || name.length > 200) problems.push("Name: one line of at most 200 characters.");
  if (!/^[a-z_]{1,28}wiki$/.test(draft.project.trim())) problems.push("Wiki: a Wikipedia database name such as enwiki or simplewiki.");
  if (!/^[a-z-]{1,16}$/.test(draft.language.trim())) problems.push("Language: a language code such as en.");
  if (!/^\d{4}-\d{2}-\d{2}$/.test(draft.source.generation.trim())) problems.push("Dump date: YYYY-MM-DD.");
  if (!SHA256.test(draft.source.inventorySha256.trim()) || !SHA256.test(draft.source.memberSha256.trim())) {
    problems.push("Dump checksums: 64 lowercase hexadecimal digits each.");
  }
  if (!draft.source.member.trim().startsWith(`${draft.project.trim()}-`) || !draft.source.member.trim().endsWith(".xml.bz2")) {
    problems.push("Dump file: the wiki's .xml.bz2 file name.");
  }
  const titles = cleanTitles(draft.include).filter((title) => !cleanTitles(draft.exclude).includes(title));
  const topic = draft.categories;
  if (topic === null) {
    if (titles.length === 0) problems.push("Choose categories or add at least one article.");
  } else {
    const roots = cleanTitles(topic.roots);
    if (roots.length === 0 || roots.length > MAX_ROOTS) problems.push(`Categories: 1 to ${MAX_ROOTS}.`);
    if (!Number.isInteger(topic.depth) || topic.depth < 0 || topic.depth > MAX_DEPTH) problems.push(`Subcategory levels: 0 to ${MAX_DEPTH}.`);
    if (!Number.isInteger(topic.pageLimit) || topic.pageLimit < 1 || topic.pageLimit > MAX_PAGE_LIMIT) {
      problems.push(`Most articles: 1 to ${MAX_PAGE_LIMIT} (one pack's limit).`);
    }
    // `pagelinks` and `templatelinks` are checked with the related rule below.
    const pinned = Object.keys(topic.tables).filter((name) => name !== PAGELINKS && name !== TEMPLATELINKS);
    if (TABLE_NAMES.some((name) => !SHA256.test(topic.tables[name] ?? "")) || pinned.length !== TABLE_NAMES.length) {
      problems.push("Category tables: the SHA-256 of page, linktarget, categorylinks, redirect and page_props.");
    }
    if (topic.related !== null) problems.push(...relatedProblems(topic));
  }
  if (titles.length > MAX_PAGE_LIMIT) problems.push(`Articles to add: at most ${MAX_PAGE_LIMIT}.`);
  return problems;
}

/** The same limits as the builder's `RelatedLinks::valid()`, in plain words. */
export function relatedProblems(topic: DraftCategories): string[] {
  const rule = topic.related;
  if (rule === null) return [];
  const problems: string[] = [];
  if (!Number.isInteger(rule.minLinks) || rule.minLinks < 1 || rule.minLinks > MAX_RELATED_LINKS) {
    problems.push("Related articles: the minimum number of topic articles linking must be 1 to 500.");
  }
  if (!Number.isInteger(rule.maxPages) || rule.maxPages < 1 || rule.maxPages > MAX_PAGE_LIMIT) {
    problems.push(`Related articles: add at most 1 to ${MAX_PAGE_LIMIT} articles.`);
  }
  if (rule.maxWikiLinks !== null && (!Number.isInteger(rule.maxWikiLinks) || rule.maxWikiLinks < 1)) {
    problems.push("Related articles: the wiki-wide link limit for hubs must be at least 1, or empty to keep hubs.");
  }
  if (!SHA256.test(topic.tables[PAGELINKS] ?? "")) {
    problems.push(
      "Related articles need the dump's pagelinks table: enter the SHA-256 of its pagelinks.sql.gz (from the dump's checksums), " +
        "then import it with the other category tables.",
    );
  }
  if (rule.skipTemplateLinks === true && !SHA256.test(topic.tables[TEMPLATELINKS] ?? "")) {
    problems.push(
      "Leaving out navigation-box links needs the dump's templatelinks table: enter the SHA-256 of its templatelinks.sql.gz, " +
        "then import it with the other category tables.",
    );
  }
  return problems;
}

/**
 * Warnings shown while editing, before any preview: following subcategories
 * grows a topic fast and drifts off it.
 */
export function recursionWarnings(draft: DefinitionDraft): string[] {
  const topic = draft.categories;
  if (topic === null) return [];
  const warnings: string[] = [];
  if (topic.depth >= 2) {
    warnings.push(
      `Following ${topic.depth} levels of subcategories can multiply the articles many times over and reach unrelated topics ` +
        "(on Simple English, Physics at 2 levels reaches Calendars and Time zones). Preview before building.",
    );
  } else if (topic.depth === 1) {
    warnings.push("One level of subcategories can bring in loosely related categories, such as TV series or companies. Check the preview.");
  }
  if (topic.roots.length > 1 && topic.depth > 0) {
    warnings.push("Several categories with subcategories often overlap; each article is packed once.");
  }
  return warnings;
}

/** A blank category draft that copies the dump and tables of `base`. */
export function newDraftFrom(base: DefinitionDraft, id: string, name: string): DefinitionDraft {
  return {
    ...base,
    definitionId: id,
    packId: id,
    name,
    include: [],
    exclude: [],
    categories: base.categories === null ? null : { ...base.categories, roots: [], includePageIds: [], excludePageIds: [], excludeCategories: [], related: null },
  };
}

export function parseCuratedTiles(value: unknown): CuratedTile[] {
  if (!Array.isArray(value) || value.length > 100) invalid();
  return value.map((entry) => {
    const tile = record(entry);
    return {
      topicId: text(tile.topicId),
      label: text(tile.label),
      articles: count(tile.articles),
      draft: draftFromDefinition(tile.definition),
    };
  });
}

function relatedPages(value: unknown): PreviewRelated[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > MAX_LIST) invalid();
  return value.map((entry) => {
    const page = record(entry);
    return { title: text(page.title), links: count(page.links), wikiLinks: count(page.wikiLinks) };
  });
}

export function parseDefinitionPreview(value: unknown): DefinitionPreview {
  const preview = record(value);
  if (!Array.isArray(preview.categories) || preview.categories.length > MAX_LIST) invalid();
  return {
    pages: count(preview.pages),
    categoryPages: count(preview.categoryPages),
    related: relatedPages(preview.related),
    leftOutByTitle: texts(preview.leftOutByTitle),
    namedAdditions: texts(preview.namedAdditions),
    pageLimit: count(preview.pageLimit),
    manifestSha256: text(preview.manifestSha256),
    categories: preview.categories.map((entry) => {
      const category = record(entry);
      return {
        name: text(category.name),
        depth: count(category.depth),
        articles: count(category.articles),
        subcategories: count(category.subcategories),
        hidden: flag(category.hidden),
        leftOut: flag(category.leftOut),
        possibleLeak: category.possibleLeak === null || category.possibleLeak === undefined ? null : text(category.possibleLeak),
      };
    }),
    warnings: texts(preview.warnings),
    disambiguations: texts(preview.disambiguations),
    redirectsResolved: count(preview.redirectsResolved),
    redirectsDropped: texts(preview.redirectsDropped),
    titles: texts(preview.titles),
  };
}

/** Categories largest first, hidden ones last. */
export function largestCategories(preview: DefinitionPreview): PreviewCategory[] {
  return [...preview.categories].sort(
    (a, b) => Number(a.hidden) - Number(b.hidden) || b.articles - a.articles || a.name.localeCompare(b.name),
  );
}

/** A preview over the definition's limit, in plain words; null when it fits. */
export function overLimit(preview: DefinitionPreview): string | null {
  if (preview.pages <= preview.pageLimit) return null;
  return `This selects ${preview.pages} articles, more than the ${preview.pageLimit} this definition allows, ` +
    "so a build would stop. Follow fewer subcategory levels, remove a category, or leave some articles out.";
}

/**
 * The resolver's warnings for people: the many "Depth limit reached"
 * lines become one, naming the categories whose subcategories were not
 * followed.
 */
export function groupedWarnings(warnings: string[]): string[] {
  const prefix = "Depth limit reached: ";
  const stopped = warnings.filter((w) => w.startsWith(prefix)).map((w) => w.slice(prefix.length).replace(/^Category:/, ""));
  const rest = warnings.filter((w) => !w.startsWith(prefix));
  if (stopped.length === 0) return rest;
  const named = stopped.length <= 8 ? stopped.join(", ") : `${stopped.slice(0, 8).join(", ")} and ${stopped.length - 8} more`;
  return [`Subcategories not followed (depth limit) in ${stopped.length} ${stopped.length === 1 ? "category" : "categories"}: ${named}.`, ...rest];
}

/** PUI-003: categories that may be off the topic, those adding most first. */
export function possibleLeaks(preview: DefinitionPreview): PreviewCategory[] {
  return preview.categories
    .filter((c) => c.possibleLeak !== null && !c.leftOut && !c.hidden && c.articles > 0)
    .sort((a, b) => b.articles - a.articles || a.name.localeCompare(b.name));
}

/** The draft with `name` left out (once). */
export function leaveOutCategory(draft: DefinitionDraft, name: string): DefinitionDraft {
  const topic = draft.categories;
  if (topic === null || topic.excludeCategories.includes(name)) return draft;
  return { ...draft, categories: { ...topic, excludeCategories: [...topic.excludeCategories, name] } };
}

/** PUI-003: what every pack includes and leaves out, whatever its rules. */
export const PACK_POLICY = [
  "Every image, map, diagram and equation the selected articles show is downloaded, checked and packed, " +
    "so they read the same offline. This cannot be turned off; an article whose images cannot all be fetched stops the build.",
  "Audio and video are not packed. They play online, on demand, when you choose to; nothing is downloaded for them in advance.",
  "Search inside the pack uses its title index. The optional semantic index for chat is built on your device " +
    "from the articles when you use it; it is not part of the pack and is never required.",
] as const;
