//! PACK-004: the pack pipeline behind `wiki-pack build` (and, later, the
//! desktop Pack Builder: both call [`build_pack`]).
//!
//! A [`PackDefinition`] is the reusable, editable product: which articles
//! of which pinned public dump member go into which pack. Building it runs
//! source → selection → exact revisions → images (and maps) → article
//! shard, catalog and media index → verification → `.wpack`, and returns a
//! [`BuildReport`] measured from what was written, never estimated.
//!
//! Search and chat need nothing else from the pack: the catalog is the
//! offline title index, and the apps derive the lexical passages (RAG
//! chunks) and embeddings deterministically from each article's blocks.
//!
//! Sources are public dumps only; Enterprise is never used (SRC-002 holds
//! that path).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::dump_categories::{
    resolve_dump_topic_leaving_out, DumpCategoryTables, DumpTopic, DumpTopicError, TopicProgress,
    TABLE_NAMES,
};
use crate::dump_related::{RelatedLinks, PAGELINKS, TEMPLATELINKS};
use crate::map_render::NaturalEarth;
use crate::osm_extract::OsmSource;
use crate::public_dump_pack::{
    attach_maps, index_dump_pages, render_dump_article, select_dump_pages, write_dump_pack,
    DumpMediaStore, DumpPackError, DumpPackIdentity, MapPlanner, MAX_DUMP_PACK_ARTICLES,
};
use crate::selection::Rules;
use wiki_source::media_download::MediaFileTransport;
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::public_dump::DumpChecksum;
use wiki_store::pack_media::{parse_media_index, MEDIA_INDEX_OBJECT};

/// Version of the definition format this build reads.
pub const DEFINITION_SCHEMA: u32 = 1;
/// A definition file is small: a list of titles and a source.
pub const MAX_DEFINITION_BYTES: u64 = 256 * 1024;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024 * 1024;

/// A reusable pack definition (spec §8, §17): kept separate from the built
/// artifact, and identified by the SHA-256 of its canonical form, which the
/// pack's provenance records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackDefinition {
    pub schema: u32,
    /// Stable identifier of this definition, kept across rebuilds.
    pub definition_id: String,
    /// Identifier of the packs built from it.
    pub pack_id: String,
    /// Name shown to people.
    pub name: String,
    /// Wikimedia project, e.g. `enwiki`.
    pub project: String,
    /// Article language, e.g. `en`.
    pub language: String,
    pub source: DumpSource,
    /// Article titles to include (redirects resolve to their target).
    #[serde(default)]
    pub include: Vec<String>,
    /// Titles to leave out even if included.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// PACK-002: articles selected from category roots in the dump's
    /// category tables, in addition to `include`. Absent from definitions
    /// that do not use it, so their hash is unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub categories: Option<CategoryTopic>,
    /// Reduced images: rasters wider than this many pixels are packed as
    /// Wikimedia's rendering at this width, one of
    /// `wiki_source::online_requests::OFFLINE_IMAGE_WIDTHS`. Absent means the
    /// usual 1280, so older definitions keep their hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_width: Option<u32>,
}

/// Category roots resolved against the same dump generation's SQL tables
/// (`page`, `linktarget`, `categorylinks`, `redirect`, `page_props`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryTopic {
    /// `Category:Title` roots.
    pub roots: Vec<String>,
    /// Subcategory levels followed below each root (0: the roots only).
    pub depth: usize,
    /// Most articles the categories may select.
    pub page_limit: usize,
    /// Page IDs added whatever their categories.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_page_ids: Vec<u64>,
    /// Page IDs left out even when their categories select them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_page_ids: Vec<u64>,
    /// PUI-003: categories left out: never expanded, their articles not
    /// taken unless another category lists them too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_categories: Vec<String>,
    /// SHA-256 of each table file, by table name.
    pub tables: BTreeMap<String, String>,
    /// PACK-002: also add the articles most linked from the selected ones
    /// (from the `pagelinks` table, whose SHA-256 `tables` then gives too;
    /// with `skip_template_links`, also `templatelinks`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<RelatedLinks>,
}

/// Most subcategory levels a definition may follow.
pub const MAX_TOPIC_DEPTH: usize = 10;

impl CategoryTopic {
    /// The resolver rules this topic stands for.
    pub fn rules(&self) -> Rules {
        Rules {
            roots: self.roots.clone(),
            include: self.include_page_ids.clone(),
            exclude: self.exclude_page_ids.clone(),
            depth_limit: self.depth,
            page_limit: self.page_limit,
        }
    }

    /// The table files, beside the dump member in `dir`.
    pub fn tables_in(dir: &Path, project: &str, generation: &str) -> DumpCategoryTables {
        DumpCategoryTables::in_dir(dir, project, &generation.replace('-', ""))
    }

    /// The names of the tables this topic reads: the five category tables,
    /// `pagelinks` with a related-articles rule, and `templatelinks` when
    /// that rule skips template links.
    pub fn table_names(&self) -> Vec<&'static str> {
        let mut names = TABLE_NAMES.to_vec();
        if self.related.is_some() {
            names.push(PAGELINKS.name);
        }
        if self.related.is_some_and(|rule| rule.skip_template_links) {
            names.push(TEMPLATELINKS.name);
        }
        names
    }

    /// Resolve this topic against its tables in `dir`, checking each table
    /// against its pinned SHA-256, and apply the related-articles rule.
    /// `rules` are normally [`Self::rules`]; a preview may raise the limit.
    pub fn resolve(
        &self,
        rules: &Rules,
        dir: &Path,
        project: &str,
        generation: &str,
        progress: &mut dyn FnMut(TopicProgress),
    ) -> Result<DumpTopic, TopicResolveError> {
        let tables = Self::tables_in(dir, project, generation);
        let resolved =
            resolve_dump_topic_leaving_out(&tables, rules, &self.exclude_categories, progress)
                .map_err(TopicResolveError::Resolve)?;
        for (name, found) in TABLE_NAMES.iter().zip(&resolved.table_sha256) {
            if self.tables.get(*name) != Some(found) {
                return Err(TopicResolveError::Changed(name, found.clone()));
            }
        }
        let Some(rule) = &self.related else {
            return Ok(resolved);
        };
        let pagelinks =
            DumpCategoryTables::pagelinks_in(dir, project, &generation.replace('-', ""));
        let templatelinks =
            DumpCategoryTables::templatelinks_in(dir, project, &generation.replace('-', ""));
        let resolved = resolved
            .with_related(
                &tables,
                &pagelinks,
                &templatelinks,
                &rules.exclude,
                rule,
                progress,
            )
            .map_err(TopicResolveError::Resolve)?;
        let found = resolved.pagelinks_sha256.clone().unwrap_or_default();
        if self.tables.get(PAGELINKS.name) != Some(&found) {
            return Err(TopicResolveError::Changed(PAGELINKS.name, found));
        }
        if rule.skip_template_links {
            let found = resolved.templatelinks_sha256.clone().unwrap_or_default();
            if self.tables.get(TEMPLATELINKS.name) != Some(&found) {
                return Err(TopicResolveError::Changed(TEMPLATELINKS.name, found));
            }
        }
        Ok(resolved)
    }
}

/// Why [`CategoryTopic::resolve`] failed.
#[derive(Debug)]
pub enum TopicResolveError {
    Resolve(DumpTopicError),
    /// A table's SHA-256 is not the one the definition pins.
    Changed(&'static str, String),
}

impl std::fmt::Display for TopicResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Resolve(error) => error.fmt(f),
            Self::Changed(name, found) => {
                write!(
                    f,
                    "the {name} table has SHA-256 {found}, not the definition's"
                )
            }
        }
    }
}

impl std::error::Error for TopicResolveError {}

/// One checksum-pinned public dump member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DumpSource {
    /// Dump generation date, `YYYY-MM-DD`.
    pub generation: String,
    /// SHA-256 of the generation's `SHA256SUMS` inventory.
    pub inventory_sha256: String,
    /// File name of the `pages-articles` member, `*.xml.bz2`.
    pub member: String,
    pub member_sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DefinitionError {
    TooLarge,
    Malformed(String),
    UnsupportedSchema(u32),
    Invalid(&'static str),
}

impl std::fmt::Display for DefinitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(
                f,
                "the definition is larger than {MAX_DEFINITION_BYTES} bytes"
            ),
            Self::Malformed(why) => write!(f, "the definition is not valid JSON: {why}"),
            Self::UnsupportedSchema(found) => write!(
                f,
                "definition schema {found} is not supported (this build reads {DEFINITION_SCHEMA})"
            ),
            Self::Invalid(why) => write!(f, "invalid definition: {why}"),
        }
    }
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && value.as_bytes()[0].is_ascii_alphanumeric()
}

fn sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn generation_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

/// Wikipedia's title normalisation for matching: spaces for underscores and
/// a capital first letter.
pub(crate) fn title_key(title: &str) -> String {
    let title = title.trim().replace('_', " ");
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl PackDefinition {
    /// Read and check a definition file's bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, DefinitionError> {
        if bytes.len() as u64 > MAX_DEFINITION_BYTES {
            return Err(DefinitionError::TooLarge);
        }
        let definition: Self =
            serde_json::from_slice(bytes).map_err(|e| DefinitionError::Malformed(e.to_string()))?;
        definition.validate()?;
        Ok(definition)
    }

    /// Read a definition file.
    pub fn read(path: &Path) -> Result<Self, String> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|file| file.take(MAX_DEFINITION_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|e| format!("definition {}: {e}", path.display()))?;
        Self::parse(&bytes).map_err(|e| e.to_string())
    }

    pub fn validate(&self) -> Result<(), DefinitionError> {
        use DefinitionError::Invalid;
        if self.schema != DEFINITION_SCHEMA {
            return Err(DefinitionError::UnsupportedSchema(self.schema));
        }
        if !identifier(&self.definition_id) {
            return Err(Invalid(
                "definition_id must be 1-64 lowercase letters, digits, - or _",
            ));
        }
        if !identifier(&self.pack_id) {
            return Err(Invalid(
                "pack_id must be 1-64 lowercase letters, digits, - or _",
            ));
        }
        if self.name.trim().is_empty() || self.name.len() > 200 || self.name.contains('\n') {
            return Err(Invalid("name must be one line of at most 200 bytes"));
        }
        if !self.project.ends_with("wiki")
            || self.project.len() > 32
            || !self
                .project
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return Err(Invalid(
                "project must be a Wikipedia database name, e.g. enwiki",
            ));
        }
        if self.language.is_empty()
            || self.language.len() > 16
            || !self
                .language
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            return Err(Invalid("language must be a language code, e.g. en"));
        }
        let source = &self.source;
        if !generation_date(&source.generation) {
            return Err(Invalid("source.generation must be YYYY-MM-DD"));
        }
        if !sha256_hex(&source.inventory_sha256) || !sha256_hex(&source.member_sha256) {
            return Err(Invalid("source digests must be 64 lowercase hex digits"));
        }
        if !source.member.ends_with(".xml.bz2")
            || source.member.contains(['/', '\\'])
            || source.member.starts_with('.')
            || !source.member.starts_with(&format!("{}-", self.project))
        {
            return Err(Invalid(
                "source.member must be the project's .xml.bz2 dump file name",
            ));
        }
        if let Some(topic) = &self.categories {
            if topic.roots.is_empty() || topic.roots.len() > 64 {
                return Err(Invalid("categories.roots must name 1 to 64 categories"));
            }
            if topic
                .roots
                .iter()
                .any(|root| root.trim().is_empty() || root.len() > 255 || root.contains('\n'))
            {
                return Err(Invalid(
                    "category roots must be non-empty single lines of at most 255 bytes",
                ));
            }
            if topic.exclude_categories.len() > 256
                || topic
                    .exclude_categories
                    .iter()
                    .any(|name| name.trim().is_empty() || name.len() > 255 || name.contains('\n'))
            {
                return Err(Invalid(
                    "categories to leave out must be at most 256 single lines of at most 255 bytes",
                ));
            }
            if topic.depth > MAX_TOPIC_DEPTH {
                return Err(Invalid("categories.depth must be at most 10"));
            }
            if topic.page_limit == 0 || topic.page_limit > MAX_DUMP_PACK_ARTICLES {
                return Err(Invalid("categories.page_limit must be 1 to 500"));
            }
            if topic.include_page_ids.len() + topic.exclude_page_ids.len() > 10_000
                || topic
                    .include_page_ids
                    .iter()
                    .chain(&topic.exclude_page_ids)
                    .any(|id| *id == 0 || *id > u64::from(u32::MAX))
            {
                return Err(Invalid("category page IDs must be 1 to 4294967295"));
            }
            let names = topic.table_names();
            if topic.tables.len() != names.len()
                || names.iter().any(|name| {
                    !topic
                        .tables
                        .get(*name)
                        .is_some_and(|digest| sha256_hex(digest))
                })
            {
                return Err(Invalid(
                    "categories.tables must give the SHA-256 of page, linktarget, categorylinks, redirect and page_props, of pagelinks exactly when related articles are added, and of templatelinks exactly when they skip template links",
                ));
            }
            if topic.related.is_some_and(|rule| !rule.valid()) {
                return Err(Invalid(
                    "categories.related needs min_links 1 to 500 and max_pages 1 to 500",
                ));
            }
        }
        if self.image_width.is_some_and(|width| {
            !wiki_source::online_requests::OFFLINE_IMAGE_WIDTHS.contains(&width)
        }) {
            return Err(Invalid("image_width must be 330, 500, 960 or 1280"));
        }
        let titles = self.titles();
        if titles.is_empty() && self.categories.is_none() {
            return Err(Invalid(
                "include must name at least one article that is not excluded",
            ));
        }
        if titles.len() > MAX_DUMP_PACK_ARTICLES {
            return Err(Invalid("too many articles for one pack"));
        }
        if self
            .include
            .iter()
            .chain(&self.exclude)
            .any(|title| title.trim().is_empty() || title.len() > 255 || title.contains('\n'))
        {
            return Err(Invalid(
                "titles must be non-empty single lines of at most 255 bytes",
            ));
        }
        Ok(())
    }

    /// The titles to select: included, minus excluded, each once, sorted.
    pub fn titles(&self) -> Vec<String> {
        let excluded: BTreeSet<String> = self.exclude.iter().map(|t| title_key(t)).collect();
        self.include
            .iter()
            .map(|t| title_key(t))
            .filter(|key| !key.is_empty() && !excluded.contains(key))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// The canonical form: this definition as compact JSON in field order.
    /// Formatting of the file does not change it.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a definition always serializes")
    }

    /// SHA-256 of [`Self::canonical_bytes`], recorded in the pack.
    pub fn sha256(&self) -> String {
        format!("{:x}", Sha256::digest(self.canonical_bytes()))
    }

    /// UPD-003: this definition pinned to a newer dump generation of the
    /// same project. Everything the user chose (name, titles in and out,
    /// category roots, depth, limits, page IDs and categories left out) is
    /// kept; only the source pin and, for a category definition, the
    /// tables' digests change. The pack is renamed for the new generation
    /// (`<name>-<YYYYMMDD>`), so it installs beside the earlier one.
    pub fn rebased(
        &self,
        source: DumpSource,
        tables: Option<BTreeMap<String, String>>,
    ) -> Result<Self, DefinitionError> {
        use DefinitionError::Invalid;
        if source.generation <= self.source.generation {
            return Err(Invalid("the new dump must be newer than the one pinned"));
        }
        let mut rebased = self.clone();
        rebased.pack_id = rebuilt_pack_id(&self.pack_id, &source.generation)
            .ok_or(Invalid("the pack name is too long to add the new date"))?;
        rebased.source = source;
        match (&mut rebased.categories, tables) {
            (Some(topic), Some(tables)) => topic.tables = tables,
            (Some(_), None) => {
                return Err(Invalid(
                    "a category definition needs the new generation's tables",
                ))
            }
            (None, Some(_)) => return Err(Invalid("this definition does not choose by category")),
            (None, None) => {}
        }
        rebased.validate()?;
        Ok(rebased)
    }
}

/// `science` or `science-20261001` built from generation `2026-11-01`
/// becomes `science-20261101`. `None` if that is longer than 64 bytes.
pub fn rebuilt_pack_id(pack_id: &str, generation: &str) -> Option<String> {
    let base = match pack_id.rsplit_once('-') {
        Some((base, date)) if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => pack_id,
    };
    let id = format!("{base}-{}", generation.replace('-', ""));
    identifier(&id).then_some(id)
}

/// What the build is doing now, for progress display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildProgress {
    /// Resolving the definition's categories: reading one table.
    ResolvingTopic { table: &'static str, pass: usize },
    /// Reading and checking the dump member: sent when reading starts and
    /// again every [`SOURCE_PROGRESS_STEP`] bytes read, so a long read
    /// still shows (and records) progress.
    ReadingSource {
        compressed_bytes: u64,
        read_bytes: u64,
    },
    /// Rendering one article and fetching its images (1-based).
    Article {
        done: usize,
        total: usize,
        title: String,
        /// Bytes downloaded so far in this run (PUI-004).
        downloaded_bytes: u64,
    },
    /// Drawing interactive maps.
    Maps,
    /// Writing and verifying the pack.
    Writing,
}

/// How often reading the dump member reports progress, in compressed bytes.
pub const SOURCE_PROGRESS_STEP: u64 = 16 * 1024 * 1024;

/// Reports how much of the dump member was read.
struct ReadProgress<'a, R> {
    inner: R,
    total: u64,
    read: u64,
    reported: u64,
    progress: &'a mut dyn FnMut(BuildProgress),
}

impl<R: std::io::Read> std::io::Read for ReadProgress<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        if self.read - self.reported >= SOURCE_PROGRESS_STEP {
            self.reported = self.read;
            (self.progress)(BuildProgress::ReadingSource {
                compressed_bytes: self.total,
                read_bytes: self.read,
            });
        }
        Ok(n)
    }
}

/// Sizes and counts measured from the build (spec §17 "Estimate"; nothing
/// here is a guess).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildReport {
    pub pack_id: String,
    pub definition_id: String,
    pub definition_sha256: String,
    /// Articles the definition's categories selected (PACK-002).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_pages: Option<usize>,
    /// SHA-256 of the categories' page-ID manifest (PACK-002).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_manifest_sha256: Option<String>,
    pub project: String,
    pub generation: String,
    pub articles: usize,
    /// Images the articles show, counting one shown by two articles twice.
    pub image_references: usize,
    /// Distinct image files in the pack.
    pub images: usize,
    /// The dump member read (already on disk).
    pub source_bytes: u64,
    /// Bytes downloaded during the build (rendered articles, image data).
    pub downloaded_bytes: u64,
    /// The article shard.
    pub article_bytes: u64,
    /// The distinct image files.
    pub media_bytes: u64,
    /// The catalog (offline title index) and the media index.
    pub index_bytes: u64,
    /// The `.wpack` file: what someone downloads or copies. For a build
    /// job, the whole current-format set it offers (REM-002).
    pub pack_bytes: u64,
    /// What the pack occupies once installed, before sharing images with
    /// other packs. A build job and `wiki-pack build` replace the first
    /// figure (the size of the build's own work tree) with one measured by
    /// installing the finished set into a scratch library
    /// ([`crate::build_output::installed_bytes`]).
    pub installed_bytes: u64,
    /// Bytes saved by storing an image shown by several articles once.
    pub deduplicated_bytes: u64,
    /// Maps drawn offline, and notes on maps left online-only.
    pub maps_drawn: usize,
    pub notices: Vec<String>,
}

/// Counts the bytes a transport returns.
struct Counting<'a, T> {
    inner: &'a mut T,
    bytes: u64,
}

impl<T: MediaWikiTransport> MediaWikiTransport for Counting<'_, T> {
    type Error = T::Error;
    fn get(&mut self, url: &str, max_bytes: usize) -> Result<Vec<u8>, Self::Error> {
        let body = self.inner.get(url, max_bytes)?;
        self.bytes += body.len() as u64;
        Ok(body)
    }
}

impl<T: MediaFileTransport> MediaFileTransport for Counting<'_, T> {
    type Error = T::Error;
    fn get_media(
        &mut self,
        url: &str,
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Self::Error> {
        let body = self.inner.get_media(url, accept, max_bytes)?;
        self.bytes += body.len() as u64;
        Ok(body)
    }

    fn is_too_large(error: &Self::Error) -> bool {
        T::is_too_large(error)
    }

    fn is_refused(error: &Self::Error) -> bool {
        T::is_refused(error)
    }
}

/// Optional offline maps (PACK-003): the Natural Earth base map and any
/// OpenStreetMap extracts. Without a base map, maps stay online-only notes.
#[derive(Default)]
pub struct MapSources<'a> {
    pub base: Option<&'a NaturalEarth>,
    pub extracts: Vec<&'a dyn OsmSource>,
}

fn file_bytes(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |m| m.len())
}

fn tree_bytes(path: &Path) -> u64 {
    fs::read_dir(path).map_or(0, |entries| {
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(kind) if kind.is_dir() => tree_bytes(&entry.path()),
                _ => file_bytes(&entry.path()),
            })
            .sum()
    })
}

/// How a long build can be stopped and resumed (PACK-006).
pub struct BuildControl<'a> {
    /// A persistent image directory: downloads verified by an earlier
    /// attempt are reused, and it is kept afterwards. Without one, images
    /// wait in `<work_dir>-images`, which must not exist, and are removed.
    pub image_cache: Option<&'a Path>,
    /// A persistent resume directory (PACK-005): the dump member's selection
    /// and each finished article are kept there, so a later attempt skips
    /// decoding the member (after checking its SHA-256 again) and the
    /// articles it already rendered. Used with `image_cache`, which holds
    /// those articles' images.
    pub resume: Option<&'a Path>,
    /// Asked between steps; `true` stops the build with
    /// [`DumpPackError::Cancelled`].
    pub cancelled: &'a dyn Fn() -> bool,
    /// Leave out, and list in the report, up to [`MAX_LEFT_OUT_ARTICLES`]
    /// requested articles that cannot be packed: titles the dump member
    /// does not hold as articles, and articles whose pinned revision is no
    /// longer on the wiki (deleted since the dump) or whose text has been
    /// hidden there since. Without it, any of these stops the build. Build jobs set it (PACK-005, the owner's choice,
    /// 2026-12-06).
    pub leave_out_unavailable: bool,
}

/// Most requested articles one pack may leave out as unavailable
/// ([`BuildControl::leave_out_unavailable`]); more suggests something other
/// than a few pages missing or deleted, and stops the build.
pub const MAX_LEFT_OUT_ARTICLES: usize = 10;

impl Default for BuildControl<'_> {
    fn default() -> Self {
        Self {
            image_cache: None,
            resume: None,
            cancelled: &|| false,
            leave_out_unavailable: false,
        }
    }
}

/// Build `definition` from the dump member at `member` into `output`.
///
/// `work_dir` (the pack tree) and `output` must not exist; images wait in
/// `<work_dir>-images` while the build runs and are removed afterwards. On
/// any failure the output is removed. The finished `.wpack` is verified
/// again before the report is returned.
pub fn build_pack<T>(
    definition: &PackDefinition,
    member: &Path,
    work_dir: &Path,
    output: &Path,
    transport: &mut T,
    maps: &MapSources<'_>,
    progress: &mut dyn FnMut(BuildProgress),
) -> Result<BuildReport, DumpPackError>
where
    T: MediaWikiTransport + MediaFileTransport,
    <T as MediaWikiTransport>::Error: std::fmt::Debug,
    <T as MediaFileTransport>::Error: std::fmt::Debug,
{
    build_pack_with(
        definition,
        member,
        work_dir,
        output,
        transport,
        maps,
        progress,
        &BuildControl::default(),
    )
}

/// [`build_pack`] with a persistent image cache and cancellation.
#[allow(clippy::too_many_arguments)]
pub fn build_pack_with<T>(
    definition: &PackDefinition,
    member: &Path,
    work_dir: &Path,
    output: &Path,
    transport: &mut T,
    maps: &MapSources<'_>,
    progress: &mut dyn FnMut(BuildProgress),
    control: &BuildControl<'_>,
) -> Result<BuildReport, DumpPackError>
where
    T: MediaWikiTransport + MediaFileTransport,
    <T as MediaWikiTransport>::Error: std::fmt::Debug,
    <T as MediaFileTransport>::Error: std::fmt::Debug,
{
    let write = |reason: String| DumpPackError::Write(reason);
    definition
        .validate()
        .map_err(|e| DumpPackError::InvalidRequest(e.to_string()))?;
    if member.file_name().and_then(|n| n.to_str()) != Some(definition.source.member.as_str()) {
        return Err(DumpPackError::InvalidRequest(format!(
            "the dump member must be named {}",
            definition.source.member
        )));
    }
    if maps.base.is_none() && !maps.extracts.is_empty() {
        return Err(DumpPackError::InvalidRequest(
            "OpenStreetMap extracts need the Natural Earth base map".into(),
        ));
    }
    let image_dir = control.image_cache.map_or_else(
        || PathBuf::from(format!("{}-images", work_dir.display())),
        Path::to_owned,
    );
    let stop = || {
        if (control.cancelled)() {
            Err(DumpPackError::Cancelled)
        } else {
            Ok(())
        }
    };
    if work_dir.exists() || output.exists() || (control.image_cache.is_none() && image_dir.exists())
    {
        return Err(DumpPackError::InvalidRequest(format!(
            "{}, {} and {} must not exist yet",
            work_dir.display(),
            image_dir.display(),
            output.display()
        )));
    }

    // PACK-002: the categories' articles join the included titles before
    // the dump is read; nothing is fetched until the selection is final.
    let mut titles = definition.titles();
    let mut topic_pages = None;
    let mut topic_manifest_sha256 = None;
    if let Some(topic) = &definition.categories {
        let dir = member.parent().unwrap_or(Path::new("."));
        let resolved = topic
            .resolve(
                &topic.rules(),
                dir,
                &definition.project,
                &definition.source.generation,
                &mut |step| {
                    let TopicProgress::Reading { table, pass } = step;
                    progress(BuildProgress::ResolvingTopic { table, pass });
                },
            )
            .map_err(|e| match e {
                TopicResolveError::Resolve(e) => DumpPackError::Dump(format!("categories: {e}")),
                changed => DumpPackError::Dump(changed.to_string()),
            })?;
        let excluded: BTreeSet<String> = definition.exclude.iter().map(|t| title_key(t)).collect();
        let mut all: BTreeSet<String> = titles.into_iter().collect();
        all.extend(
            resolved
                .titles
                .values()
                .map(|t| title_key(t))
                .filter(|key| !excluded.contains(key)),
        );
        if all.len() > MAX_DUMP_PACK_ARTICLES {
            return Err(DumpPackError::InvalidRequest(format!(
                "the definition selects {} articles; one pack holds at most {MAX_DUMP_PACK_ARTICLES}. \
                 Follow fewer subcategory levels or leave some out.",
                all.len()
            )));
        }
        titles = all.into_iter().collect();
        topic_pages = Some(resolved.page_ids.len());
        topic_manifest_sha256 = Some(resolved.manifest_sha256());
    }
    stop()?;

    let source_bytes = fs::metadata(member)
        .map_err(|e| DumpPackError::Dump(e.to_string()))?
        .len();
    let resume = control.resume.filter(|_| control.image_cache.is_some());
    let titles_sha256 = resume::titles_sha256(&definition.project, &titles);
    let leave_out = control.leave_out_unavailable;
    let saved = match resume {
        Some(dir) => resume::saved_selection(dir, definition, &titles_sha256, member, progress)?,
        None => None,
    }
    // A selection that left titles out is used only by a build that may.
    .filter(|(_, not_in_dump)| leave_out || not_in_dump.is_empty());
    let (selected, not_in_dump) = match saved {
        Some(saved) => saved,
        None => {
            let file = File::open(member).map_err(|e| DumpPackError::Dump(e.to_string()))?;
            let source_bytes = file
                .metadata()
                .map_err(|e| DumpPackError::Dump(e.to_string()))?
                .len();
            progress(BuildProgress::ReadingSource {
                compressed_bytes: source_bytes,
                read_bytes: 0,
            });
            let input = BufReader::new(ReadProgress {
                inner: file,
                total: source_bytes,
                read: 0,
                reported: 0,
                progress: &mut *progress,
            });
            let member = DumpChecksum {
                relative_path: definition.source.member.clone(),
                sha256: definition.source.member_sha256.clone(),
            };
            let chosen = if leave_out {
                index_dump_pages(
                    input,
                    &member,
                    &definition.project,
                    source_bytes.max(1),
                    MAX_DECODED_BYTES,
                )?
                .select_available(&titles, MAX_LEFT_OUT_ARTICLES)?
            } else {
                let selected = select_dump_pages(
                    input,
                    &member,
                    &definition.project,
                    &titles,
                    source_bytes.max(1),
                    MAX_DECODED_BYTES,
                )?;
                (selected, Vec::new())
            };
            if let Some(dir) = resume {
                resume::save_selection(dir, definition, &titles_sha256, &chosen.0, &chosen.1)?;
            }
            chosen
        }
    };

    stop()?;
    let mut media = match control.image_cache {
        Some(dir) => DumpMediaStore::open_cache(dir)?,
        None => DumpMediaStore::create(&image_dir)?,
    };
    if let Some(width) = definition.image_width {
        media.set_image_width(width)?;
    }
    let result = (|| {
        let mut counting = Counting {
            inner: transport,
            bytes: 0,
        };
        let mut planner = maps.base.map(|_| MapPlanner::default());
        let mut articles = Vec::with_capacity(selected.len());
        let mut deleted = Vec::new();
        let mut hidden = Vec::new();
        let mut recreated = Vec::new();
        let mut empty = Vec::new();
        // Articles kept by an earlier attempt are reused only without maps,
        // whose planning needs every article's render.
        let reuse = resume.filter(|_| planner.is_none());
        for (index, selection) in selected.iter().enumerate() {
            stop()?;
            progress(BuildProgress::Article {
                done: index + 1,
                total: selected.len(),
                title: selection.page.title.clone(),
                downloaded_bytes: counting.bytes,
            });
            if let Some((article, notices)) =
                reuse.and_then(|dir| resume::saved_article(dir, selection, &media))
            {
                media.restore_notices(notices);
                articles.push(article);
                continue;
            }
            let mark = media.notice_mark();
            let article = match render_dump_article(
                &mut counting,
                &definition.project,
                &definition.language,
                selection,
                &mut media,
                planner.as_mut(),
            ) {
                Err(DumpPackError::RevisionGone(title))
                    if leave_out
                        && not_in_dump.len()
                            + deleted.len()
                            + hidden.len()
                            + recreated.len()
                            + empty.len()
                            < MAX_LEFT_OUT_ARTICLES =>
                {
                    deleted.push(title);
                    continue;
                }
                Err(DumpPackError::RevisionHidden(title))
                    if leave_out
                        && not_in_dump.len()
                            + deleted.len()
                            + hidden.len()
                            + recreated.len()
                            + empty.len()
                            < MAX_LEFT_OUT_ARTICLES =>
                {
                    hidden.push(title);
                    continue;
                }
                Err(DumpPackError::RevisionChanged(title))
                    if leave_out
                        && not_in_dump.len()
                            + deleted.len()
                            + hidden.len()
                            + recreated.len()
                            + empty.len()
                            < MAX_LEFT_OUT_ARTICLES =>
                {
                    recreated.push(title);
                    continue;
                }
                Err(DumpPackError::EmptyRender(title))
                    if leave_out
                        && not_in_dump.len()
                            + deleted.len()
                            + hidden.len()
                            + recreated.len()
                            + empty.len()
                            < MAX_LEFT_OUT_ARTICLES =>
                {
                    empty.push(title);
                    continue;
                }
                rendered => rendered?,
            };
            if let Some(dir) = reuse {
                resume::save_article(dir, &article, &media.notices_since(mark))?;
            }
            articles.push(article);
        }
        if let (Some(planner), Some(base)) = (planner, maps.base) {
            progress(BuildProgress::Maps);
            let mut drawn = planner.draw(base, &maps.extracts, &mut media)?;
            for article in &mut articles {
                if let Some(found) =
                    drawn.remove(&(article.key.project.clone(), article.key.page_id))
                {
                    attach_maps(article, found)?;
                }
            }
        }
        // Maps left undrawn (no map data, or no base map given) are
        // recorded as accepted omissions (REM-014.2).
        for article in &mut articles {
            crate::public_dump_pack::record_undrawn_maps(article)?;
        }

        stop()?;
        progress(BuildProgress::Writing);
        let definition_sha256 = definition.sha256();
        let identity = DumpPackIdentity {
            pack_id: &definition.pack_id,
            project: &definition.project,
            generation: &definition.source.generation,
            inventory_sha256: &definition.source.inventory_sha256,
            definition_sha256: &definition_sha256,
            definition_id: &definition.definition_id,
        };
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output)
            .map_err(|e| write(format!("output: {e}")))?;
        write_dump_pack(&articles, &media, &identity, work_dir, &mut out)?;
        out.sync_all().map_err(|e| write(e.to_string()))?;
        drop(out);

        // Check the artifact as an installer would, then measure it.
        let pack = fs::read(output).map_err(|e| write(e.to_string()))?;
        wiki_pack_format::container::verify_container(&mut Cursor::new(&pack))
            .map_err(|e| write(format!("the written pack does not verify: {e:?}")))?;
        let image_references = articles.iter().map(|a| a.media.len()).sum();
        let (images, media_bytes, referenced_bytes) = measure_images(work_dir, &articles)?;
        let index_bytes = file_bytes(&work_dir.join("catalog.sqlite"))
            + file_bytes(&work_dir.join(MEDIA_INDEX_OBJECT));
        let mut notices: Vec<String> = not_in_dump
            .iter()
            .map(|title| format!("{title}: article left out: not in the dump"))
            .chain(deleted.iter().map(|title| {
                format!("{title}: article left out: deleted from the wiki since the dump")
            }))
            .chain(hidden.iter().map(|title| {
                format!("{title}: article left out: its text was hidden on the wiki since the dump")
            }))
            .chain(recreated.iter().map(|title| {
                format!("{title}: article left out: re-created on the wiki since the dump")
            }))
            .chain(empty.iter().map(|title| {
                format!("{title}: article left out: it renders with no readable text")
            }))
            .collect();
        // Owner decision 7a: the dump held an older page under the same title.
        notices.extend(
            selected
                .iter()
                .filter(|selection| !selection.passed_over.is_empty())
                .map(|selection| {
                    let older: Vec<String> = selection
                        .passed_over
                        .iter()
                        .map(u64::to_string)
                        .collect();
                    format!(
                        "{}: kept the newer page {}; the dump also held page {} under this title, passed over",
                        selection.page.title,
                        selection.page.page_id,
                        older.join(", ")
                    )
                }),
        );
        notices.extend(
            media
                .map_notices()
                .iter()
                .map(|(title, why)| format!("{title}: {why}")),
        );
        notices.extend(media.original_fallbacks().iter().map(|(file, why)| {
            format!("{file}: kept as its original; Wikimedia could not serve its rendering ({why})")
        }));
        notices.extend(
            media
                .images_left_out()
                .iter()
                .map(|(title, file)| format!("{title}: {file} left out: no licence stated")),
        );
        notices.extend(
            media
                .too_large_left_out()
                .iter()
                .map(|(title, file)| format!("{title}: {file} left out: too large to download")),
        );
        notices.extend(media.unrendered_left_out().iter().map(|(title, file)| {
            format!(
                "{title}: {file} left out: Wikimedia could not render it, and its original could not be packed"
            )
        }));
        notices.extend(media.unverified_left_out().iter().map(|(title, file)| {
            format!(
                "{title}: {file} left out: its file did not match the size and SHA-1 the wiki states"
            )
        }));
        notices.extend(media.renamed_since_dump().iter().map(|(then, now)| {
            format!("{then}: renamed since the dump to \"{now}\"; packed under its dump title")
        }));
        notices.extend(
            media
                .svg_fallbacks()
                .iter()
                .map(|(file, why)| svg_fallback_notice(file, why, media.image_width())),
        );
        Ok(BuildReport {
            pack_id: definition.pack_id.clone(),
            definition_id: definition.definition_id.clone(),
            definition_sha256,
            topic_pages,
            topic_manifest_sha256,
            project: definition.project.clone(),
            generation: definition.source.generation.clone(),
            articles: articles.len(),
            image_references,
            images,
            source_bytes,
            downloaded_bytes: counting.bytes,
            article_bytes: file_bytes(&work_dir.join("articles.shard")),
            media_bytes,
            index_bytes,
            pack_bytes: pack.len() as u64,
            installed_bytes: tree_bytes(work_dir),
            deduplicated_bytes: referenced_bytes.saturating_sub(media_bytes),
            maps_drawn: media.maps_drawn(),
            notices,
        })
    })();
    if control.image_cache.is_none() {
        let _ = fs::remove_dir_all(media.path());
    }
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

/// Distinct images, their bytes, and the bytes all references would take
/// if each article stored its own copies.
fn measure_images(
    work_dir: &Path,
    articles: &[wiki_model::Article],
) -> Result<(usize, u64, u64), DumpPackError> {
    let index_path = work_dir.join(MEDIA_INDEX_OBJECT);
    if !index_path.exists() {
        return Ok((0, 0, 0));
    }
    let bytes = fs::read(&index_path).map_err(|e| DumpPackError::Write(e.to_string()))?;
    let index = parse_media_index(&bytes).map_err(|e| DumpPackError::Write(format!("{e:?}")))?;
    let size = |digest: &str| {
        index
            .iter()
            .find(|image| image.sha256 == digest)
            .map_or(0, |image| image.bytes)
    };
    let distinct = index.iter().map(|image| image.bytes).sum();
    let referenced = articles
        .iter()
        .map(|article| {
            // An article showing one image twice stores it once anyway.
            let mine: BTreeSet<&str> = article
                .media
                .iter()
                .filter_map(|asset| asset.sha256.as_deref())
                .collect();
            mine.into_iter().map(size).sum::<u64>()
        })
        .sum();
    Ok((index.len(), distinct, referenced))
}

/// Decode the dump member once for several definitions that share it, and
/// keep each one's selection in its resume directory, as its own first
/// attempt would have (PACK-005). Their builds then only hash the member
/// again. Each pair is a definition and its `BuildControl::resume`
/// directory. Definitions with categories resolve their own titles and are
/// refused.
pub fn preselect_member(
    definitions: &[(&PackDefinition, &Path)],
    member: &Path,
    leave_out_unavailable: bool,
    progress: &mut dyn FnMut(BuildProgress),
) -> Result<usize, DumpPackError> {
    let invalid = |reason: String| Err(DumpPackError::InvalidRequest(reason));
    let Some((first, _)) = definitions.first() else {
        return invalid("no definitions to prepare".into());
    };
    for (definition, _) in definitions {
        definition
            .validate()
            .map_err(|e| DumpPackError::InvalidRequest(e.to_string()))?;
        if definition.categories.is_some() {
            return invalid(format!(
                "{} selects categories; build it on its own",
                definition.pack_id
            ));
        }
        if definition.project != first.project || definition.source != first.source {
            return invalid(format!(
                "{} is not from the same dump member as {}",
                definition.pack_id, first.pack_id
            ));
        }
    }
    if member.file_name().and_then(|n| n.to_str()) != Some(first.source.member.as_str()) {
        return invalid(format!(
            "the dump member must be named {}",
            first.source.member
        ));
    }
    let file = File::open(member).map_err(|e| DumpPackError::Dump(e.to_string()))?;
    let source_bytes = file
        .metadata()
        .map_err(|e| DumpPackError::Dump(e.to_string()))?
        .len();
    progress(BuildProgress::ReadingSource {
        compressed_bytes: source_bytes,
        read_bytes: 0,
    });
    let index = index_dump_pages(
        BufReader::new(ReadProgress {
            inner: file,
            total: source_bytes,
            read: 0,
            reported: 0,
            progress: &mut *progress,
        }),
        &DumpChecksum {
            relative_path: first.source.member.clone(),
            sha256: first.source.member_sha256.clone(),
        },
        &first.project,
        source_bytes.max(1),
        MAX_DECODED_BYTES,
    )?;
    // Every selection first, so a missing title leaves nothing half-kept.
    let mut chosen = Vec::with_capacity(definitions.len());
    for (definition, _) in definitions {
        let titles = definition.titles();
        let (selected, not_in_dump) = if leave_out_unavailable {
            index.select_available(&titles, MAX_LEFT_OUT_ARTICLES)?
        } else {
            (index.select(&titles)?, Vec::new())
        };
        chosen.push((
            resume::titles_sha256(&definition.project, &titles),
            selected,
            not_in_dump,
        ));
    }
    for ((definition, dir), (titles_sha256, selected, not_in_dump)) in
        definitions.iter().zip(&chosen)
    {
        resume::save_selection(dir, definition, titles_sha256, selected, not_in_dump)?;
    }
    Ok(definitions.len())
}

/// The report's note for an SVG packed as its rendering, at the pack's
/// image width.
fn svg_fallback_notice(file: &str, why: &str, width: u32) -> String {
    format!("{file}: kept as its {width} px rendering, not as a vector ({why})")
}

/// What a build keeps between attempts (`BuildControl::resume`).
mod resume {
    use super::*;
    use crate::public_dump_pack::{ArticleNotices, DumpSelection};
    use wiki_model::Article;
    use wiki_source::public_dump_page_meta::PublicDumpPage;

    const SELECTION_FILE: &str = "selection.json";
    const ARTICLES_DIR: &str = "articles";
    /// A saved selection or article is read only up to this size.
    const MAX_SAVED_BYTES: u64 = 64 * 1024 * 1024;

    #[derive(Serialize, Deserialize)]
    struct SavedPage {
        page_id: u64,
        title: String,
        namespace: i32,
        revision_id: u64,
        timestamp: String,
        redirect_target: Option<String>,
        aliases: Vec<String>,
        /// Older pages under the same title, passed over (decision 7a).
        #[serde(default)]
        passed_over: Vec<u64>,
    }

    #[derive(Serialize, Deserialize)]
    struct SavedSelection {
        project: String,
        member: String,
        member_sha256: String,
        titles_sha256: String,
        pages: Vec<SavedPage>,
        /// Requested titles the member does not hold, left out
        /// (`BuildControl::leave_out_unavailable`).
        #[serde(default)]
        not_in_dump: Vec<String>,
    }

    /// A kept selection: the articles, and the titles the member lacked.
    pub(super) type KeptSelection = (Vec<DumpSelection>, Vec<String>);

    /// The selection depends on the project and the requested titles.
    pub(super) fn titles_sha256(project: &str, titles: &[String]) -> String {
        let mut digest = Sha256::new();
        digest.update(project.as_bytes());
        for title in titles {
            digest.update(b"\n");
            digest.update(title.as_bytes());
        }
        format!("{:x}", digest.finalize())
    }

    fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), DumpPackError> {
        let write = |e: std::io::Error| DumpPackError::Write(format!("resume: {e}"));
        let partial = path.with_extension("part");
        {
            let mut file = File::create(&partial).map_err(write)?;
            std::io::Write::write_all(&mut file, bytes).map_err(write)?;
            file.sync_all().map_err(write)?;
        }
        fs::rename(&partial, path).map_err(write)
    }

    fn read_saved(path: &Path) -> Option<Vec<u8>> {
        let file = File::open(path).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SAVED_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        (bytes.len() as u64 <= MAX_SAVED_BYTES).then_some(bytes)
    }

    /// The selection an earlier attempt decoded from this member for these
    /// titles, if the member file still has exactly the pinned SHA-256
    /// (hashed again here: far quicker than decoding it).
    pub(super) fn saved_selection(
        dir: &Path,
        definition: &PackDefinition,
        titles_sha256: &str,
        member: &Path,
        progress: &mut dyn FnMut(BuildProgress),
    ) -> Result<Option<KeptSelection>, DumpPackError> {
        let Some(saved) = read_saved(&dir.join(SELECTION_FILE))
            .and_then(|bytes| serde_json::from_slice::<SavedSelection>(&bytes).ok())
        else {
            return Ok(None);
        };
        if saved.project != definition.project
            || saved.member != definition.source.member
            || saved.member_sha256 != definition.source.member_sha256
            || saved.titles_sha256 != titles_sha256
        {
            return Ok(None);
        }
        let mut file = File::open(member).map_err(|e| DumpPackError::Dump(e.to_string()))?;
        let total = file
            .metadata()
            .map_err(|e| DumpPackError::Dump(e.to_string()))?
            .len();
        let mut digest = Sha256::new();
        let mut buffer = vec![0u8; 1 << 20];
        let mut read = 0u64;
        let mut reported = 0u64;
        progress(BuildProgress::ReadingSource {
            compressed_bytes: total,
            read_bytes: 0,
        });
        loop {
            let count = file
                .read(&mut buffer)
                .map_err(|e| DumpPackError::Dump(e.to_string()))?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
            read += count as u64;
            if read - reported >= 64 << 20 {
                reported = read;
                progress(BuildProgress::ReadingSource {
                    compressed_bytes: total,
                    read_bytes: read,
                });
            }
        }
        if format!("{:x}", digest.finalize()) != definition.source.member_sha256 {
            // Decoding it again reports the mismatch.
            return Ok(None);
        }
        Ok(Some((
            saved
                .pages
                .into_iter()
                .map(|page| DumpSelection {
                    page: PublicDumpPage {
                        page_id: page.page_id,
                        title: page.title,
                        namespace: page.namespace,
                        revision_id: page.revision_id,
                        timestamp: page.timestamp,
                        redirect_target: page.redirect_target,
                    },
                    aliases: page.aliases,
                    passed_over: page.passed_over,
                })
                .collect(),
            saved.not_in_dump,
        )))
    }

    pub(super) fn save_selection(
        dir: &Path,
        definition: &PackDefinition,
        titles_sha256: &str,
        selected: &[DumpSelection],
        not_in_dump: &[String],
    ) -> Result<(), DumpPackError> {
        fs::create_dir_all(dir).map_err(|e| DumpPackError::Write(format!("resume: {e}")))?;
        let saved = SavedSelection {
            project: definition.project.clone(),
            member: definition.source.member.clone(),
            member_sha256: definition.source.member_sha256.clone(),
            titles_sha256: titles_sha256.to_owned(),
            pages: selected
                .iter()
                .map(|selection| SavedPage {
                    page_id: selection.page.page_id,
                    title: selection.page.title.clone(),
                    namespace: selection.page.namespace,
                    revision_id: selection.page.revision_id,
                    timestamp: selection.page.timestamp.clone(),
                    redirect_target: selection.page.redirect_target.clone(),
                    aliases: selection.aliases.clone(),
                    passed_over: selection.passed_over.clone(),
                })
                .collect(),
            not_in_dump: not_in_dump.to_vec(),
        };
        let bytes = serde_json::to_vec(&saved).map_err(|e| DumpPackError::Write(e.to_string()))?;
        write_atomically(&dir.join(SELECTION_FILE), &bytes)
    }

    fn article_path(dir: &Path, page_id: u64, revision_id: u64) -> PathBuf {
        dir.join(ARTICLES_DIR)
            .join(format!("{page_id}-{revision_id}.json"))
    }

    /// An article an earlier attempt rendered from exactly this revision,
    /// if it still validates, every image it names is in the image cache
    /// with that SHA-256, and its notices file reads. Anything else is
    /// rendered again.
    pub(super) fn saved_article(
        dir: &Path,
        selection: &DumpSelection,
        media: &DumpMediaStore,
    ) -> Option<(Article, ArticleNotices)> {
        let bytes = read_saved(&article_path(
            dir,
            selection.page.page_id,
            selection.page.revision_id,
        ))?;
        let article: Article = serde_json::from_slice(&bytes).ok()?;
        let same = article.key.page_id == selection.page.page_id
            && article.revision.revision_id == selection.page.revision_id
            && article.validate().is_ok();
        let images_intact = article.media.iter().all(|asset| {
            asset.sha256.as_deref().is_some_and(|digest| {
                fs::read(media.path().join(digest))
                    .is_ok_and(|bytes| format!("{:x}", Sha256::digest(&bytes)) == digest)
            })
        });
        if !(same && images_intact) {
            return None;
        }
        // No notices file (lost, or a record from before they were saved)
        // means this article's notices are unknown, not empty: render it
        // again so they are regenerated. A file saying none is trusted.
        let notices = read_saved(&notices_path(
            dir,
            selection.page.page_id,
            selection.page.revision_id,
        ))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())?;
        Some((article, notices))
    }

    fn notices_path(dir: &Path, page_id: u64, revision_id: u64) -> PathBuf {
        dir.join(ARTICLES_DIR)
            .join(format!("{page_id}-{revision_id}.notices.json"))
    }

    /// Keep a finished article with the notices its rendering produced.
    /// The notices are written first and the article, which is what makes
    /// the record count, last: a stop between the two leaves no record.
    pub(super) fn save_article(
        dir: &Path,
        article: &Article,
        notices: &ArticleNotices,
    ) -> Result<(), DumpPackError> {
        let path = article_path(dir, article.key.page_id, article.revision.revision_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| DumpPackError::Write(format!("resume: {e}")))?;
        }
        let saved = serde_json::to_vec(notices).map_err(|e| DumpPackError::Write(e.to_string()))?;
        write_atomically(
            &notices_path(dir, article.key.page_id, article.revision.revision_id),
            &saved,
        )?;
        let bytes = serde_json::to_vec(article).map_err(|e| DumpPackError::Write(e.to_string()))?;
        write_atomically(&path, &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_svg_fallback_notice_names_the_width_packed() {
        assert_eq!(
            svg_fallback_notice("File:A.svg", "TooLarge", 500),
            "File:A.svg: kept as its 500 px rendering, not as a vector (TooLarge)"
        );
    }

    #[test]
    fn a_definition_may_ask_for_reduced_images_at_a_standard_width() {
        let usual = definition();
        let text = serde_json::to_string(&usual).unwrap();
        assert!(
            !text.contains("image_width"),
            "older definitions keep their form and hash"
        );
        let mut reduced = usual.clone();
        reduced.image_width = Some(960);
        assert_eq!(reduced.validate(), Ok(()));
        let round =
            PackDefinition::parse(serde_json::to_string(&reduced).unwrap().as_bytes()).unwrap();
        assert_eq!(round.image_width, Some(960));
        for width in [0, 640, 2000] {
            reduced.image_width = Some(width);
            assert!(matches!(
                reduced.validate(),
                Err(DefinitionError::Invalid(_))
            ));
        }
    }

    fn definition() -> PackDefinition {
        PackDefinition {
            schema: 1,
            definition_id: "physics-start".into(),
            pack_id: "physics-start".into(),
            name: "Physics, a start".into(),
            project: "simplewiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: "simplewiki-20261101-pages-articles-multistream.xml.bz2".into(),
                member_sha256: "cd".repeat(32),
            },
            include: vec![
                "Tide".into(),
                "light".into(),
                "Light".into(),
                "Photon".into(),
            ],
            exclude: vec!["photon".into()],
            categories: None,
            image_width: None,
        }
    }

    fn topic() -> CategoryTopic {
        CategoryTopic {
            roots: vec!["Category:Physics".into()],
            depth: 1,
            page_limit: 400,
            include_page_ids: vec![7],
            exclude_page_ids: Vec::new(),
            exclude_categories: Vec::new(),
            tables: TABLE_NAMES
                .iter()
                .map(|name| ((*name).to_owned(), "ef".repeat(32)))
                .collect(),
            related: None,
        }
    }

    fn newer_source() -> DumpSource {
        DumpSource {
            generation: "2026-12-01".into(),
            inventory_sha256: "12".repeat(32),
            member: "simplewiki-2026-12-01-p1p1300000.xml.bz2".into(),
            member_sha256: "34".repeat(32),
        }
    }

    #[test]
    fn a_rebased_definition_keeps_every_choice_and_names_the_new_pack() {
        let earlier = definition();
        let rebased = earlier.rebased(newer_source(), None).unwrap();
        assert_eq!(rebased.source, newer_source());
        assert_eq!(rebased.pack_id, "physics-start-20261201");
        assert_eq!(
            PackDefinition {
                source: earlier.source.clone(),
                pack_id: earlier.pack_id.clone(),
                ..rebased.clone()
            },
            earlier,
            "nothing else changes"
        );
        // A rebuild of a rebuild replaces the date rather than adding one.
        let again = DumpSource {
            generation: "2027-01-01".into(),
            ..newer_source()
        };
        assert_eq!(
            rebased.rebased(again, None).unwrap().pack_id,
            "physics-start-20270101"
        );

        // The same or an older dump is refused.
        for generation in ["2026-11-01", "2026-10-01"] {
            let older = DumpSource {
                generation: generation.into(),
                ..newer_source()
            };
            assert!(earlier.rebased(older, None).is_err(), "{generation}");
        }
        // A pin that is not valid is refused.
        let bad = DumpSource {
            member_sha256: "XY".into(),
            ..newer_source()
        };
        assert!(earlier.rebased(bad, None).is_err());
        // Tables: needed by a category definition, refused otherwise.
        assert!(earlier
            .rebased(newer_source(), Some(topic().tables))
            .is_err());
        let categories = PackDefinition {
            categories: Some(topic()),
            ..definition()
        };
        assert!(categories.rebased(newer_source(), None).is_err());
        let tables: BTreeMap<String, String> = TABLE_NAMES
            .iter()
            .map(|name| ((*name).to_owned(), "56".repeat(32)))
            .collect();
        let rebased = categories
            .rebased(newer_source(), Some(tables.clone()))
            .unwrap();
        let topic_now = rebased.categories.unwrap();
        assert_eq!(topic_now.tables, tables);
        assert_eq!(
            CategoryTopic {
                tables: topic().tables,
                ..topic_now
            },
            topic(),
            "the category choices are kept"
        );
    }

    #[test]
    fn rebuilt_pack_ids_carry_the_new_generation() {
        assert_eq!(
            rebuilt_pack_id("science", "2026-11-01").unwrap(),
            "science-20261101"
        );
        assert_eq!(
            rebuilt_pack_id("science-20261001", "2026-11-01").unwrap(),
            "science-20261101"
        );
        // A trailing number that is not a date stays part of the name.
        assert_eq!(
            rebuilt_pack_id("top-100", "2026-11-01").unwrap(),
            "top-100-20261101"
        );
        assert!(rebuilt_pack_id(&"a".repeat(60), "2026-11-01").is_none());
    }

    /// PUI-004: a long dump read keeps reporting (each report is also the
    /// job's heartbeat), so a slow read is never mistaken for a dead one.
    #[test]
    fn reading_the_dump_reports_progress_as_it_goes() {
        use std::io::Read;
        let size = 40 * 1024 * 1024;
        let mut steps = Vec::new();
        let mut progress = |step: BuildProgress| steps.push(step);
        let mut reader = ReadProgress {
            inner: std::io::Cursor::new(vec![0u8; size]),
            total: size as u64,
            read: 0,
            reported: 0,
            progress: &mut progress,
        };
        let mut sink = Vec::new();
        reader.read_to_end(&mut sink).unwrap();
        assert_eq!(sink.len(), size);
        let read: Vec<u64> = steps
            .iter()
            .map(|step| match step {
                BuildProgress::ReadingSource {
                    compressed_bytes,
                    read_bytes,
                } => {
                    assert_eq!(*compressed_bytes, size as u64);
                    *read_bytes
                }
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(read.len(), 2);
        assert!(read[0] >= SOURCE_PROGRESS_STEP && read[0] < 2 * SOURCE_PROGRESS_STEP);
        assert!(read[1] >= 2 * SOURCE_PROGRESS_STEP && read[1] < size as u64);
    }

    #[test]
    fn a_related_rule_needs_the_pagelinks_digest_and_sensible_limits() {
        let mut d = definition();
        let mut t = topic();
        t.related = Some(RelatedLinks {
            min_links: 2,
            max_pages: 20,
            max_wiki_links: Some(2000),
            skip_template_links: false,
        });
        d.categories = Some(t.clone());
        assert!(d.validate().is_err(), "pagelinks digest missing");
        t.tables.insert("pagelinks".into(), "ef".repeat(32));
        d.categories = Some(t.clone());
        d.validate().unwrap();
        assert_eq!(
            d.categories.as_ref().unwrap().table_names().last(),
            Some(&"pagelinks")
        );
        let json = String::from_utf8(d.canonical_bytes()).unwrap();
        assert!(json.contains(r#""related":{"min_links":2,"max_pages":20,"max_wiki_links":2000}"#));
        for bad in [
            (0, 20, None),
            (2, 0, None),
            (2, 501, None),
            (2, 20, Some(0)),
        ] {
            let mut t = t.clone();
            t.related = Some(RelatedLinks {
                min_links: bad.0,
                max_pages: bad.1,
                max_wiki_links: bad.2,
                skip_template_links: false,
            });
            d.categories = Some(t);
            assert!(d.validate().is_err(), "{bad:?}");
        }
        // A pagelinks digest without a rule is refused too.
        let mut t = topic();
        t.tables.insert("pagelinks".into(), "ef".repeat(32));
        d.categories = Some(t);
        assert!(d.validate().is_err());
        // A rule with an unknown field is refused.
        let mut t = topic();
        t.related = Some(RelatedLinks {
            min_links: 2,
            max_pages: 20,
            max_wiki_links: None,
            skip_template_links: false,
        });
        t.tables.insert("pagelinks".into(), "ef".repeat(32));
        let mut d = definition();
        d.categories = Some(t);
        let mut value: serde_json::Value = serde_json::from_slice(&d.canonical_bytes()).unwrap();
        assert!(serde_json::from_value::<PackDefinition>(value.clone()).is_ok());
        value["categories"]["related"]["hops"] = serde_json::json!(2);
        assert!(serde_json::from_value::<PackDefinition>(value).is_err());
    }

    #[test]
    fn skipping_template_links_needs_the_templatelinks_pin_and_changes_nothing_otherwise() {
        let mut d = definition();
        let mut t = topic();
        t.tables.insert("pagelinks".into(), "ef".repeat(32));
        let rule = |skip| RelatedLinks {
            min_links: 2,
            max_pages: 20,
            max_wiki_links: None,
            skip_template_links: skip,
        };
        t.related = Some(rule(false));
        d.categories = Some(t.clone());
        d.validate().unwrap();
        let before = d.canonical_bytes();
        assert!(!String::from_utf8_lossy(&before).contains("skip_template_links"));

        // With the option, templatelinks must be pinned too.
        t.related = Some(rule(true));
        d.categories = Some(t.clone());
        assert!(d.validate().is_err(), "templatelinks pin missing");
        t.tables.insert("templatelinks".into(), "ab".repeat(32));
        d.categories = Some(t.clone());
        d.validate().unwrap();
        assert_eq!(
            d.categories.as_ref().unwrap().table_names().last(),
            Some(&"templatelinks")
        );
        let json = String::from_utf8(d.canonical_bytes()).unwrap();
        assert!(
            json.contains(r#""related":{"min_links":2,"max_pages":20,"skip_template_links":true}"#)
        );
        let back: PackDefinition = serde_json::from_str(&json).unwrap();
        assert!(
            back.categories
                .unwrap()
                .related
                .unwrap()
                .skip_template_links
        );

        // A templatelinks pin without the option is refused.
        t.related = Some(rule(false));
        d.categories = Some(t.clone());
        assert!(d.validate().is_err(), "unneeded templatelinks pin");
        // And a malformed digest.
        t.related = Some(rule(true));
        t.tables.insert("templatelinks".into(), "xyz".into());
        d.categories = Some(t);
        assert!(d.validate().is_err());
    }

    #[test]
    fn a_definition_without_categories_keeps_its_hash() {
        // Adding the optional field must not change existing definitions.
        let json = serde_json::to_string(&definition()).unwrap();
        assert!(!json.contains("categories"));
        let mut with = definition();
        with.categories = Some(topic());
        assert_ne!(with.sha256(), definition().sha256());
        assert_eq!(
            PackDefinition::parse(&with.canonical_bytes()).unwrap(),
            with
        );
    }

    #[test]
    fn a_category_definition_needs_no_titles_but_valid_rules() {
        let mut d = definition();
        d.include.clear();
        d.exclude.clear();
        assert!(d.validate().is_err(), "no titles and no categories");
        d.categories = Some(topic());
        assert_eq!(d.validate(), Ok(()));
        let bytes = br#"{"schema":1,"definition_id":"p","pack_id":"p","name":"P","project":"simplewiki","language":"en","source":{"generation":"2026-11-01","inventory_sha256":"abababababababababababababababababababababababababababababababab","member":"simplewiki-x.xml.bz2","member_sha256":"cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"},"categories":{"roots":["Category:Physics"],"depth":0,"page_limit":5,"tables":{"page":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef","linktarget":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef","categorylinks":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef","redirect":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef","page_props":"efefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefef"}}}"#;
        assert!(
            PackDefinition::parse(bytes).is_ok(),
            "include may be left out"
        );
        for edit in [
            &(|t: &mut CategoryTopic| t.roots.clear()) as &dyn Fn(&mut CategoryTopic),
            &|t| t.roots = vec![" ".into()],
            &|t| t.roots = vec!["Category:A\nB".into()],
            &|t| t.depth = MAX_TOPIC_DEPTH + 1,
            &|t| t.page_limit = 0,
            &|t| t.page_limit = MAX_DUMP_PACK_ARTICLES + 1,
            &|t| t.include_page_ids = vec![0],
            &|t| t.exclude_page_ids = vec![u64::from(u32::MAX) + 1],
            &|t| {
                t.tables.remove("redirect");
            },
            &|t| {
                t.tables.insert("extra".into(), "ef".repeat(32));
            },
            &|t| {
                t.tables.insert("page".into(), "EF".repeat(32));
            },
        ] {
            let mut t = topic();
            edit(&mut t);
            d.categories = Some(t.clone());
            assert!(d.validate().is_err(), "accepted {t:?}");
        }
        let mut unknown = serde_json::to_value(&d).unwrap();
        unknown["categories"]["recursive"] = serde_json::json!(true);
        assert!(PackDefinition::parse(unknown.to_string().as_bytes()).is_err());
    }

    #[test]
    fn a_definition_selects_its_titles_once_in_a_fixed_order() {
        assert_eq!(definition().titles(), ["Light", "Tide"]);
    }

    #[test]
    fn the_definition_hash_ignores_formatting_but_not_content() {
        let compact = serde_json::to_vec(&definition()).unwrap();
        let pretty = serde_json::to_vec_pretty(&definition()).unwrap();
        let a = PackDefinition::parse(&compact).unwrap();
        let b = PackDefinition::parse(&pretty).unwrap();
        assert_eq!(a.sha256(), b.sha256());
        let mut changed = definition();
        changed.include.push("Moon".into());
        assert_ne!(changed.sha256(), a.sha256());
    }

    #[test]
    fn malformed_or_unsafe_definitions_are_refused() {
        let check = |edit: &dyn Fn(&mut PackDefinition)| {
            let mut d = definition();
            edit(&mut d);
            d.validate()
        };
        assert_eq!(
            check(&|d| d.schema = 2),
            Err(DefinitionError::UnsupportedSchema(2))
        );
        for edit in [
            &(|d: &mut PackDefinition| d.pack_id = "../escape".into())
                as &dyn Fn(&mut PackDefinition),
            &|d| d.definition_id = "Upper".into(),
            &|d| d.project = "enwiki.org".into(),
            &|d| d.source.member = "../simplewiki-x.xml.bz2".into(),
            &|d| d.source.member = "enwiki-20261101-pages-articles.xml.bz2".into(),
            &|d| d.source.member_sha256 = "AB".repeat(32),
            &|d| d.source.generation = "2026-1-01".into(),
            &|d| d.include = vec!["Tide".into()],
            &|d| d.exclude = vec!["Tide".into(), "Light".into(), "Photon".into()],
            &|d| d.include.push("two\nlines".into()),
            &|d| d.name = String::new(),
        ] {
            let mut d = definition();
            edit(&mut d);
            if d.include == ["Tide"] {
                assert!(d.validate().is_ok(), "one article is enough");
                continue;
            }
            assert!(
                matches!(d.validate(), Err(DefinitionError::Invalid(_))),
                "{d:?}"
            );
        }
        assert!(matches!(
            PackDefinition::parse(br#"{"schema":1,"surprise":true}"#),
            Err(DefinitionError::Malformed(_))
        ));
        assert_eq!(
            PackDefinition::parse(&vec![b' '; MAX_DEFINITION_BYTES as usize + 1]),
            Err(DefinitionError::TooLarge)
        );
    }
}
