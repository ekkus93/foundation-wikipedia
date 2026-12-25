//! SRC-003: build an installable custom pack from a public Wikimedia dump.
//!
//! 1. [`select_dump_pages`] streams one checksum-pinned dump member and finds
//!    the requested titles: the dump names each page's exact current
//!    revision (redirects resolve one hop to their target and become aliases).
//! 2. [`render_dump_article`] renders that exact revision with the free public
//!    Action API (`action=parse&oldid=`), refuses any reply whose page,
//!    revision or namespace differs from the dump (a page renamed since the
//!    dump keeps its dump title and is reported), reads it into blocks, and
//!    resolves its required images to real Commons metadata. Each image's
//!    bytes are downloaded into a [`DumpMediaStore`] and checked (PACK-003,
//!    see `wiki_source::media_download`); a single image that cannot be
//!    fetched or verified fails the article, so a pack is never built with
//!    an image missing.
//! 3. [`write_dump_pack`] writes the article shard, catalog, the images and
//!    their index, and a custom `.wpack` whose source is the pinned dump
//!    generation.
//!
//! Paid Enterprise access is never used; network access is the caller's
//! transport, which must accept only canonical Action API URLs
//! ([`MediaWikiTransport`]) and canonical Wikimedia media URLs
//! ([`MediaFileTransport`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use wiki_model::OmissionCategory;

use sha2::{Digest, Sha256};

use crate::image_reencode::{pack_image, png_decodes};
use crate::map_render::{
    draw_map, plan_view, MapDetail, MapPlan, NaturalEarth, MAP_CREATOR, MAP_CREATOR_OSM,
    MAP_LICENSE, MAP_LICENSE_OSM,
};
use crate::osm_extract::{extract, OsmFeature, OsmPlace, OsmRequest, OsmShape, OsmSource};
use wiki_model::{Article, ArticleKey, MediaAsset, MediaDerivation, PageRecord};
use wiki_pack_format::export::{custom_manifest_from_tree, write_custom_tree};
use wiki_pack_format::manifest::{SourceKind, SourceSnapshot};
use wiki_source::map_data::MapFrame;
use wiki_source::map_data::{interactive_maps, parse_map_data, MapDataError};
use wiki_source::media_download::{
    parse_image_downloads_at, verify_image, ImageDownloadError, MediaFileTransport, MAX_IMAGE_BYTES,
};
use wiki_source::online_article::{
    parse_dump_rendered_revision_with_source, reply_says_revision_is_gone,
    reply_says_revision_text_is_hidden, OnlineArticleError, OnlineRevision,
};
use wiki_source::online_fetch::MediaWikiTransport;
use wiki_source::online_requests::{
    WikipediaRequests, MAX_IMAGE_TITLES, OFFLINE_IMAGE_WIDTH, OFFLINE_IMAGE_WIDTHS,
};
use wiki_source::public_dump::DumpChecksum;
use wiki_source::public_dump_bzip2::decode_bzip2_xml_article_metadata_for_project;
use wiki_source::public_dump_page_meta::PublicDumpPage;
use wiki_source::rendered_article::{
    assemble_article, extract_rendered_article, RenderedArticleError,
};
use wiki_source::rendered_media::{parse_image_metadata, MediaMetadataError};
use wiki_store::catalog::SnapshotCatalog;
use wiki_store::pack_media::{
    encode_media_index, media_object_path, required_images, PackImage, MAX_PACK_IMAGE_BYTES,
    MEDIA_DIR, MEDIA_INDEX_OBJECT,
};
use wiki_store::pack_svg::{embedded_png, sanitize_svg};
use wiki_store::record_codec::append_record_frame;
use wiki_store::snapshot_metadata::snapshot_pack_metadata;

/// Articles in one dump-built pack (the builder is for curated selections).
pub const MAX_DUMP_PACK_ARTICLES: usize = 500;
/// Main-namespace pages indexed from one dump member.
const MAX_INDEXED_PAGES: usize = 20_000_000;
const RENDERED_BYTES: usize = 8 * 1024 * 1024;
const METADATA_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub enum DumpPackError {
    InvalidRequest(String),
    /// The dump member failed its checksum or could not be decoded.
    Dump(String),
    /// Requested titles that the dump does not contain as articles.
    NotInDump(Vec<String>),
    /// The pinned revision of a selected article is no longer on the wiki
    /// (the Action API's `nosuchrevid`): deleted since the dump.
    RevisionGone(String),
    /// The text of a selected article's pinned revision has been hidden on
    /// the wiki since the dump (revision deletion; the Action API's
    /// `permissiondenied`), though the page remains.
    RevisionHidden(String),
    /// The page was re-created since the dump: the pinned revision no longer
    /// renders as the dumped page and revision.
    RevisionChanged(String),
    /// The pinned page and revision IDs render under a namespace or title
    /// that cannot be that page: an identity failure, never left out of a job
    /// (owner decision 10, REM-013.2).
    IdentityMismatch(String),
    /// The render of the pinned revision has no readable text (for example
    /// a Wikidata soft-redirect stub).
    EmptyRender(String),
    /// A title could not be rendered or read; names the title.
    Render {
        title: String,
        reason: String,
    },
    Write(String),
    /// The build was asked to stop (PACK-006).
    Cancelled,
}

impl std::fmt::Display for DumpPackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRequest(reason) => write!(f, "invalid request: {reason}"),
            Self::Dump(reason) => write!(f, "dump member rejected: {reason}"),
            Self::NotInDump(titles) => {
                write!(f, "not articles in this dump: {}", titles.join(", "))
            }
            Self::RevisionGone(title) => write!(
                f,
                "could not build \"{title}\": its revision is no longer on the wiki (deleted since the dump)"
            ),
            Self::RevisionHidden(title) => write!(
                f,
                "could not build \"{title}\": its revision's text has been hidden on the wiki since the dump"
            ),
            Self::RevisionChanged(title) => write!(
                f,
                "could not build \"{title}\": the page was re-created on the wiki since the dump"
            ),
            Self::IdentityMismatch(title) => write!(
                f,
                "could not build \"{title}\": the wiki renders its page and revision under a different namespace or title"
            ),
            Self::EmptyRender(title) => write!(
                f,
                "could not build \"{title}\": it renders with no readable text"
            ),
            Self::Render { title, reason } => write!(f, "could not build \"{title}\": {reason}"),
            Self::Write(reason) => write!(f, "could not write the pack: {reason}"),
            Self::Cancelled => write!(f, "the build was cancelled"),
        }
    }
}

/// A requested article as the dump names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DumpSelection {
    pub page: PublicDumpPage,
    /// Requested titles that are redirects to this page.
    pub aliases: Vec<String>,
    /// Older pages the member also held under this page's title, passed
    /// over for this one (owner decision 7a): a page moved onto the title
    /// while the dump was written. Named in the build's notices.
    pub passed_over: Vec<u64>,
}

/// A dump title's identity: the title as the dump spells it, with
/// underscores read as spaces. Dump titles are already MediaWiki's canonical
/// form, so this is the identity a duplicate check uses.
fn exact_title_key(title: &str) -> String {
    title.trim().replace('_', " ")
}

/// A looser key for looking titles up: the exact key with its first letter
/// upper-cased, so a hand-written `right angle` finds `Right angle`. Rust's
/// Unicode tables can be newer than MediaWiki's, so two distinct dump pages
/// can share this key (enwiki has both "Ꟍ" U+A7CC and "ꟍ" U+A7CD); it is
/// only used when it names one page.
fn title_key(title: &str) -> String {
    let title = exact_title_key(title);
    let mut chars = title.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Stream `member` (verified against its SHA-256 before anything is
/// returned) and select `titles`. Fails if any title is not an article.
pub fn select_dump_pages<R: Read>(
    input: R,
    member: &DumpChecksum,
    project: &str,
    titles: &[String],
    max_compressed_bytes: u64,
    max_decoded_bytes: u64,
) -> Result<Vec<DumpSelection>, DumpPackError> {
    check_title_count(titles)?;
    index_dump_pages(
        input,
        member,
        project,
        max_compressed_bytes,
        max_decoded_bytes,
    )?
    .select(titles)
}

fn check_title_count(titles: &[String]) -> Result<(), DumpPackError> {
    if titles.is_empty() || titles.len() > MAX_DUMP_PACK_ARTICLES {
        return Err(DumpPackError::InvalidRequest(format!(
            "between 1 and {MAX_DUMP_PACK_ARTICLES} titles are required"
        )));
    }
    Ok(())
}

/// A dump member's articles (namespace 0, redirects included) by title,
/// read once so that several packs can select from it (PACK-005).
pub struct DumpPageIndex {
    /// By [`exact_title_key`].
    pages: HashMap<String, PublicDumpPage>,
    /// By [`exact_title_key`]: older pages under that title, passed over.
    passed_over: HashMap<String, Vec<u64>>,
    /// [`title_key`] to the exact key it names, or `None` when it names more
    /// than one page.
    folded: HashMap<String, Option<String>>,
}

/// Read a whole member into a [`DumpPageIndex`]. It is returned only after
/// the member matched its checksum.
pub fn index_dump_pages<R: Read>(
    input: R,
    member: &DumpChecksum,
    project: &str,
    max_compressed_bytes: u64,
    max_decoded_bytes: u64,
) -> Result<DumpPageIndex, DumpPackError> {
    let mut pages: HashMap<String, PublicDumpPage> = HashMap::new();
    let mut passed_over: HashMap<String, Vec<u64>> = HashMap::new();
    let mut folded: HashMap<String, Option<String>> = HashMap::new();
    // Packs take only articles, so a project page or redirect with an
    // unusable title (real dumps have a few) is passed over; articles stay
    // strict.
    decode_bzip2_xml_article_metadata_for_project(
        input,
        member,
        project,
        max_compressed_bytes,
        max_decoded_bytes,
        |page| {
            if page.namespace == 0 {
                if pages.len() >= MAX_INDEXED_PAGES {
                    return Err(io::Error::other("too many pages"));
                }
                // A title holds one page at a time. A dump is written over
                // hours, so a page moved onto a title while it was written
                // (real enwiki 2026-11-01: "Trial by Treatment") leaves two
                // page IDs under it. Keep the one whose revision is newer,
                // which held the title last, and pass over the other (owner
                // decision 7a). Equally new pages cannot be told apart, so
                // they still fail closed (decision 7). Identity is the dump's
                // own spelling: titles MediaWiki keeps apart are two pages
                // even if Rust's case tables fold them together.
                let key = exact_title_key(&page.title);
                if let Some(first) = pages.get(&key) {
                    // Canonical whole-second UTC, so text order is time order.
                    let older = match page.timestamp.cmp(&first.timestamp) {
                        std::cmp::Ordering::Greater => first.page_id,
                        std::cmp::Ordering::Less => page.page_id,
                        std::cmp::Ordering::Equal => {
                            return Err(io::Error::other(format!(
                                "pages {} and {} share the title {:?} and are equally recent",
                                first.page_id, page.page_id, page.title
                            )))
                        }
                    };
                    passed_over.entry(key.clone()).or_default().push(older);
                    if older == page.page_id {
                        return Ok(());
                    }
                }
                folded
                    .entry(title_key(&page.title))
                    .and_modify(|named| {
                        if named.as_deref() != Some(key.as_str()) {
                            *named = None;
                        }
                    })
                    .or_insert_with(|| Some(key.clone()));
                pages.insert(key, page);
            }
            Ok(())
        },
    )
    .map_err(|error| DumpPackError::Dump(format!("{error:?}")))?;
    // Only now, after the whole member matched its checksum, use its pages.
    Ok(DumpPageIndex {
        pages,
        passed_over,
        folded,
    })
}

impl DumpPageIndex {
    /// The page a requested title names: its exact spelling first, then the
    /// first-letter-folded spelling if that names exactly one page.
    fn page(&self, title: &str) -> Option<&PublicDumpPage> {
        self.pages.get(&exact_title_key(title)).or_else(|| {
            match self.folded.get(&title_key(title)) {
                Some(Some(exact)) => self.pages.get(exact),
                _ => None,
            }
        })
    }

    /// Like [`DumpPageIndex::select`], but up to `max_left_out` titles the
    /// member does not hold as articles are left out and returned, in the
    /// order asked for, instead of failing the selection (PACK-005: the
    /// `page` table can list an article that the content dump lacks). More
    /// than that, or none at all to select, fails as `select` does.
    pub fn select_available(
        &self,
        titles: &[String],
        max_left_out: usize,
    ) -> Result<(Vec<DumpSelection>, Vec<String>), DumpPackError> {
        match self.select(titles) {
            Ok(selected) => Ok((selected, Vec::new())),
            Err(DumpPackError::NotInDump(missing))
                if missing.len() <= max_left_out && missing.len() < titles.len() =>
            {
                let rest: Vec<String> = titles
                    .iter()
                    .filter(|title| !missing.contains(title))
                    .cloned()
                    .collect();
                Ok((self.select(&rest)?, missing))
            }
            Err(error) => Err(error),
        }
    }

    /// The articles `titles` name, as [`select_dump_pages`] selects them.
    pub fn select(&self, titles: &[String]) -> Result<Vec<DumpSelection>, DumpPackError> {
        check_title_count(titles)?;
        let mut selected: BTreeMap<u64, DumpSelection> = BTreeMap::new();
        let mut order = Vec::new();
        let mut missing = Vec::new();
        for title in titles {
            let mut page = self.page(title);
            let mut alias = None;
            if let Some(target) = page.and_then(|found| found.redirect_target.as_ref()) {
                alias = page.map(|found| found.title.clone());
                page = self.page(target);
            }
            match page.filter(|found| found.redirect_target.is_none()) {
                Some(found) => {
                    let entry = selected.entry(found.page_id).or_insert_with(|| {
                        order.push(found.page_id);
                        DumpSelection {
                            page: found.clone(),
                            aliases: Vec::new(),
                            passed_over: self
                                .passed_over
                                .get(&exact_title_key(&found.title))
                                .cloned()
                                .unwrap_or_default(),
                        }
                    });
                    if let Some(alias) = alias {
                        if !entry.aliases.contains(&alias) {
                            entry.aliases.push(alias);
                        }
                    }
                }
                None => missing.push(title.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(DumpPackError::NotInDump(missing));
        }
        Ok(order
            .into_iter()
            .filter_map(|id| selected.remove(&id))
            .collect())
    }
}

fn get<T: MediaWikiTransport>(
    transport: &mut T,
    url: &str,
    max_bytes: usize,
) -> Result<String, String>
where
    T::Error: std::fmt::Debug,
{
    let bytes = transport
        .get(url, max_bytes)
        .map_err(|error| format!("request failed: {error:?}"))?;
    String::from_utf8(bytes).map_err(|_| "reply is not UTF-8".to_owned())
}

/// Downloaded, verified images, stored once each by SHA-256 in a private
/// directory until [`write_dump_pack`] copies them into the pack.
pub struct DumpMediaStore {
    dir: PathBuf,
    /// Download URL → what was stored, so a shared image is fetched once.
    fetched: HashMap<String, StoredImage>,
    svg_fallbacks: Vec<(String, String)>,
    /// Images left out of articles for having no stated licence (PACK-005),
    /// as (article title, file title).
    left_out: Vec<(String, String)>,
    /// Images left out because their bytes did not match the size and
    /// SHA-1 the wiki states: (article, file).
    unverified: Vec<(String, String)>,
    /// Originals whose bytes did not match the wiki's stated hash, by URL.
    hash_mismatched: HashSet<String>,
    /// Images left out because they are too large to download, even as a
    /// rendering: (article, file).
    too_large: Vec<(String, String)>,
    /// Downloads refused for being larger than their cap, by URL.
    oversized: HashSet<String>,
    /// Images whose rendering Wikimedia could not make and whose original
    /// cannot be packed, by URL: a genuine SVG the sanitiser refuses, or a
    /// rendering the thumbnailer refuses with no small original to use.
    unpackable: HashSet<String>,
    /// Images left out for that: (article, file).
    unrendered: Vec<(String, String)>,
    /// Images packed as their original because Wikimedia could not serve
    /// the rendering: (file title, why).
    original_fallbacks: Vec<(String, String)>,
    /// Articles renamed after the dump, packed under their dump title:
    /// (title in the dump, title now).
    renamed: Vec<(String, String)>,
    map_notices: Vec<(String, String)>,
    maps_drawn: usize,
    maps_with_openstreetmap: usize,
    /// Keep `fetched` in [`DOWNLOADS_FILE`] so a resumed build reuses what
    /// an earlier attempt downloaded and verified (PACK-006).
    persistent: bool,
    /// Width of renderings asked for, one of `OFFLINE_IMAGE_WIDTHS`.
    image_width: u32,
}

/// The notice-producing facts one article added to a [`DumpMediaStore`],
/// kept with the article's resume record so that a resumed build reports
/// what an uninterrupted one would. Absent fields (records from older
/// builds) read as none.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ArticleNotices {
    #[serde(default)]
    left_out: Vec<(String, String)>,
    #[serde(default)]
    unverified: Vec<(String, String)>,
    #[serde(default)]
    too_large: Vec<(String, String)>,
    #[serde(default)]
    unrendered: Vec<(String, String)>,
    #[serde(default)]
    original_fallbacks: Vec<(String, String)>,
    #[serde(default)]
    svg_fallbacks: Vec<(String, String)>,
    #[serde(default)]
    renamed: Vec<(String, String)>,
}

/// How many notices a [`DumpMediaStore`] held at one moment.
#[derive(Clone, Copy, Debug)]
pub struct NoticeMark([usize; 7]);

/// The download cache's index in a persistent image directory.
const DOWNLOADS_FILE: &str = "downloads.json";

/// The image types a pack stores, as the static strings the store uses.
fn pack_mime(mime: &str) -> Option<&'static str> {
    [
        "image/svg+xml",
        "image/png",
        "image/jpeg",
        "image/gif",
        "image/webp",
    ]
    .into_iter()
    .find(|known| *known == mime)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedDownload {
    url: String,
    sha256: String,
    mime: String,
    derivation: Option<MediaDerivation>,
}

impl DumpMediaStore {
    /// `dir` must not exist yet.
    pub fn create(dir: &Path) -> Result<Self, DumpPackError> {
        fs::create_dir(dir).map_err(|e| DumpPackError::Write(format!("image directory: {e}")))?;
        Ok(Self {
            dir: dir.to_owned(),
            fetched: HashMap::new(),
            svg_fallbacks: Vec::new(),
            left_out: Vec::new(),
            unverified: Vec::new(),
            hash_mismatched: HashSet::new(),
            too_large: Vec::new(),
            oversized: HashSet::new(),
            unpackable: HashSet::new(),
            unrendered: Vec::new(),
            original_fallbacks: Vec::new(),
            renamed: Vec::new(),
            map_notices: Vec::new(),
            maps_drawn: 0,
            maps_with_openstreetmap: 0,
            persistent: false,
            image_width: OFFLINE_IMAGE_WIDTH,
        })
    }

    /// Download rasters wider than `width` (one of [`OFFLINE_IMAGE_WIDTHS`])
    /// as Wikimedia's rendering at that width: reduced-image packs.
    pub fn set_image_width(&mut self, width: u32) -> Result<(), DumpPackError> {
        if !OFFLINE_IMAGE_WIDTHS.contains(&width) {
            return Err(DumpPackError::InvalidRequest(format!(
                "image width must be one of {OFFLINE_IMAGE_WIDTHS:?}"
            )));
        }
        self.image_width = width;
        Ok(())
    }

    /// The width renderings are asked for.
    pub fn image_width(&self) -> u32 {
        self.image_width
    }

    /// A persistent image directory, created if missing. Downloads an
    /// earlier build recorded are reused only if their file is still there
    /// with exactly the recorded SHA-256; anything else is fetched again.
    pub fn open_cache(dir: &Path) -> Result<Self, DumpPackError> {
        let write = |e: String| DumpPackError::Write(format!("image cache: {e}"));
        fs::create_dir_all(dir).map_err(|e| write(e.to_string()))?;
        let mut store = Self {
            dir: dir.to_owned(),
            fetched: HashMap::new(),
            svg_fallbacks: Vec::new(),
            left_out: Vec::new(),
            unverified: Vec::new(),
            hash_mismatched: HashSet::new(),
            too_large: Vec::new(),
            oversized: HashSet::new(),
            unpackable: HashSet::new(),
            unrendered: Vec::new(),
            original_fallbacks: Vec::new(),
            renamed: Vec::new(),
            map_notices: Vec::new(),
            maps_drawn: 0,
            maps_with_openstreetmap: 0,
            persistent: true,
            image_width: OFFLINE_IMAGE_WIDTH,
        };
        let index = dir.join(DOWNLOADS_FILE);
        if index.exists() {
            let bytes = fs::read(&index).map_err(|e| write(e.to_string()))?;
            // A damaged index only costs downloads, never correctness.
            let cached: Vec<CachedDownload> = serde_json::from_slice(&bytes).unwrap_or_default();
            for entry in cached {
                let Some(mime) = pack_mime(&entry.mime) else {
                    continue;
                };
                let intact = entry.sha256.len() == 64
                    && entry.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                    && fs::read(dir.join(&entry.sha256))
                        .is_ok_and(|bytes| hex_sha256(&bytes) == entry.sha256);
                if intact {
                    store.fetched.insert(
                        entry.url,
                        StoredImage {
                            sha256: entry.sha256,
                            mime,
                            derivation: entry.derivation,
                        },
                    );
                }
            }
        }
        Ok(store)
    }

    /// Where the notice lists stand now; see [`Self::notices_since`].
    pub fn notice_mark(&self) -> NoticeMark {
        NoticeMark([
            self.left_out.len(),
            self.unverified.len(),
            self.too_large.len(),
            self.unrendered.len(),
            self.original_fallbacks.len(),
            self.svg_fallbacks.len(),
            self.renamed.len(),
        ])
    }

    /// The notices added since `mark`, to keep with the article rendered
    /// meanwhile.
    pub fn notices_since(&self, mark: NoticeMark) -> ArticleNotices {
        let NoticeMark(m) = mark;
        ArticleNotices {
            left_out: self.left_out[m[0]..].to_vec(),
            unverified: self.unverified[m[1]..].to_vec(),
            too_large: self.too_large[m[2]..].to_vec(),
            unrendered: self.unrendered[m[3]..].to_vec(),
            original_fallbacks: self.original_fallbacks[m[4]..].to_vec(),
            svg_fallbacks: self.svg_fallbacks[m[5]..].to_vec(),
            renamed: self.renamed[m[6]..].to_vec(),
        }
    }

    /// Add the notices of an article an earlier attempt finished, as that
    /// article's rendering would have. An entry already listed is not
    /// listed twice.
    pub fn restore_notices(&mut self, saved: ArticleNotices) {
        fn add(list: &mut Vec<(String, String)>, new: Vec<(String, String)>) {
            for entry in new {
                if !list.contains(&entry) {
                    list.push(entry);
                }
            }
        }
        add(&mut self.left_out, saved.left_out);
        add(&mut self.unverified, saved.unverified);
        add(&mut self.too_large, saved.too_large);
        add(&mut self.unrendered, saved.unrendered);
        add(&mut self.original_fallbacks, saved.original_fallbacks);
        add(&mut self.svg_fallbacks, saved.svg_fallbacks);
        add(&mut self.renamed, saved.renamed);
    }

    /// Downloads this store can reuse without fetching.
    pub fn cached_downloads(&self) -> usize {
        self.fetched.len()
    }

    fn remember(&mut self, url: &str, found: &StoredImage) -> Result<(), String> {
        self.fetched.insert(url.to_owned(), found.clone());
        if !self.persistent {
            return Ok(());
        }
        let mut entries: Vec<CachedDownload> = self
            .fetched
            .iter()
            .map(|(url, image)| CachedDownload {
                url: url.clone(),
                sha256: image.sha256.clone(),
                mime: image.mime.to_owned(),
                derivation: image.derivation,
            })
            .collect();
        entries.sort_by(|a, b| a.url.cmp(&b.url));
        let bytes = serde_json::to_vec(&entries).map_err(|e| e.to_string())?;
        // Replace atomically: a crash leaves the old index or the new one.
        let partial = self.dir.join(format!("{DOWNLOADS_FILE}.part"));
        fs::write(&partial, bytes).map_err(|e| format!("image cache: {e}"))?;
        fs::rename(&partial, self.dir.join(DOWNLOADS_FILE)).map_err(|e| format!("image cache: {e}"))
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    fn fetch<T: MediaFileTransport>(
        &mut self,
        transport: &mut T,
        download: &wiki_source::media_download::ImageDownload,
    ) -> Result<StoredImage, String>
    where
        T::Error: std::fmt::Debug,
    {
        if let Some(found) = self.fetched.get(&download.url) {
            return Ok(found.clone());
        }
        if download.is_svg_original() {
            return self.fetch_svg(transport, download);
        }
        let bytes =
            match transport.get_media(&download.url, download.accept(), download.max_bytes()) {
                Ok(bytes) => bytes,
                Err(error) if T::is_too_large(&error) && download.original.is_none() => {
                    self.oversized.insert(download.url.clone());
                    return Err(format!(
                        "{}: download failed: {error:?}",
                        download.file_title
                    ));
                }
                // Wikimedia's thumbnailer fails on some files, and then refuses
                // to try again for a while; a small original is packed instead,
                // checked against its SHA-1 like any original.
                Err(error) => match download.original_download() {
                    Some(original) => {
                        let found = self.fetch(transport, &original).map_err(|why| {
                            format!(
                                "{}: download failed: {error:?}; its original too: {why}",
                                download.file_title
                            )
                        })?;
                        self.original_fallbacks
                            .push((download.file_title.clone(), format!("{error:?}")));
                        self.remember(&download.url, &found)?;
                        return Ok(found);
                    }
                    None => {
                        // Refused for good, with no original to pack (it is
                        // too large or not a web format): left out, with a
                        // note (owner, 2026-12-12).
                        if T::is_refused(&error) {
                            self.unpackable.insert(download.url.clone());
                        }
                        return Err(format!(
                            "{}: download failed: {error:?}",
                            download.file_title
                        ));
                    }
                },
            };
        let mime = verify_image(download, &bytes).map_err(|error| {
            if matches!(error, ImageDownloadError::DigestMismatch) {
                self.hash_mismatched.insert(download.url.clone());
            }
            format!("{}: image refused: {error:?}", download.file_title)
        })?;
        // Only verified bytes are re-encoded; see `image_reencode`.
        let packed = pack_image(bytes, mime);
        // A large GIF original is packed as a still; anything still above
        // the pack's image limit would be refused when installed.
        if packed.bytes.len() as u64 > MAX_PACK_IMAGE_BYTES {
            return Err(format!(
                "{}: {} bytes after packing, above the pack image limit of {MAX_PACK_IMAGE_BYTES}",
                download.file_title,
                packed.bytes.len()
            ));
        }
        let digest = hex_sha256(&packed.bytes);
        store_object(&self.dir, &digest, &packed.bytes)?;
        let found = StoredImage {
            sha256: digest,
            mime: packed.mime,
            derivation: packed.derivation,
        };
        self.remember(&download.url, &found)?;
        Ok(found)
    }

    /// An SVG original, verified against Wikimedia's hash and kept as a
    /// sanitised vector; if the sanitiser refuses it, its rendering.
    fn fetch_svg<T: MediaFileTransport>(
        &mut self,
        transport: &mut T,
        download: &wiki_source::media_download::ImageDownload,
    ) -> Result<StoredImage, String>
    where
        T::Error: std::fmt::Debug,
    {
        let bytes = transport
            .get_media(&download.url, download.accept(), MAX_IMAGE_BYTES)
            .map_err(|error| {
                if T::is_too_large(&error) {
                    self.oversized.insert(download.url.clone());
                }
                format!("{}: download failed: {error:?}", download.file_title)
            })?;
        let refused = |error| format!("{}: image refused: {error:?}", download.file_title);
        match verify_image(download, &bytes) {
            Ok(_) => {}
            // The wiki's stated hash can name another upload than the one
            // the media host serves (enwiki `File:Freshman's Dream.svg`:
            // two 2012 uploads 4 seconds apart, ordered differently by
            // enwiki and Commons). The unmatched bytes are never packed;
            // Wikimedia's rendering is, checked as any rendering is.
            Err(error @ ImageDownloadError::DigestMismatch) => {
                let Some(rendering) = download.fallback_download() else {
                    self.hash_mismatched.insert(download.url.clone());
                    return Err(refused(error));
                };
                self.svg_fallbacks.push((
                    download.file_title.clone(),
                    "its original did not match the size and SHA-1 the wiki states".into(),
                ));
                let found = self.fetch(transport, &rendering)?;
                self.remember(&download.url, &found)?;
                return Ok(found);
            }
            Err(error) => return Err(refused(error)),
        }
        let found = match sanitize_svg(&bytes) {
            Ok(clean) => {
                let digest = hex_sha256(&clean);
                store_object(&self.dir, &digest, &clean)?;
                StoredImage {
                    sha256: digest,
                    mime: "image/svg+xml",
                    derivation: Some(MediaDerivation::SanitizedSvg),
                }
            }
            Err(reason) => match embedded_png(&bytes).filter(|png| png_decodes(png)) {
                // Only a wrapper around one PNG: that PNG, byte for byte,
                // covered by the SVG's verified hash.
                Some(png) => {
                    let digest = hex_sha256(&png);
                    store_object(&self.dir, &digest, &png)?;
                    StoredImage {
                        sha256: digest,
                        mime: "image/png",
                        derivation: Some(MediaDerivation::EmbeddedPng),
                    }
                }
                None => {
                    let rendering = download
                        .fallback_download()
                        .ok_or_else(|| format!("{}: SVG has no rendering", download.file_title))?;
                    self.svg_fallbacks
                        .push((download.file_title.clone(), format!("{reason:?}")));
                    // The original came, so the network works: a rendering
                    // that fails now is the thumbnailer failing on this
                    // file, and the image is left out (owner, 2026-12-12).
                    match self.fetch(transport, &rendering) {
                        Ok(found) => found,
                        Err(why) => {
                            self.unpackable.insert(download.url.clone());
                            return Err(why);
                        }
                    }
                }
            },
        };
        self.remember(&download.url, &found)?;
        Ok(found)
    }

    /// Maps drawn into the pack so far.
    pub fn maps_drawn(&self) -> usize {
        self.maps_drawn
    }

    /// Of those, maps with OpenStreetMap detail or outlines.
    pub fn maps_with_openstreetmap(&self) -> usize {
        self.maps_with_openstreetmap
    }

    /// Why maps were left as online-only notes, or drawn without some of
    /// their shapes: `(article title, reason)`.
    pub fn map_notices(&self) -> &[(String, String)] {
        &self.map_notices
    }

    /// SVGs packed as their rendering because the sanitiser refused them:
    /// `(file title, reason)`.
    /// Images packed as their original because the rendering could not be
    /// fetched: (file, why).
    pub fn original_fallbacks(&self) -> &[(String, String)] {
        &self.original_fallbacks
    }

    /// Images left out for having no stated licence: (article, file).
    pub fn unverified_left_out(&self) -> &[(String, String)] {
        &self.unverified
    }

    /// Images left out for being too large to download: (article, file).
    /// Images left out because Wikimedia could not render them and their
    /// original could not be packed: (article, file).
    pub fn unrendered_left_out(&self) -> &[(String, String)] {
        &self.unrendered
    }

    pub fn too_large_left_out(&self) -> &[(String, String)] {
        &self.too_large
    }

    /// Images left out for having no stated licence: (article, file).
    pub fn images_left_out(&self) -> &[(String, String)] {
        &self.left_out
    }

    /// Articles renamed after the dump: (title in the dump, title now).
    pub fn renamed_since_dump(&self) -> &[(String, String)] {
        &self.renamed
    }

    pub fn svg_fallbacks(&self) -> &[(String, String)] {
        &self.svg_fallbacks
    }
}

/// One image as stored for a pack.
#[derive(Clone, Debug)]
struct StoredImage {
    sha256: String,
    mime: &'static str,
    derivation: Option<MediaDerivation>,
}

/// Store `bytes` as `dir/digest`, unless an intact copy is already there.
/// Written under another name and renamed, so a crash never leaves a
/// partial file under the digest's name.
fn store_object(dir: &Path, digest: &str, bytes: &[u8]) -> Result<(), String> {
    let path = dir.join(digest);
    if fs::read(&path).is_ok_and(|existing| hex_sha256(&existing) == digest) {
        return Ok(());
    }
    let partial = dir.join(format!("{digest}.part"));
    fs::write(&partial, bytes).map_err(|e| format!("image write: {e}"))?;
    fs::rename(&partial, &path).map_err(|e| format!("image write: {e}"))
}

fn hex_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Render one dump-named revision, attach its image metadata, and download
/// and verify every image it requires into `media`.
pub fn render_dump_article<T>(
    transport: &mut T,
    project: &str,
    language: &str,
    selection: &DumpSelection,
    media: &mut DumpMediaStore,
    maps: Option<&mut MapPlanner>,
) -> Result<Article, DumpPackError>
where
    T: MediaWikiTransport + MediaFileTransport,
    <T as MediaWikiTransport>::Error: std::fmt::Debug,
    <T as MediaFileTransport>::Error: std::fmt::Debug,
{
    let page = &selection.page;
    let fail = |reason: String| DumpPackError::Render {
        title: page.title.clone(),
        reason,
    };
    let requests = WikipediaRequests::new(project).map_err(|e| fail(format!("{e:?}")))?;
    let pinned = OnlineRevision {
        key: ArticleKey {
            project: project.to_owned(),
            page_id: page.page_id,
        },
        title: page.title.clone(),
        namespace: page.namespace,
        revision_id: page.revision_id,
        timestamp: page.timestamp.clone(),
    };
    let url = requests
        .rendered_revision(page.revision_id)
        .map_err(|e| fail(format!("{e:?}")))?;
    let body = get(transport, &url, RENDERED_BYTES).map_err(fail)?;
    if reply_says_revision_is_gone(&body) {
        return Err(DumpPackError::RevisionGone(page.title.clone()));
    }
    if reply_says_revision_text_is_hidden(&body) {
        return Err(DumpPackError::RevisionHidden(page.title.clone()));
    }
    // The same page and revision, perhaps under a newer title: the pack
    // keeps the dump's title, and the rename is reported.
    let (rendered, raw, renamed) = parse_dump_rendered_revision_with_source(&body, &pinned)
        .map_err(|e| match e {
            // This page and revision no longer render as dumped: re-created.
            OnlineArticleError::RevisionMismatch => {
                DumpPackError::RevisionChanged(page.title.clone())
            }
            // The same page and revision under another namespace or title is
            // an identity failure: it fails the build, even in a job.
            OnlineArticleError::IdentityMismatch => {
                DumpPackError::IdentityMismatch(page.title.clone())
            }
            e => fail(format!("rendered revision rejected: {e:?}")),
        })?;
    let mut extracted = extract_rendered_article(&raw).map_err(|e| match e {
        RenderedArticleError::Empty => DumpPackError::EmptyRender(page.title.clone()),
        e => fail(format!("{e:?}")),
    })?;
    let files: Vec<String> = extracted
        .images
        .iter()
        .map(|image| image.file_title.clone())
        .collect();
    let mut images = Vec::with_capacity(files.len());
    for batch in files.chunks(MAX_IMAGE_TITLES) {
        let mut batch = batch.to_vec();
        // An image with no stated licence is never packed: it is left out
        // of the article (the owner's choice, 2026-12-05) and the rest of
        // the batch is asked for again.
        let (assets, downloads) = loop {
            if batch.is_empty() {
                break (Vec::new(), Vec::new());
            }
            let url = requests
                .image_metadata_at(&batch, media.image_width)
                .map_err(|e| fail(format!("{e:?}")))?;
            let body = get(transport, &url, METADATA_BYTES).map_err(fail)?;
            match parse_image_metadata(&body, &batch) {
                Err(MediaMetadataError::MissingLicense(file)) if batch.contains(&file) => {
                    batch.retain(|name| *name != file);
                    extracted.leave_out_image(&file, OmissionCategory::NoLicence);
                    media.left_out.push((page.title.clone(), file));
                }
                Err(e) => return Err(fail(format!("image metadata rejected: {e:?}"))),
                Ok(assets) => {
                    match parse_image_downloads_at(&body, &batch, media.image_width) {
                        Ok(downloads) => break (assets, downloads),
                        // Too large to pack, with no smaller rendering: left
                        // out of the article (the owner's choice,
                        // 2026-12-08), and the rest asked for again.
                        Err(ImageDownloadError::TooLarge) => {
                            let width = media.image_width;
                            let too_large: Vec<String> = batch
                                .iter()
                                .filter(|file| {
                                    matches!(
                                        parse_image_downloads_at(
                                            &body,
                                            std::slice::from_ref(*file),
                                            width
                                        ),
                                        Err(ImageDownloadError::TooLarge)
                                    )
                                })
                                .cloned()
                                .collect();
                            if too_large.is_empty() {
                                return Err(fail("image download rejected: TooLarge".into()));
                            }
                            for file in too_large {
                                batch.retain(|name| *name != file);
                                extracted.leave_out_image(&file, OmissionCategory::TooLarge);
                                media.too_large.push((page.title.clone(), file));
                            }
                        }
                        Err(e) => return Err(fail(format!("image download rejected: {e:?}"))),
                    }
                }
            }
        };
        for (mut asset, download) in assets.into_iter().zip(downloads) {
            let stored = match media.fetch(transport, &download) {
                Ok(stored) => stored,
                // An original whose bytes are not the ones the wiki states
                // (enwiki and Commons can disagree on which of two uploads
                // is current) is never packed: the image is left out, with
                // a note (the owner's choice, 2026-12-06).
                Err(_)
                    if media.hash_mismatched.contains(&download.url)
                        || download
                            .original
                            .as_ref()
                            .is_some_and(|(url, _)| media.hash_mismatched.contains(url)) =>
                {
                    extracted.leave_out_image(&download.file_title, OmissionCategory::Unverifiable);
                    media
                        .unverified
                        .push((page.title.clone(), download.file_title.clone()));
                    continue;
                }
                // Too large to download, even as a rendering: left out,
                // with a note (the owner's choice, 2026-12-08).
                Err(_) if media.oversized.contains(&download.url) => {
                    extracted.leave_out_image(&download.file_title, OmissionCategory::TooLarge);
                    media
                        .too_large
                        .push((page.title.clone(), download.file_title.clone()));
                    continue;
                }
                // No rendering and no original that can be packed: left
                // out, with a note (the owner's choice, 2026-12-12).
                Err(_) if media.unpackable.contains(&download.url) => {
                    extracted
                        .leave_out_image(&download.file_title, OmissionCategory::NotConvertible);
                    media
                        .unrendered
                        .push((page.title.clone(), download.file_title.clone()));
                    continue;
                }
                Err(why) => return Err(fail(why)),
            };
            // The asset now describes the stored bytes; `source_url` still
            // names the original file, and `derivation` says how the bytes
            // were made from it.
            asset.sha256 = Some(stored.sha256);
            asset.mime_type = stored.mime.to_owned();
            asset.derivation = stored.derivation;
            images.push(asset);
        }
    }
    if let Some(planner) = maps {
        collect_article_maps(
            transport, &requests, page,
            // The raw parse output: map settings (`data-*`) are not kept
            // in the stored, sanitised HTML, whose n-th note is map n.
            &raw, planner,
        )?;
    }
    let mut html = rendered.html;
    // The note for each category comes from one table (REM-014.2).
    use wiki_source::reader_document::{leave_out_image_html_noting, omission_note};
    let left_out = media
        .left_out
        .iter()
        .map(|left| (left, omission_note(OmissionCategory::NoLicence)));
    let unverified = media
        .unverified
        .iter()
        .map(|left| (left, omission_note(OmissionCategory::Unverifiable)));
    let too_large = media
        .too_large
        .iter()
        .map(|left| (left, omission_note(OmissionCategory::TooLarge)));
    let unrendered = media
        .unrendered
        .iter()
        .map(|left| (left, omission_note(OmissionCategory::NotConvertible)));
    for ((title, file), note) in left_out
        .chain(unverified)
        .chain(too_large)
        .chain(unrendered)
    {
        if *title == page.title {
            let name = file.trim_start_matches("File:").replace(' ', "_");
            html = leave_out_image_html_noting(&html, &name, note);
        }
    }
    let mut article = assemble_article(&pinned, language, extracted, html, images)
        .map_err(|e| fail(format!("{e:?}")))?;
    if !selection.aliases.is_empty() {
        article.aliases = selection.aliases.clone();
        article.revision.content_sha256 = "0".repeat(64);
        article.revision.content_sha256 =
            wiki_source::enterprise_verified::enterprise_normalize::digest_article(&article)
                .map_err(|e| fail(format!("{e:?}")))?;
    }
    if let Some(now) = renamed {
        media.renamed.push((page.title.clone(), now));
    }
    Ok(article)
}

/// One article's interactive maps, waiting to be drawn.
#[derive(Debug)]
struct ArticleMaps {
    key: ArticleKey,
    title: String,
    frames: Vec<MapFrame>,
    /// Each frame's map-data features (its groups, in order).
    data: Vec<Vec<serde_json::Value>>,
}

/// Collects every article's interactive maps while articles render, so the
/// OpenStreetMap extracts are read once for all of them, then draws them
/// ([`MapPlanner::draw`]).
#[derive(Debug, Default)]
pub struct MapPlanner {
    articles: Vec<ArticleMaps>,
    notices: Vec<(String, String)>,
}

/// Fetch the article's map data for every interactive map of `html`
/// (PACK-003) into `planner`. If the article's maps changed since the
/// pinned revision, nothing is planned and the reason is kept.
fn collect_article_maps<T>(
    transport: &mut T,
    requests: &WikipediaRequests,
    page: &PublicDumpPage,
    html: &str,
    planner: &mut MapPlanner,
) -> Result<(), DumpPackError>
where
    T: MediaWikiTransport,
    <T as MediaWikiTransport>::Error: std::fmt::Debug,
{
    let fail = |reason: String| DumpPackError::Render {
        title: page.title.clone(),
        reason,
    };
    let frames = interactive_maps(html);
    if frames.is_empty() {
        return Ok(());
    }
    let groups: Vec<String> = frames
        .iter()
        .flat_map(|frame| frame.groups.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let data = if groups.is_empty() {
        BTreeMap::new()
    } else {
        let url = requests
            .map_data(page.page_id, &groups)
            .map_err(|e| fail(format!("{e:?}")))?;
        let body = get(transport, &url, METADATA_BYTES).map_err(fail)?;
        match parse_map_data(&body, page.page_id, &groups) {
            Ok(data) => data,
            Err(MapDataError::GroupMismatch(group)) => {
                planner.notices.push((
                    page.title.clone(),
                    format!("map data group {group} is not the pinned revision's"),
                ));
                return Ok(());
            }
            Err(error) => return Err(fail(format!("map data rejected: {error:?}"))),
        }
    };
    let data = frames
        .iter()
        .map(|frame| {
            frame
                .groups
                .iter()
                .filter_map(|group| data.get(group))
                .flatten()
                .cloned()
                .collect()
        })
        .collect();
    planner.articles.push(ArticleMaps {
        key: ArticleKey {
            project: requests.project().to_owned(),
            page_id: page.page_id,
        },
        title: page.title.clone(),
        frames,
        data,
    });
    Ok(())
}

impl MapPlanner {
    /// Draw every planned map from `base` and, where they cover it,
    /// `extracts` (OpenStreetMap). Returns each article's map assets by
    /// `(project, page id)`, in document order; all or none per article. Notices go to `media`.
    pub fn draw(
        mut self,
        base: &NaturalEarth,
        extracts: &[&dyn OsmSource],
        media: &mut DumpMediaStore,
    ) -> Result<BTreeMap<(String, u64), Vec<MediaAsset>>, DumpPackError> {
        let write = |error: String| DumpPackError::Write(error);
        media.map_notices.append(&mut self.notices);
        let plans: Vec<Vec<MapPlan>> = self
            .articles
            .iter()
            .map(|article| {
                article
                    .frames
                    .iter()
                    .zip(&article.data)
                    .map(|(frame, data)| plan_view(frame, data))
                    .collect()
            })
            .collect();
        let requests: Vec<OsmRequest> = plans
            .iter()
            .flatten()
            .map(|plan| OsmRequest {
                bounds: plan.bounds,
                zoom: plan.view.map_or(0, |(_, _, zoom)| zoom),
                shapes: plan.shapes.clone(),
            })
            .collect();
        // Each request takes its detail from the first extract covering it;
        // outlines may come from any extract.
        let mut features: Vec<Option<Vec<OsmFeature>>> = vec![None; requests.len()];
        let mut places: Vec<Vec<OsmPlace>> = vec![Vec::new(); requests.len()];
        let mut shapes: HashMap<String, OsmShape> = HashMap::new();
        if !requests.is_empty() {
            for source in extracts {
                let data = extract(*source, &requests).map_err(write)?;
                for (n, covers) in data.covers.iter().enumerate() {
                    if *covers && features[n].is_none() {
                        features[n] = Some(data.features[n].clone());
                        places[n] = data.places[n].clone();
                    }
                }
                for (id, shape) in data.shapes {
                    shapes.entry(id).or_insert(shape);
                }
            }
        }

        let mut drawn_maps = BTreeMap::new();
        let mut request = 0;
        for article in &self.articles {
            let mut drawn = Vec::with_capacity(article.frames.len());
            let mut complete = true;
            for (n, (frame, data)) in article.frames.iter().zip(&article.data).enumerate() {
                let detail = MapDetail {
                    features: features[request + n].as_deref(),
                    places: &places[request + n],
                    shapes: &shapes,
                };
                match draw_map(base, frame, data, Some(&detail)) {
                    Some(map) => drawn.push(map),
                    None => {
                        media.map_notices.push((
                            article.title.clone(),
                            format!("map {} has no centre and nothing drawable to fit", n + 1),
                        ));
                        complete = false;
                        break;
                    }
                }
            }
            request += article.frames.len();
            if !complete {
                continue;
            }
            let mut assets = Vec::with_capacity(drawn.len());
            for map in drawn {
                if map.omitted_shapes > 0 {
                    media.map_notices.push((
                        article.title.clone(),
                        format!(
                            "{} map outline(s) not in any OpenStreetMap extract, not drawn",
                            map.omitted_shapes
                        ),
                    ));
                }
                let digest = hex_sha256(&map.svg);
                store_object(&media.dir, &digest, &map.svg)
                    .map_err(|e| write(format!("map write: {e}")))?;
                let (lat, lon) = map.centre;
                let (license, creator) = if map.uses_openstreetmap {
                    (MAP_LICENSE_OSM, MAP_CREATOR_OSM)
                } else {
                    (MAP_LICENSE, MAP_CREATOR)
                };
                assets.push(MediaAsset {
                    source_url: format!(
                        "https://www.openstreetmap.org/?mlat={lat:.5}&mlon={lon:.5}#map={}/{lat:.5}/{lon:.5}",
                        map.zoom
                    ),
                    mime_type: "image/svg+xml".into(),
                    sha256: Some(digest),
                    license: license.into(),
                    creator: creator.into(),
                    attribution: format!("{creator}. {license}"),
                    is_av_preview: false,
                    derivation: Some(MediaDerivation::RenderedMap),
                });
                media.maps_drawn += 1;
                if map.uses_openstreetmap {
                    media.maps_with_openstreetmap += 1;
                }
            }
            drawn_maps.insert((article.key.project.clone(), article.key.page_id), assets);
        }
        Ok(drawn_maps)
    }
}

/// Add an article's drawn maps (after its images, in document order) and
/// recompute its content digest.
/// Record each interactive map of `article` the builder did not draw as an
/// accepted omission, `map:<n>` (REM-014.2): its stored note stays, and
/// the article says it is left out. Run after [`attach_maps`]; maps are
/// drawn all or none per article.
pub fn record_undrawn_maps(article: &mut Article) -> Result<(), DumpPackError> {
    let notes = wiki_source::reader_document::stored_map_notes(&article.rendered_html);
    let drawn = article
        .media
        .iter()
        .filter(|asset| asset.derivation == Some(wiki_model::MediaDerivation::RenderedMap))
        .count();
    let before = article.omitted_media.len();
    for n in drawn..notes {
        let file = wiki_source::reader_document::map_image_key(n);
        if !article.omitted_media.iter().any(|left| left.file == file) {
            article.omitted_media.push(wiki_model::MediaOmission {
                file,
                category: OmissionCategory::MapNotDrawn,
            });
        }
    }
    if article.omitted_media.len() == before {
        return Ok(());
    }
    article.revision.content_sha256 = "0".repeat(64);
    article.revision.content_sha256 =
        wiki_source::enterprise_verified::enterprise_normalize::digest_article(article).map_err(
            |e| DumpPackError::Render {
                title: article.title.clone(),
                reason: format!("{e:?}"),
            },
        )?;
    Ok(())
}

pub fn attach_maps(article: &mut Article, maps: Vec<MediaAsset>) -> Result<(), DumpPackError> {
    if maps.is_empty() {
        return Ok(());
    }
    article.media.extend(maps);
    article.revision.content_sha256 = "0".repeat(64);
    article.revision.content_sha256 =
        wiki_source::enterprise_verified::enterprise_normalize::digest_article(article).map_err(
            |e| DumpPackError::Render {
                title: article.title.clone(),
                reason: format!("{e:?}"),
            },
        )?;
    Ok(())
}

/// Identity of a dump-built pack.
pub struct DumpPackIdentity<'a> {
    pub pack_id: &'a str,
    pub project: &'a str,
    /// Dump generation date, e.g. `2026-11-01`.
    pub generation: &'a str,
    /// SHA-256 of the generation's `SHA256SUMS` inventory.
    pub inventory_sha256: &'a str,
    /// SHA-256 of the list of requested titles (the pack definition).
    pub definition_sha256: &'a str,
    pub definition_id: &'a str,
}

/// Write `articles` as a pack tree under `work_dir` and the `.wpack` to
/// `output`. `work_dir` must not exist yet. Every image the articles
/// require is copied from `media` and re-hashed; a missing one fails.
pub fn write_dump_pack(
    articles: &[Article],
    media: &DumpMediaStore,
    identity: &DumpPackIdentity<'_>,
    work_dir: &Path,
    output: &mut impl Write,
) -> Result<(), DumpPackError> {
    let write = |error: String| DumpPackError::Write(error);
    if articles.is_empty() {
        return Err(DumpPackError::InvalidRequest("no articles".into()));
    }
    fs::create_dir(work_dir).map_err(|e| write(format!("work directory: {e}")))?;
    let (required, without_bytes) =
        required_images(articles).map_err(|e| write(format!("{e:?}")))?;
    if let Some(title) = without_bytes.first() {
        return Err(write(format!("{title}: an image has no downloaded bytes")));
    }
    if !required.is_empty() {
        fs::create_dir(work_dir.join(MEDIA_DIR)).map_err(|e| write(e.to_string()))?;
        let mut index = Vec::with_capacity(required.len());
        for (digest, mime) in &required {
            let bytes = fs::read(media.path().join(digest))
                .map_err(|e| write(format!("image {digest}: {e}")))?;
            if hex_sha256(&bytes) != *digest {
                return Err(write(format!("image {digest} changed after download")));
            }
            fs::write(work_dir.join(media_object_path(digest)), &bytes)
                .map_err(|e| write(e.to_string()))?;
            index.push(PackImage {
                sha256: digest.clone(),
                mime: mime.clone(),
                bytes: bytes.len() as u64,
            });
        }
        let encoded = encode_media_index(&index).map_err(|e| write(format!("{e:?}")))?;
        fs::write(work_dir.join(MEDIA_INDEX_OBJECT), encoded).map_err(|e| write(e.to_string()))?;
    }
    let mut shard = Vec::new();
    let mut frames = Vec::new();
    for article in articles {
        let offset = shard.len() as u64;
        append_record_frame(&mut shard, &PageRecord::Article(Box::new(article.clone())))
            .map_err(|e| write(format!("{e:?}")))?;
        frames.push((offset, shard.len() as u64 - offset));
    }
    fs::write(work_dir.join("articles.shard"), &shard).map_err(|e| write(e.to_string()))?;
    let mut catalog = SnapshotCatalog::open(&work_dir.join("catalog.sqlite"))
        .map_err(|e| write(format!("{e:?}")))?;
    for (offset, bytes) in frames {
        catalog
            .insert_verified(work_dir, "articles.shard", offset, bytes)
            .map_err(|e| write(format!("{e:?}")))?;
    }
    drop(catalog);
    let metadata = snapshot_pack_metadata(
        work_dir,
        SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: format!("{}-{}", identity.project, identity.generation),
            manifest_sha256: identity.inventory_sha256.to_owned(),
        },
        identity.definition_sha256,
        "CC-BY-SA-4.0",
    )
    .map_err(|e| write(format!("{e:?}")))?;
    let snapshot: String = identity.generation.chars().filter(|c| *c != '-').collect();
    let manifest = custom_manifest_from_tree(
        work_dir,
        identity.pack_id,
        identity.project,
        &snapshot,
        identity.definition_id,
        metadata,
    )
    .map_err(|e| write(format!("{e:?}")))?;
    write_custom_tree(work_dir, &manifest, output).map_err(|e| write(format!("{e:?}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Cursor;
    use wiki_model::BlockContent;

    const PARSE: &str =
        include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.parse.json");
    const IMAGES: &str =
        include_str!("../../../fixtures/wikimedia/enwiki/hypotenuse-1383416967.images.json");

    /// Replays recorded Action API replies; records every requested URL.
    /// Images are small PNG-signed blobs named after their URL (which no
    /// decoder accepts, so they are packed unchanged), or with `diagrams`
    /// real PNG diagrams; `broken` names one URL that fails.
    struct Replay {
        requests: Vec<String>,
        broken: Option<&'static str>,
        diagrams: bool,
        /// SVG originals served instead of the committed ones, by file name.
        svg: HashMap<String, Vec<u8>>,
        /// A file whose image metadata states no licence.
        unlicensed: Option<&'static str>,
        /// The page's title now, if it was renamed after the dump.
        renamed: Option<&'static str>,
        /// A revision deleted from the wiki since the dump.
        gone: Option<u64>,
        /// A revision whose text was hidden on the wiki since the dump.
        hidden: Option<u64>,
        /// A page re-created since the dump: asking for this dumped
        /// revision answers with the same page ID at a newer revision.
        recreated: Option<(u64, u64)>,
        /// A revision (the dumped page ID and revision) that renders under
        /// namespace 1: the identity disagrees though both IDs match.
        wrong_namespace: Option<(u64, &'static str, u64)>,
        /// A page whose render has no readable text (a soft-redirect stub):
        /// the dumped revision, title and page ID, answered as pinned.
        empty: Option<(u64, &'static str, u64)>,
        /// A revision whose render cannot be fetched at all.
        unreachable: Option<u64>,
        /// A file whose metadata makes it a small PNG original, with a
        /// SHA-1 the bytes served for it do not match.
        mismatched: Option<&'static str>,
        /// A URL part whose download is larger than the cap asked for.
        oversized: Option<&'static str>,
        /// A file whose metadata makes it a 200 MB GIF, 200 px wide:
        /// too large to pack, with no narrower rendering.
        huge_gif: Option<&'static str>,
        /// A URL part Wikimedia refuses to render (HTTP 422).
        refused: Option<&'static str>,
        /// A file whose metadata makes it this GIF original (its size and
        /// SHA-1), served as these bytes.
        animation: Option<(&'static str, u64, Vec<u8>)>,
        /// Other pages the fixture render stands in for, as (revision,
        /// page ID, title now): the render is served under that identity.
        stand_ins: Vec<(u64, u64, &'static str)>,
    }

    fn replay() -> Replay {
        Replay {
            requests: Vec::new(),
            broken: None,
            diagrams: false,
            svg: HashMap::new(),
            unlicensed: None,
            renamed: None,
            gone: None,
            hidden: None,
            recreated: None,
            wrong_namespace: None,
            empty: None,
            unreachable: None,
            mismatched: None,
            oversized: None,
            huge_gif: None,
            refused: None,
            animation: None,
            stand_ins: Vec::new(),
        }
    }

    /// A flat-colour diagram PNG, different for each URL.
    fn diagram_png(url: &str) -> Vec<u8> {
        use image::ImageEncoder;
        let shade = url
            .bytes()
            .fold(0u8, |acc, b| acc.wrapping_mul(31).wrapping_add(b));
        let image = image::RgbaImage::from_fn(400, 300, |x, y| {
            if y == 150 || x % 40 == 0 {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([shade, 120, 255 - shade, 255])
            }
        });
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(image.as_raw(), 400, 300, image::ExtendedColorType::Rgba8)
            .unwrap();
        png
    }

    impl MediaFileTransport for Replay {
        type Error = String;
        fn is_refused(error: &String) -> bool {
            error == "HTTP 422"
        }
        fn get_media(&mut self, url: &str, accept: &str, _max: usize) -> Result<Vec<u8>, String> {
            self.requests.push(url.to_owned());
            assert!(
                wiki_source::media_download::media_url_allowed(url),
                "non-canonical media URL {url}"
            );
            if self.broken.is_some_and(|broken| url.contains(broken)) {
                return Err("HTTP 404".into());
            }
            if self.oversized.is_some_and(|part| url.contains(part)) {
                return Err("ResponseTooLarge".into());
            }
            if self.refused.is_some_and(|part| url.contains(part)) {
                return Err("HTTP 422".into());
            }
            if accept == "image/svg+xml" {
                // The SVG originals, as committed (their SHA-1 is in IMAGES).
                let name = url.rsplit('/').next().unwrap();
                return Ok(self.svg.get(name).cloned().unwrap_or_else(|| {
                    fs::read(
                        Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../../fixtures/wikimedia/commonswiki")
                            .join(name),
                    )
                    .unwrap()
                }));
            }
            if accept == "image/gif" {
                return Ok(self.animation.as_ref().expect("a GIF original").2.clone());
            }
            if accept == "image/png" {
                // A PNG original (`mismatched`): served, as the media host
                // does, as other bytes than the wiki states.
                let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
                png.extend_from_slice(b"another upload");
                return Ok(png);
            }
            assert_eq!(
                accept,
                wiki_source::media_download::RENDERING_ACCEPT,
                "anything else is a rendering"
            );
            if self.diagrams {
                return Ok(diagram_png(url));
            }
            let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
            png.extend_from_slice(url.as_bytes());
            Ok(png)
        }

        fn is_too_large(error: &String) -> bool {
            error == "ResponseTooLarge"
        }
    }

    impl MediaWikiTransport for Replay {
        type Error = String;
        fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
            self.requests.push(url.to_owned());
            let api = WikipediaRequests::new("enwiki").unwrap();
            assert!(api.accepts_transport_url(url), "non-canonical URL {url}");
            if let Some(gone) = self.gone.filter(|_| url.contains("action=parse")) {
                if url.contains(&format!("oldid={gone}&"))
                    || url.ends_with(&format!("oldid={gone}"))
                {
                    // As enwiki answered for a page deleted since the dump.
                    return Ok(format!(
                        "{{\"error\":{{\"code\":\"nosuchrevid\",\"info\":\"There is no revision with ID {gone}.\"}},\"servedby\":\"mw-api-ext\"}}"
                    )
                    .into_bytes());
                }
            }
            if let Some(hidden) = self.hidden.filter(|_| url.contains("action=parse")) {
                if url.contains(&format!("oldid={hidden}&"))
                    || url.ends_with(&format!("oldid={hidden}"))
                {
                    // As enwiki answered for a revision whose text was
                    // deleted since the dump.
                    return Ok(b"{\"error\":{\"code\":\"permissiondenied\",\"info\":\"You don't have permission to view deleted text or changes between deleted revisions.\"},\"servedby\":\"mw-api-ext\"}".to_vec());
                }
            }
            let asks = |oldid: u64| {
                url.contains("action=parse")
                    && (url.contains(&format!("oldid={oldid}&"))
                        || url.ends_with(&format!("oldid={oldid}")))
            };
            if let Some((old, new)) = self.recreated.filter(|(old, _)| asks(*old)) {
                let _ = old;
                return Ok(format!(
                    "{{\"parse\":{{\"title\":\"Recreated page\",\"pageid\":111,\"revid\":{new},\"text\":\"<p>New text.</p>\"}}}}"
                )
                .into_bytes());
            }
            if let Some((old, title, page_id)) = self.wrong_namespace.filter(|(old, ..)| asks(*old))
            {
                return Ok(format!(
                    "{{\"parse\":{{\"title\":\"{title}\",\"ns\":1,\"pageid\":{page_id},\"revid\":{old},\"text\":\"<p>Talk text.</p>\"}}}}"
                )
                .into_bytes());
            }
            if let Some((old, title, page_id)) = self.empty.filter(|(old, ..)| asks(*old)) {
                return Ok(format!(
                    "{{\"parse\":{{\"title\":\"{title}\",\"pageid\":{page_id},\"revid\":{old},\"text\":\"<div class=\\\"mw-parser-output\\\"></div>\"}}}}"
                )
                .into_bytes());
            }
            if self.unreachable.is_some_and(asks) {
                return Err("connection reset".to_owned());
            }
            if let Some((old, page_id, now)) =
                self.stand_ins.iter().copied().find(|(old, ..)| asks(*old))
            {
                return Ok(PARSE
                    .replacen("\"pageid\":251366", &format!("\"pageid\":{page_id}"), 1)
                    .replacen("\"revid\":1383416967", &format!("\"revid\":{old}"), 1)
                    .replacen(
                        "\"title\":\"Hypotenuse\"",
                        &format!("\"title\":\"{now}\""),
                        1,
                    )
                    .into_bytes());
            }
            if url.contains("action=parse") {
                // The recorded reply, whatever revision is asked for.
                Ok(match self.renamed {
                    Some(now) => PARSE.replacen(
                        "\"title\":\"Hypotenuse\"",
                        &format!("\"title\":{}", serde_json::to_string(now).unwrap()),
                        1,
                    ),
                    None => PARSE.to_owned(),
                }
                .into_bytes())
            } else if url.contains("prop=imageinfo") && self.diagrams {
                // SVGs too large to keep as vectors: packed as renderings.
                Ok(IMAGES
                    .replace("\"size\":3328", "\"size\":4194305")
                    .replace("\"size\":531", "\"size\":4194305")
                    .replace("\"size\":16278", "\"size\":4194305")
                    .into_bytes())
            } else if let Some((file, width, gif)) = self
                .animation
                .as_ref()
                .filter(|_| url.contains("prop=imageinfo"))
            {
                let mut reply: serde_json::Value = serde_json::from_str(IMAGES).unwrap();
                for page in reply["query"]["pages"].as_array_mut().unwrap() {
                    if page["title"] == *file {
                        let info = &mut page["imageinfo"][0];
                        info["mime"] = "image/gif".into();
                        info["width"] = (*width).into();
                        info["size"] = (gif.len() as u64).into();
                        info["sha1"] = format!("{:x}", sha1::Sha1::digest(gif)).into();
                    }
                }
                Ok(reply.to_string().into_bytes())
            } else if let Some(huge) = self.huge_gif.filter(|_| url.contains("prop=imageinfo")) {
                let mut reply: serde_json::Value = serde_json::from_str(IMAGES).unwrap();
                for page in reply["query"]["pages"].as_array_mut().unwrap() {
                    if page["title"] == huge {
                        let info = &mut page["imageinfo"][0];
                        info["mime"] = "image/gif".into();
                        info["width"] = 200.into();
                        info["size"] = 200_000_000u64.into();
                    }
                }
                Ok(reply.to_string().into_bytes())
            } else if url.contains("prop=imageinfo") && self.unlicensed.is_some() {
                // Only the files asked for, one of them with no licence.
                let asked: Vec<String> = url::Url::parse(url)
                    .unwrap()
                    .query_pairs()
                    .find(|(key, _)| key == "titles")
                    .map(|(_, titles)| titles.split('|').map(str::to_owned).collect())
                    .unwrap();
                let mut reply: serde_json::Value = serde_json::from_str(IMAGES).unwrap();
                let pages = reply["query"]["pages"].as_array_mut().unwrap();
                pages.retain(|page| asked.iter().any(|title| page["title"] == title.as_str()));
                for page in pages {
                    if Some(page["title"].as_str().unwrap()) == self.unlicensed {
                        page["imageinfo"][0]["extmetadata"]
                            .as_object_mut()
                            .unwrap()
                            .remove("LicenseShortName");
                    }
                }
                Ok(reply.to_string().into_bytes())
            } else if let Some(file) = self.mismatched.filter(|_| url.contains("prop=imageinfo")) {
                // enwiki's record of `File:Asymmetric trinoid.png`: a
                // 308 px, 11,428-byte PNG that Commons does not serve.
                let mut reply: serde_json::Value = serde_json::from_str(IMAGES).unwrap();
                for page in reply["query"]["pages"].as_array_mut().unwrap() {
                    if page["title"] == file {
                        let info = &mut page["imageinfo"][0];
                        info["mime"] = "image/png".into();
                        info["width"] = 308.into();
                        info["size"] = 11428.into();
                        info["sha1"] = "f71b93782d953d886035649b3fe4fe8cb2b0b9da".into();
                    }
                }
                Ok(reply.to_string().into_bytes())
            } else if url.contains("prop=imageinfo") {
                Ok(IMAGES.as_bytes().to_vec())
            } else {
                Err(format!("unexpected request {url}"))
            }
        }
    }

    fn dump(revision: u64) -> (Vec<u8>, DumpChecksum) {
        let xml = format!(
            "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
             <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>{revision}</id><timestamp>2026-11-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Hypotenuses</title><ns>0</ns><id>99</id><redirect title=\"Hypotenuse\" /><revision><id>5</id><timestamp>2020-01-01T00:00:00Z</timestamp><text>#REDIRECT</text></revision></page>\
             <page><title>Talk:Hypotenuse</title><ns>1</ns><id>7</id><revision><id>6</id><timestamp>2020-01-01T00:00:00Z</timestamp><text>t</text></revision></page>\
             </mediawiki>"
        );
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        (bytes, member)
    }

    fn select(
        bytes: &[u8],
        member: &DumpChecksum,
        titles: &[&str],
    ) -> Result<Vec<DumpSelection>, DumpPackError> {
        let titles: Vec<String> = titles.iter().map(|t| (*t).to_owned()).collect();
        select_dump_pages(
            Cursor::new(bytes),
            member,
            "enwiki",
            &titles,
            1 << 20,
            1 << 20,
        )
    }

    fn geometry_definition(member: &DumpChecksum) -> crate::pack_build::PackDefinition {
        crate::pack_build::PackDefinition {
            schema: 1,
            definition_id: "geometry-basics".into(),
            pack_id: "geometry-basics".into(),
            name: "Geometry basics".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: crate::pack_build::DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: vec!["Hypotenuse".into()],
            exclude: Vec::new(),
            categories: None,
            image_width: None,
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Replays like [`Replay`] but "crashes" (panics, as a killed process
    /// would stop) at media request number `crash_at`.
    struct Crashing {
        inner: Replay,
        media: usize,
        crash_at: Option<usize>,
    }

    impl MediaWikiTransport for Crashing {
        type Error = String;
        fn get(&mut self, url: &str, max: usize) -> Result<Vec<u8>, String> {
            self.inner.get(url, max)
        }
    }

    impl MediaFileTransport for Crashing {
        type Error = String;
        fn get_media(&mut self, url: &str, accept: &str, max: usize) -> Result<Vec<u8>, String> {
            self.media += 1;
            if Some(self.media) == self.crash_at {
                panic!("simulated process interruption");
            }
            self.inner.get_media(url, accept, max)
        }
    }

    /// PACK-006 accept: a build interrupted mid-way leaves a recoverable job
    /// and no pack; resuming reuses verified downloads and produces a pack
    /// that verifies and installs.
    #[test]
    fn an_interrupted_build_job_resumes_and_never_offers_a_partial_pack() {
        use crate::build_job::{BuildJob, JobError, JobState, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("build-job");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let job = BuildJob::create(
            &dir.join("jobs"),
            "geometry-1",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        assert_eq!(job.record().unwrap().state, JobState::Queued);

        // The process "dies" while downloading the third image.
        let mut crashing = Crashing {
            inner: replay(),
            media: 0,
            crash_at: Some(3),
        };
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            job.run(
                &mut crashing,
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
        }));
        assert!(crashed.is_err());
        let after_crash = job.record().unwrap();
        assert_eq!(
            after_crash.state,
            JobState::Running,
            "as a killed process leaves it"
        );
        assert_eq!(job.artifacts().unwrap(), None, "no pack is offered");
        assert!(!job.dir().join("pack.wpack").exists());
        assert!(
            job.dir().join("resume/selection.json").exists(),
            "the member's selection is kept for the next attempt"
        );

        // A fresh "running" job is not taken over by accident.
        let reopened = BuildJob::open(job.dir()).unwrap();
        assert!(matches!(
            reopened.run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {}
            ),
            Err(JobError::Busy { .. })
        ));
        // Resuming: the two images verified before the crash are reused.
        let mut resumed = Crashing {
            inner: replay(),
            media: 0,
            crash_at: None,
        };
        let report = reopened
            .run(
                &mut resumed,
                &MapSources::default(),
                Takeover::Force,
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(
            resumed.media, 1,
            "only the image that never arrived is fetched"
        );
        assert_eq!(report.images, 3);
        let record = reopened.record().unwrap();
        assert_eq!(record.state, JobState::Succeeded);
        assert_eq!(record.attempts, 2);
        assert_eq!(record.report.as_ref(), Some(&report));
        for gone in ["pack.wpack.part", "pack.wpack", ".output.part", "work"] {
            assert!(!reopened.dir().join(gone).exists(), "{gone}");
        }
        assert!(
            !reopened.dir().join("resume").exists(),
            "nothing is left to resume"
        );

        // The artifact set verifies and installs.
        let set = reopened.artifacts().unwrap().unwrap();
        assert_eq!(set.files.len(), 2, "an article pack and its image volume");
        assert_eq!(record.outputs.len(), 2);
        // REM-013.4: "installed" is what the set really takes in a library:
        // its files plus the library's own database rows for it.
        drop(wiki_store::library::Library::open(&dir.join("library"), &[]).unwrap());
        let empty = tree_bytes(&dir.join("library"));
        install_set(&dir.join("library"), &set);
        let grown = tree_bytes(&dir.join("library")) - empty;
        assert!(grown > set.files.iter().map(|f| f.output.bytes).sum::<u64>());
        assert_eq!(report.installed_bytes, grown, "the reported installed size");
        // The log tells the story.
        let events: Vec<String> = reopened
            .log_lines()
            .iter()
            .map(|line| line["event"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            events,
            [
                "created",
                "run started",
                "resuming an interrupted run",
                "run started",
                "built",
                "succeeded"
            ]
        );
        assert_eq!(
            reopened.run(
                &mut replay(),
                &MapSources::default(),
                Takeover::Force,
                &mut |_| {}
            ),
            Err(JobError::AlreadySucceeded)
        );

        // A set with a damaged or missing file is not offered either.
        let volume = set.files[0].path.clone();
        let kept = fs::read(&volume).unwrap();
        fs::write(&volume, b"not a pack").unwrap();
        assert_eq!(reopened.artifacts().unwrap(), None);
        let mut flipped = kept.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        fs::write(&volume, &flipped).unwrap();
        assert_eq!(reopened.artifacts().unwrap(), None, "a changed image byte");
        fs::remove_file(&volume).unwrap();
        assert_eq!(reopened.artifacts().unwrap(), None);
        fs::write(&volume, &kept).unwrap();
        assert_eq!(reopened.artifacts().unwrap(), Some(set));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Install every file of `set`, in its order, into the current library
    /// at `root`, as the apps' stream install does (the files stay put).
    fn install_set(root: &Path, set: &crate::build_job::ArtifactSet) {
        let library = wiki_store::library::Library::open(root, &[]).unwrap();
        for file in &set.files {
            let input = fs::File::open(&file.path).unwrap();
            let installed = library
                .install(input, u64::MAX, |summary| {
                    summary.trust == wiki_pack_format::v2::signature::Trust::Custom
                })
                .unwrap_or_else(|e| panic!("{}: {e:?}", file.output.file));
            assert_eq!(installed.digest, file.output.digest);
            assert!(file.path.exists(), "the job keeps its artifact");
        }
    }

    /// REM-002 (F02): what a normal build job offers installs, through the
    /// current library both apps use, and reads offline with its images. No
    /// step here that production does not take.
    #[test]
    fn a_finished_build_jobs_output_installs_in_the_current_library() {
        use crate::build_job::{BuildJob, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("build-job-v2");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let job = BuildJob::create(
            &dir.join("jobs"),
            "geometry-v2",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        let report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(report.images, 3);
        let library_root = dir.join("library");
        let set = job.artifacts().unwrap().unwrap();
        install_set(&library_root, &set);
        // Reopened, as after a restart.
        let library = wiki_store::library::Library::open(&library_root, &[]).unwrap();
        let packs = library.packs().unwrap();
        assert_eq!(packs.len(), 2);
        assert!(packs.iter().all(|pack| pack.publisher.is_none()), "custom");
        let articles = packs
            .iter()
            .find(|pack| pack.kind == wiki_pack_format::v2::manifest::PackKind::Articles)
            .unwrap();
        assert!(
            articles.lineage.contains("geometry-basics"),
            "{}",
            articles.lineage
        );
        let article = library.article("enwiki", 251366).unwrap().unwrap();
        assert_eq!(article.title, "Hypotenuse");
        assert_eq!(article.media.len(), 3);
        for media in &article.media {
            let sha256 = media.sha256.as_deref().unwrap();
            assert!(library.image(sha256).unwrap().is_some(), "{sha256}");
        }
        let hits = library
            .search("hypotenuse", 10, wiki_store::search_index::TermMatch::All)
            .unwrap();
        assert_eq!(hits.len(), 1);
        // Best effort: Windows keeps the open library's files.
        let _ = fs::remove_dir_all(&dir);
    }

    /// REM-002: a run that stopped after its pack was built but before it
    /// was converted only converts on the next run (nothing is fetched or
    /// rendered again), and so does a job the earlier builder finished
    /// with only a legacy-format pack.
    #[test]
    fn a_built_but_unconverted_job_only_converts_when_run_again() {
        use crate::build_job::{BuildJob, JobState, Takeover};
        use crate::pack_build::{build_pack_with, BuildControl, MapSources};
        let (bytes, member) = dump(1383416967);
        let dir = scratch("build-job-convert");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = geometry_definition(&member);
        let job =
            BuildJob::create(&dir.join("jobs"), "geometry-c", &definition, &member_path).unwrap();
        let report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        let finished = job.artifacts().unwrap().unwrap();
        // Rewind the job to where a crash during conversion leaves it: the
        // verified built pack, its report, and a half-written output.
        let legacy = |state: &str, built: bool| {
            let _ = fs::remove_dir_all(dir.join("legacy-work"));
            build_pack_with(
                &definition,
                &member_path,
                &dir.join("legacy-work"),
                &job.dir().join("pack.wpack"),
                &mut replay(),
                &MapSources::default(),
                &mut |_| {},
                &BuildControl {
                    image_cache: Some(&job.dir().join("images")),
                    resume: None,
                    cancelled: &|| false,
                    leave_out_unavailable: true,
                },
            )
            .unwrap();
            fs::remove_dir_all(job.dir().join("output")).unwrap();
            fs::create_dir(job.dir().join(".output.part")).unwrap();
            fs::write(job.dir().join(".output.part/stray.wpack"), b"half").unwrap();
            let path = job.dir().join("job.json");
            let mut record: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            record["state"] = state.into();
            record["outputs"] = serde_json::json!([]);
            record["updated_at"] = 0.into();
            if built {
                record["built"] = record["report"].take();
            }
            fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        };
        for (state, built) in [("running", true), ("succeeded", false)] {
            legacy(state, built);
            assert_eq!(job.artifacts().unwrap(), None, "{state}: nothing offered");
            let again = job
                .run(
                    &mut Offline,
                    &MapSources::default(),
                    Takeover::IfStale,
                    &mut |_| panic!("nothing is built again"),
                )
                .unwrap();
            assert_eq!(again, report);
            let record = job.record().unwrap();
            assert_eq!(record.state, JobState::Succeeded);
            assert_eq!(record.built, None);
            assert_eq!(
                job.artifacts().unwrap().as_ref(),
                Some(&finished),
                "{state}"
            );
            for gone in ["pack.wpack", ".output.part"] {
                assert!(!job.dir().join(gone).exists(), "{state}: {gone}");
            }
            assert!(job
                .log_lines()
                .iter()
                .any(|line| line["event"] == "converting the pack built earlier"));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A series-input job (an official series' build, for `convert-v2`)
    /// stops at its verified built pack and offers nothing to install.
    #[test]
    fn a_series_input_job_keeps_its_built_pack_for_conversion_only() {
        use crate::build_job::{BuildJob, JobError, JobState, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("build-job-series");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let job = BuildJob::create_series_input(
            &dir.join("jobs"),
            "geometry-s",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        assert_eq!(job.series_input_pack().unwrap(), None, "not built yet");
        let report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        let record = job.record().unwrap();
        assert_eq!(record.state, JobState::Succeeded);
        assert!(record.series_input && record.outputs.is_empty());
        assert_eq!(record.report.as_ref(), Some(&report));
        assert_eq!(job.artifacts().unwrap(), None, "nothing to install");
        assert!(!job.dir().join("output").exists());
        let built = job.series_input_pack().unwrap().unwrap();
        // It is exactly what the series conversion reads.
        let converted = crate::convert_v2::convert(
            &[crate::convert_v2::SubjectInput {
                subject: "geometry".into(),
                packs: vec![built.clone()],
            }],
            &dir.join("series"),
            &crate::convert_v2::ConvertOptions::default(),
        )
        .unwrap();
        assert_eq!(converted.packs.len(), 2);
        assert_eq!(
            job.run(
                &mut replay(),
                &MapSources::default(),
                Takeover::Force,
                &mut |_| {}
            ),
            Err(JobError::AlreadySucceeded)
        );
        fs::write(&built, b"damaged").unwrap();
        assert_eq!(job.series_input_pack().unwrap(), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_cancelled_build_job_keeps_nothing_half_written_and_can_run_again() {
        use crate::build_job::{BuildJob, JobError, JobState, Takeover};
        use crate::pack_build::{BuildProgress, MapSources};
        let (bytes, member) = dump(1383416967);
        let dir = scratch("build-job-cancel");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let job = BuildJob::create(
            &dir.join("jobs"),
            "geometry-2",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        // Cancelled from "another process" while the article is rendered.
        let other = BuildJob::open(job.dir()).unwrap();
        let result = job.run(
            &mut replay(),
            &MapSources::default(),
            Takeover::IfStale,
            &mut |step| {
                if matches!(step, BuildProgress::Article { .. }) {
                    other.cancel().unwrap();
                }
            },
        );
        assert_eq!(result, Err(JobError::Cancelled));
        let record = job.record().unwrap();
        assert_eq!(record.state, JobState::Cancelled);
        assert_eq!(job.artifacts().unwrap(), None);
        assert!(!job.dir().join("pack.wpack.part").exists());
        // Run again: what the cancelled run downloaded is reused.
        let mut counted = Crashing {
            inner: replay(),
            media: 0,
            crash_at: None,
        };
        job.run(
            &mut counted,
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(counted.media, 0, "the cancelled run's downloads were kept");
        assert!(job.artifacts().unwrap().is_some());

        // A failed run records why, offers nothing, and can run again.
        let failing = BuildJob::create(
            &dir.join("jobs"),
            "geometry-3",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        let mut broken = replay();
        broken.broken = Some("Pythagorean.svg");
        let failed = failing.run(
            &mut broken,
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        );
        assert!(matches!(failed, Err(JobError::Build(_))), "{failed:?}");
        let record = failing.record().unwrap();
        assert_eq!(record.state, JobState::Failed);
        assert!(record.error.as_deref().unwrap().contains("Pythagorean.svg"));
        assert_eq!(failing.artifacts().unwrap(), None);
        failing
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        assert!(failing.artifacts().unwrap().is_some());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// PACK-002: a definition can choose its articles by category from the
    /// same dump generation's SQL tables; the tables are pinned by SHA-256
    /// and nothing is fetched until the selection is final.
    #[test]
    fn a_definition_builds_the_articles_its_categories_select() {
        use crate::dump_categories::fixtures::{gz, link, page};
        use crate::dump_categories::{
            CATEGORYLINKS, LINKTARGET, PAGE, PAGE_PROPS, REDIRECT, TABLE_NAMES,
        };
        use crate::pack_build::{
            build_pack, BuildProgress, CategoryTopic, DumpSource, MapSources, PackDefinition,
        };
        let (bytes, member) = dump(1383416967);
        let dir = std::env::temp_dir().join(format!(
            "pack-topic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let tables = CategoryTopic::tables_in(&dir, "enwiki", "2026-11-01");
        gz(
            &tables.page,
            &PAGE,
            &[
                page(251366, 0, "Hypotenuse", false),
                page(99, 0, "Hypotenuses", true),
                page(1000, 14, "Triangle_geometry", false),
            ],
        );
        gz(
            &tables.linktarget,
            &LINKTARGET,
            &["(1,14,'Triangle_geometry')".into()],
        );
        gz(
            &tables.categorylinks,
            &CATEGORYLINKS,
            &[link(251366, "page", 1), link(99, "page", 1)],
        );
        gz(
            &tables.redirect,
            &REDIRECT,
            &["(99,0,'Hypotenuse','','')".into()],
        );
        gz(&tables.page_props, &PAGE_PROPS, &[]);
        let digest = |path: &Path| format!("{:x}", Sha256::digest(fs::read(path).unwrap()));
        let files = [
            &tables.page,
            &tables.linktarget,
            &tables.categorylinks,
            &tables.redirect,
            &tables.page_props,
        ];
        let pinned: std::collections::BTreeMap<String, String> = TABLE_NAMES
            .iter()
            .zip(files)
            .map(|(name, path)| ((*name).to_owned(), digest(path)))
            .collect();
        let mut definition = PackDefinition {
            schema: 1,
            definition_id: "triangles".into(),
            pack_id: "triangles".into(),
            name: "Triangles".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: Vec::new(),
            exclude: Vec::new(),
            categories: Some(CategoryTopic {
                roots: vec!["Category:Triangle geometry".into()],
                depth: 0,
                page_limit: 10,
                include_page_ids: Vec::new(),
                exclude_page_ids: Vec::new(),
                exclude_categories: Vec::new(),
                tables: pinned.clone(),
                related: None,
            }),
            image_width: None,
        };
        let mut steps = Vec::new();
        let report = build_pack(
            &definition,
            &member_path,
            &dir.join("tree"),
            &dir.join("triangles.wpack"),
            &mut replay(),
            &MapSources::default(),
            &mut |step| steps.push(step),
        )
        .unwrap();
        assert!(matches!(
            steps.first(),
            Some(BuildProgress::ResolvingTopic {
                table: "page",
                pass: 1
            })
        ));
        // The member and its redirect are one article.
        assert_eq!(report.articles, 1);
        assert_eq!(report.topic_pages, Some(1));
        assert_eq!(
            report.topic_manifest_sha256.as_ref().map(String::len),
            Some(64)
        );

        // PACK-004 accept with category selection: the pack verifies,
        // installs, is found offline and renders every image from itself.
        let pack = fs::read(dir.join("triangles.wpack")).unwrap();
        let manifest =
            wiki_pack_format::container::verify_container(&mut Cursor::new(&pack)).unwrap();
        assert_eq!(manifest.pack_id, "triangles");
        let staged = staged_pack(&dir.join("library"), &pack);
        let catalog = SnapshotCatalog::open_read_only(&staged.join("catalog.sqlite")).unwrap();
        let found = catalog
            .search_title_prefix(&staged, "enwiki", "Hypot", 10)
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key.page_id, 251366);
        assert!(!found[0].media.is_empty());
        for asset in &found[0].media {
            let digest = asset.sha256.as_deref().unwrap();
            assert!(wiki_store::pack_media::read_pack_image(&staged, digest)
                .unwrap()
                .is_some());
        }

        // A table that is not the pinned one stops the build before any
        // request is made or anything is written.
        let mut changed = pinned;
        changed.insert("categorylinks".into(), "0".repeat(64));
        definition.categories.as_mut().unwrap().tables = changed;
        let mut transport = replay();
        let error = build_pack(
            &definition,
            &member_path,
            &dir.join("tree-2"),
            &dir.join("triangles-2.wpack"),
            &mut transport,
            &MapSources::default(),
            &mut |_| {},
        )
        .unwrap_err();
        assert!(format!("{error:?}").contains("categorylinks"), "{error:?}");
        assert!(transport.requests.is_empty());
        assert!(!dir.join("triangles-2.wpack").exists());
        // Best effort: Windows keeps the open library's files.
        let _ = fs::remove_dir_all(&dir);
    }

    /// PACK-004 accept: a definition builds through the library pipeline
    /// into a `.wpack` that installs, is found by offline search, renders
    /// with every image local, and whose report is measured.
    #[test]
    fn a_definition_builds_a_pack_that_installs_searches_and_renders_offline() {
        use crate::pack_build::{
            build_pack, BuildProgress, DumpSource, MapSources, PackDefinition,
        };
        let (bytes, member) = dump(1383416967);
        let dir = std::env::temp_dir().join(format!(
            "pack-build-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = PackDefinition {
            schema: 1,
            definition_id: "geometry-basics".into(),
            pack_id: "geometry-basics".into(),
            name: "Geometry basics".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            // The redirect and its target are one article; an excluded
            // title the dump lacks is never asked for.
            include: vec!["Hypotenuses".into(), "hypotenuse".into(), "Cathetus".into()],
            exclude: vec!["Cathetus".into()],
            categories: None,
            image_width: None,
        };
        let mut steps = Vec::new();
        let output = dir.join("geometry.wpack");
        let report = build_pack(
            &definition,
            &member_path,
            &dir.join("tree"),
            &output,
            &mut replay(),
            &MapSources::default(),
            &mut |step| steps.push(step),
        )
        .unwrap();
        assert!(matches!(
            steps.first(),
            Some(BuildProgress::ReadingSource { .. })
        ));
        assert_eq!(steps.last(), Some(&BuildProgress::Writing));
        assert!(
            !dir.join("tree-images").exists(),
            "downloads are cleaned up"
        );

        // The report is measured from what was written.
        assert_eq!(report.articles, 1);
        assert_eq!((report.image_references, report.images), (3, 3));
        assert_eq!(report.definition_sha256, definition.sha256());
        assert_eq!(report.source_bytes, bytes.len() as u64);
        assert_eq!(report.pack_bytes, fs::metadata(&output).unwrap().len());
        assert!(report.downloaded_bytes > report.media_bytes);
        assert_eq!(
            report.article_bytes,
            fs::metadata(dir.join("tree/articles.shard")).unwrap().len()
        );
        assert!(report.media_bytes > 0 && report.index_bytes > 0);
        assert!(
            report.installed_bytes
                >= report.article_bytes + report.media_bytes + report.index_bytes
        );
        assert_eq!(report.deduplicated_bytes, 0, "one article shares nothing");

        // The pack verifies, records the definition, and installs.
        let pack = fs::read(&output).unwrap();
        let manifest =
            wiki_pack_format::container::verify_container(&mut Cursor::new(&pack)).unwrap();
        assert_eq!(manifest.pack_id, "geometry-basics");
        assert_eq!(manifest.metadata.source.kind, SourceKind::PublicDump);
        let staged = staged_pack(&dir.join("library"), &pack);
        // Offline search finds it by a prefix and by its redirect.
        let catalog = SnapshotCatalog::open_read_only(&staged.join("catalog.sqlite")).unwrap();
        let found = catalog
            .search_title_prefix(&staged, "enwiki", "Hypot", 10)
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].revision.revision_id, 1383416967);
        assert!(catalog
            .resolve_title(&staged, "enwiki", "Hypotenuses")
            .unwrap()
            .is_some());
        // It renders with every image served from the installed pack.
        let document = wiki_source::reader_document::reader_document(
            &found[0],
            wiki_source::reader_document::ReaderTheme::Light,
        );
        for asset in &found[0].media {
            let digest = asset.sha256.as_deref().unwrap();
            assert!(document.contains(&format!("https://foundation.invalid/media/{digest}")));
            assert!(wiki_store::pack_media::read_pack_image(&staged, digest)
                .unwrap()
                .is_some());
        }

        // A rebuild into a used output is refused and leaves it intact.
        assert!(matches!(
            build_pack(
                &definition,
                &member_path,
                &dir.join("tree2"),
                &output,
                &mut replay(),
                &MapSources::default(),
                &mut |_| {},
            ),
            Err(DumpPackError::InvalidRequest(_))
        ));
        assert_eq!(fs::read(&output).unwrap(), pack);
        // Best effort: Windows keeps the open library's files.
        let _ = fs::remove_dir_all(&dir);
    }

    /// Refuses every request: a build that needs the network fails.
    struct Offline;
    impl MediaWikiTransport for Offline {
        type Error = String;
        fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
            Err(format!("offline: {url}"))
        }
    }
    impl MediaFileTransport for Offline {
        type Error = String;
        fn get_media(&mut self, url: &str, _accept: &str, _max: usize) -> Result<Vec<u8>, String> {
            Err(format!("offline: {url}"))
        }
    }

    #[test]
    fn a_resumed_build_reuses_its_checked_selection_and_finished_articles() {
        use crate::pack_build::{
            build_pack_with, BuildControl, DumpSource, MapSources, PackDefinition,
        };
        let (bytes, member) = dump(1383416967);
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = PackDefinition {
            schema: 1,
            definition_id: "geometry-resume".into(),
            pack_id: "geometry-resume".into(),
            name: "Geometry".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: vec!["Hypotenuses".into(), "hypotenuse".into()],
            exclude: Vec::new(),
            categories: None,
            image_width: None,
        };
        let images = dir.path().join("images");
        let resume = dir.path().join("resume");
        let control = BuildControl {
            image_cache: Some(&images),
            resume: Some(&resume),
            cancelled: &|| false,
            leave_out_unavailable: false,
        };
        let build =
            |attempt: &str,
             transport: &mut dyn FnMut(
                &Path,
                &Path,
            )
                -> Result<crate::pack_build::BuildReport, DumpPackError>| {
                transport(
                    &dir.path().join(format!("tree-{attempt}")),
                    &dir.path().join(format!("{attempt}.wpack")),
                )
            };
        let mut online = |tree: &Path, out: &Path| {
            build_pack_with(
                &definition,
                &member_path,
                tree,
                out,
                &mut replay(),
                &MapSources::default(),
                &mut |_| {},
                &control,
            )
        };
        let mut offline = |tree: &Path, out: &Path| {
            build_pack_with(
                &definition,
                &member_path,
                tree,
                out,
                &mut Offline,
                &MapSources::default(),
                &mut |_| {},
                &control,
            )
        };

        // A first attempt keeps the selection and the finished article.
        assert_eq!(build("one", &mut online).unwrap().articles, 1);
        let article = resume.join("articles/251366-1383416967.json");
        assert!(resume.join("selection.json").exists() && article.exists());

        // The next needs nothing from the network.
        let again = build("two", &mut offline).unwrap();
        assert_eq!((again.articles, again.images), (1, 3));

        // The kept selection is what a resumed attempt uses: changed here,
        // its change shows in the article rendered again from it.
        fs::remove_dir_all(resume.join("articles")).unwrap();
        let selection = fs::read_to_string(resume.join("selection.json")).unwrap();
        assert!(selection.contains(r#""aliases":["Hypotenuses"]"#));
        fs::write(
            resume.join("selection.json"),
            selection.replace(r#""aliases":["Hypotenuses"]"#, r#""aliases":[]"#),
        )
        .unwrap();
        build("three", &mut online).unwrap();
        let rendered: wiki_model::Article =
            serde_json::from_slice(&fs::read(&article).unwrap()).unwrap();
        assert!(rendered.aliases.is_empty());

        // A kept article whose image is gone, or changed, is rendered again.
        let digest = rendered.media[0].sha256.clone().unwrap();
        fs::write(images.join(&digest), b"changed").unwrap();
        assert!(
            build("four", &mut offline).is_err(),
            "the image must be fetched again"
        );
        build("five", &mut online).unwrap();

        // A member whose bytes changed is decoded again, and refused.
        let mut changed = bytes.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        fs::write(&member_path, &changed).unwrap();
        assert!(build("six", &mut online).is_err());
    }

    #[test]
    fn a_resumed_build_keeps_the_notices_of_articles_finished_before_the_stop() {
        resume_after_a_stop_with_sidecars(false);
    }

    #[test]
    fn a_resumed_build_renders_again_an_article_whose_notices_file_is_missing() {
        resume_after_a_stop_with_sidecars(true);
    }

    fn resume_after_a_stop_with_sidecars(lose_sidecars: bool) {
        use crate::pack_build::{
            build_pack_with, BuildControl, DumpSource, MapSources, PackDefinition,
        };
        use std::cell::Cell;
        // Four pages, each renamed since the dump and each with an image
        // left out for having no stated licence.
        let xml = "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
             <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>1383416967</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Cathetus</title><ns>0</ns><id>301</id><revision><id>9001</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Chord</title><ns>0</ns><id>302</id><revision><id>9002</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Secant</title><ns>0</ns><id>303</id><revision><id>9003</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             </mediawiki>";
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = PackDefinition {
            schema: 1,
            definition_id: "geometry-notices".into(),
            pack_id: "geometry-notices".into(),
            name: "Geometry".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: vec![
                "Hypotenuse".into(),
                "Cathetus".into(),
                "Chord".into(),
                "Secant".into(),
            ],
            exclude: Vec::new(),
            categories: None,
            image_width: None,
        };
        let transport = || Replay {
            unlicensed: Some("File:Pythagorean.svg"),
            renamed: Some("Hypotenuse (geometry)"),
            stand_ins: vec![
                (9001, 301, "Cathetus (geometry)"),
                (9002, 302, "Chord (geometry)"),
                (9003, 303, "Secant (geometry)"),
            ],
            ..replay()
        };
        let build = |attempt: &str, stop_at: Option<usize>| {
            let stopped = Cell::new(false);
            let images = dir.path().join(format!("images-{attempt}"));
            let resume = dir.path().join(format!("resume-{attempt}"));
            let cancelled = || stopped.get();
            let result = build_pack_with(
                &definition,
                &member_path,
                &dir.path().join(format!("tree-{attempt}")),
                &dir.path().join(format!("{attempt}.wpack")),
                &mut transport(),
                &MapSources::default(),
                &mut |step| {
                    if let (crate::pack_build::BuildProgress::Article { done, .. }, Some(at)) =
                        (&step, stop_at)
                    {
                        if *done == at {
                            stopped.set(true);
                        }
                    }
                },
                &BuildControl {
                    image_cache: Some(&images),
                    resume: Some(&resume),
                    cancelled: &cancelled,
                    leave_out_unavailable: false,
                },
            );
            (result, images, resume)
        };

        let (whole, ..) = build("whole", None);
        let whole = whole.unwrap();
        assert_eq!(whole.articles, 4);
        assert!(
            whole
                .notices
                .iter()
                .any(|n| n.contains("renamed since the dump"))
                && whole
                    .notices
                    .iter()
                    .any(|n| n.contains("no licence stated")),
            "{:?}",
            whole.notices
        );

        // Stopped as the third article starts, then resumed (attempt names
        // differ only in their outputs: the resume and image directories
        // are carried over).
        let (stopped, images, resume) = build("job", Some(3));
        assert!(matches!(stopped, Err(DumpPackError::Cancelled)));
        assert!(resume.join("articles/302-9002.json").exists());
        assert!(!resume.join("articles/303-9003.json").exists());
        if lose_sidecars {
            // Records from before notices were saved, or a lost file: the
            // article record stays, its notices are unknown.
            for name in ["301-9001", "302-9002"] {
                fs::remove_file(resume.join(format!("articles/{name}.notices.json"))).unwrap();
                assert!(resume.join(format!("articles/{name}.json")).exists());
            }
        }
        let resumed = build_pack_with(
            &definition,
            &member_path,
            &dir.path().join("tree-resumed"),
            &dir.path().join("resumed.wpack"),
            &mut transport(),
            &MapSources::default(),
            &mut |_| {},
            &BuildControl {
                image_cache: Some(&images),
                resume: Some(&resume),
                cancelled: &|| false,
                leave_out_unavailable: false,
            },
        )
        .unwrap();
        assert_eq!(resumed.articles, 4);
        assert_eq!(resumed.notices, whole.notices);
    }

    #[test]
    fn saved_article_notices_read_older_records_as_none_and_never_list_twice() {
        let none: ArticleNotices = serde_json::from_str("{}").unwrap();
        assert_eq!(none, ArticleNotices::default());
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let saved: ArticleNotices =
            serde_json::from_str(r#"{"renamed":[["A","B"]],"svg_fallbacks":[["File:X.svg","y"]]}"#)
                .unwrap();
        media.restore_notices(saved.clone());
        media.restore_notices(saved);
        assert_eq!(media.renamed_since_dump().len(), 1);
        assert_eq!(media.svg_fallbacks().len(), 1);
    }

    #[test]
    fn a_job_leaves_out_and_lists_articles_missing_from_the_dump_or_deleted_since() {
        use crate::pack_build::{
            build_pack_with, preselect_member, BuildControl, DumpSource, MapSources,
            PackDefinition, MAX_LEFT_OUT_ARTICLES,
        };
        // enwiki 2026-11-01: the `page` table listed *Singapore math* as an
        // article the content dump did not hold; *Society for Quantitative
        // Analysis of Behavior* was in the dump but deleted on 2026-11-28;
        // the text of *Lottery ticket hypothesis*'s dumped revision was
        // deleted by 2026-12-06, while the page remains.
        let xml = "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
             <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>1383416967</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Society for Quantitative Analysis of Behavior</title><ns>0</ns><id>12846728</id><revision><id>1371091066</id><timestamp>2026-08-24T14:38:51Z</timestamp><text>s</text></revision></page>\
             <page><title>Lottery ticket hypothesis</title><ns>0</ns><id>77166040</id><revision><id>1383018192</id><timestamp>2026-10-31T15:05:39Z</timestamp><text>l</text></revision></page>\
             </mediawiki>";
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = |include: Vec<String>| PackDefinition {
            schema: 1,
            definition_id: "maths-left-out".into(),
            pack_id: "maths-left-out".into(),
            name: "Maths".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include,
            exclude: Vec::new(),
            categories: None,
            image_width: None,
        };
        let asked = definition(vec![
            "Hypotenuse".into(),
            "Singapore math".into(),
            "Society for Quantitative Analysis of Behavior".into(),
            "Lottery ticket hypothesis".into(),
        ]);
        let deleted = || Replay {
            gone: Some(1371091066),
            hidden: Some(1383018192),
            ..replay()
        };
        let build = |definition: &PackDefinition, attempt: &str, leave_out: bool| {
            let images = dir.path().join(format!("images-{attempt}"));
            let resume = dir.path().join(format!("resume-{attempt}"));
            build_pack_with(
                definition,
                &member_path,
                &dir.path().join(format!("tree-{attempt}")),
                &dir.path().join(format!("{attempt}.wpack")),
                &mut deleted(),
                &MapSources::default(),
                &mut |_| {},
                &BuildControl {
                    image_cache: Some(&images),
                    resume: Some(&resume),
                    cancelled: &|| false,
                    leave_out_unavailable: leave_out,
                },
            )
        };
        let listed = [
            "Singapore math: article left out: not in the dump",
            "Society for Quantitative Analysis of Behavior: article left out: deleted from the wiki since the dump",
            "Lottery ticket hypothesis: article left out: its text was hidden on the wiki since the dump",
        ];

        // A job packs the rest and lists all three.
        let report = build(&asked, "job", true).unwrap();
        assert_eq!(report.articles, 1);
        for line in listed {
            assert!(
                report.notices.iter().any(|n| n == line),
                "{:?}",
                report.notices
            );
        }
        // A resumed job, from its kept selection, lists them again.
        let saved = fs::read_to_string(dir.path().join("resume-job/selection.json")).unwrap();
        assert!(
            saved.contains(r#""not_in_dump":["Singapore math"]"#),
            "{saved}"
        );
        let again = build(&asked, "job", true);
        assert!(again.is_err(), "the earlier outputs are still there");
        fs::remove_dir_all(dir.path().join("tree-job")).unwrap();
        fs::remove_file(dir.path().join("job.wpack")).unwrap();
        let again = build(&asked, "job", true).unwrap();
        assert_eq!(again.articles, 1);
        for line in listed {
            assert!(
                again.notices.iter().any(|n| n == line),
                "{:?}",
                again.notices
            );
        }

        // One job preparing the member for itself leaves the same title out.
        let prepared = dir.path().join("resume-prepared");
        preselect_member(&[(&asked, &prepared)], &member_path, true, &mut |_| {}).unwrap();
        let kept = fs::read_to_string(prepared.join("selection.json")).unwrap();
        assert!(
            kept.contains(r#""not_in_dump":["Singapore math"]"#),
            "{kept}"
        );
        assert!(matches!(
            preselect_member(&[(&asked, &prepared)], &member_path, false, &mut |_| {}),
            Err(DumpPackError::NotInDump(missing)) if missing == ["Singapore math"]
        ));

        // Outside a job, either still stops the build.
        assert!(matches!(
            build(&asked, "strict", false),
            Err(DumpPackError::NotInDump(missing)) if missing == ["Singapore math"]
        ));
        let present = definition(vec![
            "Hypotenuse".into(),
            "Society for Quantitative Analysis of Behavior".into(),
        ]);
        assert!(matches!(
            build(&present, "strict-deleted", false),
            Err(DumpPackError::RevisionGone(title))
                if title == "Society for Quantitative Analysis of Behavior"
        ));
        let hidden = definition(vec![
            "Hypotenuse".into(),
            "Lottery ticket hypothesis".into(),
        ]);
        assert!(matches!(
            build(&hidden, "strict-hidden", false),
            Err(DumpPackError::RevisionHidden(title)) if title == "Lottery ticket hypothesis"
        ));
        // A selection kept by a job is not used by a build that may not
        // leave titles out: it decodes the member and stops.
        assert!(matches!(
            build(&asked, "job", false),
            Err(DumpPackError::InvalidRequest(_))
        ));
        fs::remove_dir_all(dir.path().join("tree-job")).unwrap();
        fs::remove_file(dir.path().join("job.wpack")).unwrap();
        assert!(matches!(
            build(&asked, "job", false),
            Err(DumpPackError::NotInDump(_))
        ));

        // More than a few missing titles still stops a job.
        let mut many: Vec<String> = (0..=MAX_LEFT_OUT_ARTICLES)
            .map(|n| format!("Missing {n}"))
            .collect();
        many.push("Hypotenuse".into());
        assert!(matches!(
            build(&definition(many), "many", true),
            Err(DumpPackError::NotInDump(missing)) if missing.len() == MAX_LEFT_OUT_ARTICLES + 1
        ));
        // And a pack with nothing left to build is refused.
        assert!(build(&definition(vec!["Singapore math".into()]), "none", true).is_err());
    }

    #[test]
    fn a_job_leaves_out_recreated_and_empty_articles_but_stops_on_other_failures() {
        use crate::pack_build::{
            build_pack_with, BuildControl, DumpSource, MapSources, PackDefinition,
        };
        // enwiki: *Recreated page* was deleted and re-created after the
        // dump (the dumped revision now answers at a newer revision);
        // *Wikidata stub* renders with no readable text (REM-013.2).
        let xml = "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
             <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>1383416967</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Recreated page</title><ns>0</ns><id>111</id><revision><id>222</id><timestamp>2026-08-24T14:38:51Z</timestamp><text>r</text></revision></page>\
             <page><title>Wikidata stub</title><ns>0</ns><id>333</id><revision><id>444</id><timestamp>2026-10-31T15:05:39Z</timestamp><text>w</text></revision></page>\
             <page><title>Moved page</title><ns>0</ns><id>777</id><revision><id>888</id><timestamp>2026-10-31T15:05:39Z</timestamp><text>m</text></revision></page>\
             <page><title>Unreachable page</title><ns>0</ns><id>555</id><revision><id>666</id><timestamp>2026-10-31T15:05:39Z</timestamp><text>u</text></revision></page>\
             </mediawiki>";
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = |include: &[&str]| PackDefinition {
            schema: 1,
            definition_id: "left-out".into(),
            pack_id: "left-out".into(),
            name: "Left out".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: include.iter().map(|t| (*t).to_owned()).collect(),
            exclude: Vec::new(),
            categories: None,
            image_width: None,
        };
        let changed = || Replay {
            recreated: Some((222, 999)),
            wrong_namespace: Some((888, "Moved page", 777)),
            empty: Some((444, "Wikidata stub", 333)),
            unreachable: Some(666),
            ..replay()
        };
        let build = |definition: &PackDefinition, attempt: &str, leave_out: bool| {
            let images = dir.path().join(format!("images-{attempt}"));
            build_pack_with(
                definition,
                &member_path,
                &dir.path().join(format!("tree-{attempt}")),
                &dir.path().join(format!("{attempt}.wpack")),
                &mut changed(),
                &MapSources::default(),
                &mut |_| {},
                &BuildControl {
                    image_cache: Some(&images),
                    resume: None,
                    cancelled: &|| false,
                    leave_out_unavailable: leave_out,
                },
            )
        };
        let both = definition(&["Hypotenuse", "Recreated page", "Wikidata stub"]);

        // A job packs the rest and lists both, by name.
        let report = build(&both, "job", true).unwrap();
        assert_eq!(report.articles, 1);
        for line in [
            "Recreated page: article left out: re-created on the wiki since the dump",
            "Wikidata stub: article left out: it renders with no readable text",
        ] {
            assert!(
                report.notices.iter().any(|n| n == line),
                "{line}: {:?}",
                report.notices
            );
        }

        // Outside a job each still stops the build, as before.
        assert!(matches!(
            build(&definition(&["Hypotenuse", "Recreated page"]), "strict-recreated", false),
            Err(DumpPackError::RevisionChanged(title)) if title == "Recreated page"
        ));
        assert!(matches!(
            build(&definition(&["Hypotenuse", "Wikidata stub"]), "strict-empty", false),
            Err(DumpPackError::EmptyRender(title)) if title == "Wikidata stub"
        ));

        // The same page and revision IDs under another namespace is an
        // identity failure: it stops the build even in a job (owner
        // decision 10), where a re-creation or an empty render is left out.
        for leave_out in [true, false] {
            assert!(matches!(
                build(&definition(&["Hypotenuse", "Moved page"]), "identity", leave_out),
                Err(DumpPackError::IdentityMismatch(title)) if title == "Moved page"
            ));
        }

        // A render that cannot be fetched is not a per-article omission.
        assert!(matches!(
            build(&definition(&["Hypotenuse", "Unreachable page"]), "unreachable", true),
            Err(DumpPackError::Render { title, .. }) if title == "Unreachable page"
        ));
    }

    #[test]
    fn one_read_of_a_member_selects_for_each_pack_as_its_own_read_would() {
        let xml = "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
             <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>11</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
             <page><title>Hypotenuses</title><ns>0</ns><id>99</id><redirect title=\"Hypotenuse\" /><revision><id>5</id><timestamp>2020-01-01T00:00:00Z</timestamp><text>#REDIRECT</text></revision></page>\
             <page><title>Cathetus</title><ns>0</ns><id>300</id><revision><id>12</id><timestamp>2026-10-03T00:00:00Z</timestamp><text>c</text></revision></page>\
             <page><title>Catheti</title><ns>0</ns><id>301</id><redirect title=\"Cathetus\" /><revision><id>13</id><timestamp>2020-01-01T00:00:00Z</timestamp><text>#REDIRECT</text></revision></page>\
             <page><title>Triangle</title><ns>0</ns><id>400</id><revision><id>14</id><timestamp>2026-10-04T00:00:00Z</timestamp><text>t</text></revision></page>\
             </mediawiki>";
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        let index =
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).unwrap();
        for titles in [
            vec!["Hypotenuses", "cathetus"],
            vec!["Catheti", "Triangle", "Cathetus"],
            vec!["Hypotenuse", "Hypotenuses"],
            vec!["Triangle", "Nowhere"],
            vec![],
        ] {
            assert_eq!(
                format!(
                    "{:?}",
                    index.select(&titles.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>())
                ),
                format!("{:?}", select(&bytes, &member, &titles)),
                "{titles:?}"
            );
        }
        // The index exists only for a member that matched its checksum.
        let wrong = DumpChecksum {
            sha256: "0".repeat(64),
            ..member
        };
        assert!(index_dump_pages(Cursor::new(&bytes), &wrong, "enwiki", 1 << 20, 1 << 20).is_err());
    }

    #[test]
    fn a_non_article_page_with_an_unusable_title_does_not_stop_the_member() {
        // enwiki 2026-11-01 member p1108872p3856167 holds page 3112900, a 2005
        // deletion discussion (ns 4) whose title has a C1 control (U+008D).
        let member_of = |pages: &str| {
            let xml = format!(
                "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>\
                 <page><title>Hypotenuse</title><ns>0</ns><id>251366</id><revision><id>11</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>\
                 {pages}</mediawiki>"
            );
            let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
            encoder.write_all(xml.as_bytes()).unwrap();
            let bytes = encoder.finish().unwrap();
            let member = DumpChecksum {
                relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
                sha256: format!("{:x}", Sha256::digest(&bytes)),
            };
            (bytes, member)
        };
        let (bytes, member) = member_of(
            "<page><title>Wikipedia:Articles for deletion/D\u{c5}\u{8d} itashimashite</title><ns>4</ns><id>3112900</id><revision><id>27769803</id><timestamp>2005-11-08T23:59:44Z</timestamp><text>d</text></revision></page>\
             <page><title>Wikipedia:Shortcut</title><ns>4</ns><id>3112901</id><redirect title=\"Wikipedia:Bad\u{8d}target\" /><revision><id>27769804</id><timestamp>2005-11-08T23:59:45Z</timestamp><text>#REDIRECT</text></revision></page>\
             <page><title>Cathetus</title><ns>0</ns><id>300</id><revision><id>12</id><timestamp>2026-10-03T00:00:00Z</timestamp><text>c</text></revision></page>",
        );
        let index =
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).unwrap();
        let picked = index
            .select(&["Hypotenuse".to_owned(), "Cathetus".to_owned()])
            .unwrap();
        assert_eq!(picked.len(), 2);

        // A redirect in the article namespace with such a title or target is
        // passed over too (member p7952928p13004134 holds page 10616330,
        // "Q\u{feff}: Are We Not Men? A: We Are Devo!"); its target is kept.
        let (bytes, member) = member_of(
            "<page><title>Q\u{feff}: Are We Not Men?</title><ns>0</ns><id>10616330</id><redirect title=\"Hypotenuse\" /><revision><id>1355800168</id><timestamp>2026-05-24T00:27:14Z</timestamp><text>#REDIRECT</text></revision></page>\
             <page><title>Shortcut</title><ns>0</ns><id>3112901</id><redirect title=\"Bad\u{8d}target\" /><revision><id>27769804</id><timestamp>2005-11-08T23:59:45Z</timestamp><text>#REDIRECT</text></revision></page>",
        );
        let index =
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).unwrap();
        let picked = index.select(&["Hypotenuse".to_owned()]).unwrap();
        assert!(
            picked[0].aliases.is_empty(),
            "the unusable title is no alias"
        );
        // An article with such a title still stops the read.
        let page = "<page><title>D\u{c5}\u{8d} itashimashite</title><ns>0</ns><id>3112900</id><revision><id>27769803</id><timestamp>2005-11-08T23:59:44Z</timestamp><text>d</text></revision></page>";
        let (bytes, member) = member_of(page);
        assert!(
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).is_err()
        );
    }

    #[test]
    fn two_equally_recent_page_ids_with_one_title_in_a_member_fail_the_read() {
        // Owner decision 7 (REM-011.2), as refined by 7a: two page IDs under
        // one title whose revisions are equally new cannot be told apart, so
        // the read fails closed. (Every page below has the same timestamp.)
        let member_of = |pages: &str| {
            let xml = format!(
                "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>{pages}</mediawiki>"
            );
            let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
            encoder.write_all(xml.as_bytes()).unwrap();
            let bytes = encoder.finish().unwrap();
            let member = DumpChecksum {
                relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
                sha256: format!("{:x}", Sha256::digest(&bytes)),
            };
            (bytes, member)
        };
        let page = |title: &str, id: u64, ns: i32| {
            format!(
                "<page><title>{title}</title><ns>{ns}</ns><id>{id}</id><revision><id>{}</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>",
                id + 1000
            )
        };
        let read = |pages: String| {
            let (bytes, member) = member_of(&pages);
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20)
        };
        // Same namespace and title, different IDs: fails closed.
        let both = format!("{}{}", page("Cathetus", 300, 0), page("Cathetus", 301, 0));
        assert!(matches!(read(both), Err(DumpPackError::Dump(_))));
        // Underscores are spaces: the same title identity.
        let spelled = format!(
            "{}{}",
            page("Right angle", 300, 0),
            page("Right_angle", 301, 0)
        );
        assert!(matches!(read(spelled), Err(DumpPackError::Dump(_))));
        // The same title in another namespace is a different page.
        let other_ns = format!("{}{}", page("Cathetus", 300, 0), page("Cathetus", 301, 1));
        assert!(read(other_ns).is_ok());
        // Distinct titles are fine.
        let distinct = format!("{}{}", page("Cathetus", 300, 0), page("Triangle", 301, 0));
        assert!(read(distinct).is_ok());
    }

    #[test]
    fn of_two_pages_with_one_title_the_newer_is_kept_and_the_older_passed_over() {
        // enwiki 2026-11-01, member p80168734p84667105: the redirect page
        // 84632708 (16:25) and the article page 84632589 (21:09, moved onto
        // the title while the dump was written) are both "Trial by
        // Treatment". Owner decision 7a: keep the newer, in either order.
        let redirect = "<page><title>Trial by Treatment</title><ns>0</ns><id>84632708</id><redirect title=\"Trial by Treatment: Punishing Illness\" /><revision><id>1382256906</id><timestamp>2026-10-27T16:25:39Z</timestamp><text>#REDIRECT [[Trial by Treatment: Punishing Illness]]</text></revision></page>";
        let article = "<page><title>Trial by Treatment</title><ns>0</ns><id>84632589</id><revision><id>1382293689</id><timestamp>2026-10-27T21:09:02Z</timestamp><text>A book.</text></revision></page>";
        let other = "<page><title>Triangle</title><ns>0</ns><id>300</id><revision><id>3</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>";
        for pages in [
            format!("{redirect}{article}{other}"),
            format!("{article}{other}{redirect}"),
        ] {
            let xml = format!(
                "<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>{pages}</mediawiki>"
            );
            let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
            encoder.write_all(xml.as_bytes()).unwrap();
            let bytes = encoder.finish().unwrap();
            let member = DumpChecksum {
                relative_path: "enwiki-2026-11-01-p80168734p84667105.xml.bz2".into(),
                sha256: format!("{:x}", Sha256::digest(&bytes)),
            };
            let index =
                index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).unwrap();
            let picked = index
                .select(&["Trial by Treatment".to_owned(), "Triangle".to_owned()])
                .unwrap();
            assert_eq!(picked.len(), 2);
            assert_eq!(picked[0].page.page_id, 84632589, "the newer page is kept");
            assert_eq!(picked[0].page.revision_id, 1382293689);
            assert!(picked[0].page.redirect_target.is_none());
            assert_eq!(picked[0].passed_over, vec![84632708]);
            assert!(picked[1].passed_over.is_empty());
        }
    }

    #[test]
    fn titles_mediawiki_keeps_apart_are_two_pages_and_both_select() {
        // enwiki 2026-11-01 has pages 82393296 and 83119200, titled with the
        // Unicode 16 letters U+A7CC and U+A7CD. Rust upper-cases the second
        // to the first; MediaWiki keeps them apart. Both are pages.
        let pages = format!(
            "{}{}{}",
            "<page><title>\u{a7cc}</title><ns>0</ns><id>82393296</id><revision><id>1</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>",
            "<page><title>\u{a7cd}</title><ns>0</ns><id>83119200</id><revision><id>2</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>",
            "<page><title>Triangle</title><ns>0</ns><id>300</id><revision><id>3</id><timestamp>2026-10-02T15:48:37Z</timestamp><text>x</text></revision></page>",
        );
        let xml =
            format!("<mediawiki><siteinfo><dbname>enwiki</dbname></siteinfo>{pages}</mediawiki>");
        let mut encoder = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::best());
        encoder.write_all(xml.as_bytes()).unwrap();
        let bytes = encoder.finish().unwrap();
        let member = DumpChecksum {
            relative_path: "enwiki-2026-11-01-p1p2.xml.bz2".into(),
            sha256: format!("{:x}", Sha256::digest(&bytes)),
        };
        assert_eq!(
            "\u{a7cd}".to_uppercase(),
            "\u{a7cc}",
            "the case pair this test needs"
        );
        let index =
            index_dump_pages(Cursor::new(&bytes), &member, "enwiki", 1 << 20, 1 << 20).unwrap();
        let ids = |titles: &[&str]| -> Vec<u64> {
            let titles: Vec<String> = titles.iter().map(|t| t.to_string()).collect();
            index
                .select(&titles)
                .unwrap()
                .iter()
                .map(|s| s.page.page_id)
                .collect()
        };
        // Each exact title selects its own page.
        assert_eq!(ids(&["\u{a7cc}"]), vec![82393296]);
        assert_eq!(ids(&["\u{a7cd}"]), vec![83119200]);
        // A first-letter-folded spelling still finds a page when it names one.
        assert_eq!(ids(&["triangle"]), vec![300]);
    }

    #[test]
    fn prepared_jobs_share_one_read_of_their_member() {
        use crate::build_job::{BuildJob, JobState, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let jobs_root = dir.path().join("jobs");
        let plain = geometry_definition(&member);
        let mut aliased = geometry_definition(&member);
        aliased.definition_id = "geometry-aliased".into();
        aliased.pack_id = "geometry-aliased".into();
        aliased.include = vec!["Hypotenuses".into()];
        let one = BuildJob::create(&jobs_root, "one", &plain, &member_path).unwrap();
        let two = BuildJob::create(&jobs_root, "two", &aliased, &member_path).unwrap();
        let mut reads = 0;
        let prepared = BuildJob::prepare(&[one, two], &mut |step| {
            if matches!(
                step,
                crate::pack_build::BuildProgress::ReadingSource { read_bytes: 0, .. }
            ) {
                reads += 1;
            }
        })
        .unwrap();
        assert_eq!((prepared, reads), (2, 1), "one read for both jobs");
        let one = BuildJob::open(&jobs_root.join("one")).unwrap();
        let two = BuildJob::open(&jobs_root.join("two")).unwrap();
        // Each keeps its own selection: the alias only where it was asked.
        let saved =
            |job: &BuildJob| fs::read_to_string(job.dir().join("resume/selection.json")).unwrap();
        assert!(saved(&one).contains(r#""aliases":[]"#));
        assert!(saved(&two).contains(r#""aliases":["Hypotenuses"]"#));
        assert!(one
            .log_lines()
            .iter()
            .any(|line| line["event"] == "prepared"));

        // A prepared job builds, and its selection is what it used.
        let report = two
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        assert_eq!(report.articles, 1);
        assert_eq!(two.record().unwrap().state, JobState::Succeeded);
        let root = dir.path().join("library");
        install_set(&root, &two.artifacts().unwrap().unwrap());
        let library = wiki_store::library::Library::open(&root, &[]).unwrap();
        assert_eq!(
            library
                .lookup_title("enwiki", "Hypotenuses")
                .unwrap()
                .map(|key| key.page_id),
            Some(251366),
            "the alias it was asked for leads to the article"
        );
        drop(library);

        // A finished job is skipped.
        let again = [
            BuildJob::open(one.dir()).unwrap(),
            BuildJob::open(two.dir()).unwrap(),
        ];
        assert_eq!(BuildJob::prepare(&again, &mut |_| {}).unwrap(), 1);

        // Jobs on different members, or with categories, are refused.
        let (other_bytes, other_member) = dump(1383416968);
        let other_dir = dir.path().join("other");
        fs::create_dir(&other_dir).unwrap();
        let other_path = other_dir.join(&other_member.relative_path);
        fs::write(&other_path, &other_bytes).unwrap();
        let three = BuildJob::create(
            &jobs_root,
            "three",
            &geometry_definition(&other_member),
            &other_path,
        )
        .unwrap();
        assert!(
            BuildJob::prepare(&[BuildJob::open(one.dir()).unwrap(), three], &mut |_| {}).is_err()
        );
        let mut topic = plain.clone();
        topic.categories = Some(crate::pack_build::CategoryTopic {
            roots: vec!["Category:Geometry".into()],
            depth: 0,
            page_limit: 10,
            include_page_ids: Vec::new(),
            exclude_page_ids: Vec::new(),
            exclude_categories: Vec::new(),
            tables: crate::dump_categories::TABLE_NAMES
                .iter()
                .map(|name| ((*name).to_owned(), "a".repeat(64)))
                .collect(),
            related: None,
        });
        let refused = crate::pack_build::preselect_member(
            &[(&topic, dir.path())],
            &member_path,
            false,
            &mut |_| {},
        );
        assert!(
            matches!(&refused, Err(DumpPackError::InvalidRequest(why)) if why.contains("selects categories")),
            "{refused:?}"
        );
    }

    #[test]
    fn a_page_renamed_after_the_dump_is_packed_under_its_dump_title() {
        // enwiki page 2506864, revision 1380400268: "List of fractals by
        // Hausdorff dimension" in the 2026-11-01 dump, "List of fractals" when
        // rendered on 2026-12-06. Page and revision IDs never change.
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = replay();
        transport.renamed = Some("Hypotenuse (geometry)");
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        assert_eq!(article.title, "Hypotenuse");
        assert_eq!(
            media.renamed_since_dump(),
            [("Hypotenuse".to_owned(), "Hypotenuse (geometry)".to_owned())]
        );
        // Same title: nothing to report.
        let mut media = DumpMediaStore::create(&dir.path().join("again")).unwrap();
        render_dump_article(
            &mut replay(),
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        assert!(media.renamed_since_dump().is_empty());
        // A different revision is still refused, renamed or not.
        let (older, member) = dump(1375841497);
        let selected = select(&older, &member, &["Hypotenuse"]).unwrap();
        let mut transport = replay();
        transport.renamed = Some("Hypotenuse (geometry)");
        let mut media = DumpMediaStore::create(&dir.path().join("older")).unwrap();
        match render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        ) {
            Err(DumpPackError::RevisionChanged(title)) => assert_eq!(title, "Hypotenuse"),
            other => panic!("expected a revision mismatch, got {other:?}"),
        }
    }

    #[test]
    fn an_original_that_does_not_match_its_stated_hash_is_left_out_with_a_note() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = Replay {
            mismatched: Some("File:Pythagorean.svg"),
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        // The other images are packed; the unmatched bytes are not, in any
        // form.
        assert_eq!(article.media.len(), 2);
        assert_eq!(omitted(&article), [OmissionCategory::Unverifiable]);
        assert!(article
            .media
            .iter()
            .all(|asset| !asset.source_url.contains("Pythagorean")));
        for object in fs::read_dir(media.path()).unwrap() {
            let stored = fs::read(object.unwrap().path()).unwrap();
            assert!(!stored.windows(14).any(|w| w == b"another upload"));
        }
        assert_eq!(
            media.unverified_left_out(),
            [("Hypotenuse".to_owned(), "File:Pythagorean.svg".to_owned())]
        );
        assert!(media.images_left_out().is_empty(), "not a licence matter");
        article.validate().unwrap();
        // The page says why the image is missing, and loads nothing for it.
        let sources = wiki_source::reader_document::PackImageSources::for_article(
            &article,
            "packimage://localhost/",
        );
        let page = wiki_source::reader_document::sanitize_pack_article_html(
            &article.rendered_html,
            &sources,
        );
        assert_eq!(
            page.matches(wiki_source::reader_document::IMAGE_UNVERIFIED_NOTE)
                .count(),
            1,
            "{page}"
        );
        assert!(!page.contains(wiki_source::reader_document::IMAGE_LEFT_OUT_NOTE));
        assert_eq!(page.matches("packimage://localhost/").count(), 2, "{page}");

        // Any other refusal still stops the article.
        let mut media = DumpMediaStore::create(&dir.path().join("other")).unwrap();
        let mut broken = Replay {
            broken: Some("Pythagorean"),
            ..replay()
        };
        assert!(
            render_dump_article(&mut broken, "enwiki", "en", &selected[0], &mut media, None)
                .is_err()
        );
    }

    /// The page as a reader shows it, and how often `note` appears.
    fn notes_in(article: &Article, note: &str) -> (usize, usize) {
        let sources = wiki_source::reader_document::PackImageSources::for_article(
            article,
            "packimage://localhost/",
        );
        let page = wiki_source::reader_document::sanitize_pack_article_html(
            &article.rendered_html,
            &sources,
        );
        (
            page.matches(note).count(),
            page.matches("packimage://localhost/").count(),
        )
    }

    /// The categories an article records for what it left out, each for a
    /// `File:` title (REM-014.2).
    fn omitted(article: &Article) -> Vec<OmissionCategory> {
        article
            .omitted_media
            .iter()
            .map(|left| {
                assert!(left.file.starts_with("File:"), "{left:?}");
                left.category
            })
            .collect()
    }

    #[test]
    fn an_image_wikimedia_cannot_render_is_recorded_as_not_convertible() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = Replay {
            diagrams: true,
            refused: Some("Pythagorean"),
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        assert_eq!(article.media.len(), 2);
        assert_eq!(omitted(&article), [OmissionCategory::NotConvertible]);
        assert_eq!(
            media.unrendered_left_out(),
            [("Hypotenuse".to_owned(), "File:Pythagorean.svg".to_owned())]
        );
        article.validate().unwrap();
        let note = wiki_source::reader_document::IMAGE_UNRENDERED_NOTE;
        assert_eq!(notes_in(&article, note), (1, 2));
    }

    #[test]
    fn undrawn_maps_are_recorded_as_omitted_once() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = Replay {
            diagrams: true,
            ..replay()
        };
        let mut article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        let note = "<span class=\"foundation-map-note\">Map (online only)</span>";
        article.rendered_html = format!("{}{note}{note}", article.rendered_html);
        let digest = article.revision.content_sha256.clone();
        record_undrawn_maps(&mut article).unwrap();
        assert_eq!(
            article
                .omitted_media
                .iter()
                .map(|left| (left.file.as_str(), left.category))
                .collect::<Vec<_>>(),
            [
                ("map:0", OmissionCategory::MapNotDrawn),
                ("map:1", OmissionCategory::MapNotDrawn),
            ]
        );
        assert_ne!(
            article.revision.content_sha256, digest,
            "the digest covers them"
        );
        article.validate().unwrap();
        // Recording again adds nothing; an article with no map is unchanged.
        let once = article.clone();
        record_undrawn_maps(&mut article).unwrap();
        assert_eq!(article, once);
        let mut plain = render_dump_article(
            &mut Replay {
                diagrams: true,
                ..replay()
            },
            "enwiki",
            "en",
            &selected[0],
            &mut DumpMediaStore::create(&dir.path().join("plain")).unwrap(),
            None,
        )
        .unwrap();
        let before = plain.clone();
        record_undrawn_maps(&mut plain).unwrap();
        assert_eq!(plain, before);
    }

    #[test]
    fn an_image_too_large_to_download_is_left_out_with_a_note() {
        // enwiki *Fluorescence*: Wikimedia's 500 px rendering of
        // `File:Fluorescent Coral Movie.gif` is a 44.6 MB animation.
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        // Renderings, one of them over its cap.
        let mut transport = Replay {
            diagrams: true,
            oversized: Some("Pythagorean"),
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        assert_eq!(article.media.len(), 2);
        assert_eq!(omitted(&article), [OmissionCategory::TooLarge]);
        assert!(article
            .media
            .iter()
            .all(|asset| !asset.source_url.contains("Pythagorean")));
        assert_eq!(
            media.too_large_left_out(),
            [("Hypotenuse".to_owned(), "File:Pythagorean.svg".to_owned())]
        );
        assert!(media.images_left_out().is_empty() && media.unverified_left_out().is_empty());
        article.validate().unwrap();
        let note = wiki_source::reader_document::IMAGE_TOO_LARGE_NOTE;
        assert_eq!(notes_in(&article, note), (1, 2));

        // Any other download failure still stops the article.
        let mut media = DumpMediaStore::create(&dir.path().join("other")).unwrap();
        let mut broken = Replay {
            diagrams: true,
            broken: Some("Pythagorean"),
            ..replay()
        };
        assert!(
            render_dump_article(&mut broken, "enwiki", "en", &selected[0], &mut media, None)
                .is_err()
        );
    }

    #[test]
    fn an_image_too_large_to_pack_with_no_smaller_rendering_is_left_out_with_a_note() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = Replay {
            huge_gif: Some("File:Pythagorean.svg"),
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        // Nothing is downloaded for it; the rest are asked for again.
        assert!(transport
            .requests
            .iter()
            .all(|url| !url.contains("upload.wikimedia.org") || !url.contains("Pythagorean")));
        let metadata: Vec<&String> = transport
            .requests
            .iter()
            .filter(|url| url.contains("prop=imageinfo"))
            .collect();
        assert_eq!(metadata.len(), 2, "asked again without it");
        assert!(!metadata[1].contains("Pythagorean"));
        assert_eq!(article.media.len(), 2);
        assert_eq!(omitted(&article), [OmissionCategory::TooLarge]);
        assert_eq!(
            media.too_large_left_out(),
            [("Hypotenuse".to_owned(), "File:Pythagorean.svg".to_owned())]
        );
        article.validate().unwrap();
        let note = wiki_source::reader_document::IMAGE_TOO_LARGE_NOTE;
        assert_eq!(notes_in(&article, note), (1, 2));
    }

    #[test]
    fn an_image_with_no_stated_licence_is_left_out_with_a_note() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = replay();
        transport.unlicensed = Some("File:Pythagorean.svg");
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        // The other images are packed; this one is not, nor asked for again.
        assert_eq!(article.media.len(), 2);
        assert_eq!(omitted(&article), [OmissionCategory::NoLicence]);
        assert!(article
            .media
            .iter()
            .all(|asset| !asset.source_url.contains("Pythagorean")));
        assert!(transport
            .requests
            .iter()
            .all(|url| !url.contains("upload.wikimedia.org") || !url.contains("Pythagorean")));
        let metadata: Vec<&String> = transport
            .requests
            .iter()
            .filter(|url| url.contains("prop=imageinfo"))
            .collect();
        assert_eq!(metadata.len(), 2, "asked again without it");
        assert!(!metadata[1].contains("Pythagorean"));
        assert_eq!(
            media.images_left_out(),
            [("Hypotenuse".to_owned(), "File:Pythagorean.svg".to_owned())]
        );
        // Its media block is gone, and the rest still point at their images.
        article.validate().unwrap();
        // The page notes it where it was, and loads nothing for it.
        let sources = wiki_source::reader_document::PackImageSources::for_article(
            &article,
            "packimage://localhost/",
        );
        let page = wiki_source::reader_document::sanitize_pack_article_html(
            &article.rendered_html,
            &sources,
        );
        assert_eq!(
            page.matches(wiki_source::reader_document::IMAGE_LEFT_OUT_NOTE)
                .count(),
            1,
            "{page}"
        );
        assert_eq!(page.matches("packimage://localhost/").count(), 2, "{page}");

        // A reply that is otherwise wrong still stops the build.
        let mut media = DumpMediaStore::create(&dir.path().join("other")).unwrap();
        let mut broken = replay();
        broken.broken = Some("Hypotenuse.svg");
        assert!(
            render_dump_article(&mut broken, "enwiki", "en", &selected[0], &mut media, None)
                .is_err()
        );
    }

    #[test]
    fn a_small_original_is_packed_when_its_rendering_cannot_be_fetched() {
        use wiki_source::media_download::{ImageDownload, Original};
        /// Wikimedia's thumbnailer failing on one file: every rendering
        /// is refused; originals are served.
        struct NoThumbnails {
            requests: Vec<String>,
            original: Vec<u8>,
        }
        impl MediaFileTransport for NoThumbnails {
            type Error = String;
            fn get_media(
                &mut self,
                url: &str,
                _accept: &str,
                _max: usize,
            ) -> Result<Vec<u8>, String> {
                self.requests.push(url.to_owned());
                if url.starts_with("https://thumb.wikimedia.org/") {
                    Err("HttpStatus(429)".into())
                } else {
                    Ok(self.original.clone())
                }
            }
        }
        let png = diagram_png("Kseg-en.png");
        let original = Original {
            mime: "image/png",
            sha1: format!("{:x}", sha1::Sha1::digest(&png)),
            size: png.len() as u64,
        };
        let rendering = ImageDownload {
            file_title: "File:Kseg-en.png".into(),
            url: "https://thumb.wikimedia.org/wikipedia/commons/thumb/f/fb/Kseg-en.png/500px-Kseg-en.png".into(),
            expected: None,
            fallback: None,
            original: Some((
                "https://upload.wikimedia.org/wikipedia/commons/f/fb/Kseg-en.png".into(),
                original.clone(),
            )),
        };
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        let mut transport = NoThumbnails {
            requests: Vec::new(),
            original: png.clone(),
        };
        let stored = media.fetch(&mut transport, &rendering).unwrap();
        assert_eq!(
            transport.requests.len(),
            2,
            "the rendering, then the original"
        );
        // The verified original, packed as any PNG is (losslessly as WebP).
        assert_eq!(stored.mime, "image/webp");
        assert_eq!(stored.derivation, Some(MediaDerivation::LosslessWebp));
        assert!(media.path().join(&stored.sha256).exists());
        assert_eq!(
            media.original_fallbacks(),
            [(
                "File:Kseg-en.png".to_owned(),
                "\"HttpStatus(429)\"".to_owned()
            )]
        );
        // Kept for the rendering's URL too: not asked for again.
        media.fetch(&mut transport, &rendering).unwrap();
        assert_eq!(transport.requests.len(), 2);

        // An original that does not match Wikimedia's SHA-1 is refused.
        let mut other = DumpMediaStore::create(&dir.path().join("other")).unwrap();
        let mut changed = NoThumbnails {
            requests: Vec::new(),
            original: diagram_png("something else"),
        };
        let refused = other.fetch(&mut changed, &rendering).unwrap_err();
        assert!(refused.contains("its original too"), "{refused}");
        // Without an original to fall back on, the failure stands.
        let bare = ImageDownload {
            original: None,
            ..rendering
        };
        let mut third = DumpMediaStore::create(&dir.path().join("third")).unwrap();
        assert!(third.fetch(&mut changed, &bare).is_err());
        assert!(third.original_fallbacks().is_empty());
    }

    #[test]
    fn a_reduced_image_definition_builds_through_the_canonical_url_check() {
        use crate::pack_build::{build_pack, DumpSource, MapSources, PackDefinition};
        // The replay refuses any URL the transport would refuse, as the
        // curl transport does: image metadata at 500 px must be canonical.
        let (bytes, member) = dump(1383416967);
        let dir = tempfile::tempdir().unwrap();
        let member_path = dir.path().join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let definition = PackDefinition {
            schema: 1,
            definition_id: "geometry-small".into(),
            pack_id: "geometry-small".into(),
            name: "Geometry, small images".into(),
            project: "enwiki".into(),
            language: "en".into(),
            source: DumpSource {
                generation: "2026-11-01".into(),
                inventory_sha256: "ab".repeat(32),
                member: member.relative_path.clone(),
                member_sha256: member.sha256.clone(),
            },
            include: vec!["Hypotenuse".into()],
            exclude: Vec::new(),
            categories: None,
            image_width: Some(500),
        };
        let mut transport = replay();
        let report = build_pack(
            &definition,
            &member_path,
            &dir.path().join("tree"),
            &dir.path().join("small.wpack"),
            &mut transport,
            &MapSources::default(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(report.articles, 1);
        let metadata: Vec<&String> = transport
            .requests
            .iter()
            .filter(|url| url.contains("prop=imageinfo"))
            .collect();
        assert!(!metadata.is_empty());
        assert!(metadata.iter().all(|url| url.contains("iiurlwidth=500")));
    }

    #[test]
    fn a_dump_named_revision_becomes_an_installable_pack() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuses", "hypotenuse"]).unwrap();
        assert_eq!(selected.len(), 1, "redirect and target are one article");
        assert_eq!(selected[0].page.revision_id, 1383416967);
        assert_eq!(selected[0].aliases, ["Hypotenuses"]);

        let dir = std::env::temp_dir().join(format!(
            "dump-pack-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut media = DumpMediaStore::create(&dir.join("images")).unwrap();
        let mut replay = replay();
        let article =
            render_dump_article(&mut replay, "enwiki", "en", &selected[0], &mut media, None)
                .unwrap();
        assert_eq!(
            replay.requests.len(),
            5,
            "one render, one image-metadata request and three image downloads"
        );
        assert_eq!(article.revision.revision_id, 1383416967);
        assert_eq!(article.aliases, ["Hypotenuses"]);
        assert_eq!(article.media.len(), 3);
        for asset in &article.media {
            assert!(asset.sha256.is_some(), "every image is downloaded");
            assert_eq!(asset.mime_type, "image/svg+xml", "SVG kept as a vector");
            assert_eq!(asset.derivation, Some(MediaDerivation::SanitizedSvg));
            assert!(
                asset.source_url.ends_with(".svg"),
                "source names the original"
            );
        }
        // A second article using the same images fetches nothing new.
        let before = replay.requests.len();
        render_dump_article(&mut replay, "enwiki", "en", &selected[0], &mut media, None).unwrap();
        assert_eq!(replay.requests.len(), before + 2);
        assert!(matches!(
            article.lead[0].content,
            BlockContent::Media { media_index: 0 }
        ));
        article.validate().unwrap();

        let identity = DumpPackIdentity {
            pack_id: "hypotenuse-sample",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "hypotenuse",
        };
        let mut pack = Vec::new();
        write_dump_pack(
            std::slice::from_ref(&article),
            &media,
            &identity,
            &dir.join("tree"),
            &mut pack,
        )
        .unwrap();
        let manifest =
            wiki_pack_format::container::verify_container(&mut Cursor::new(&pack)).unwrap();
        assert_eq!(manifest.pack_id, "hypotenuse-sample");
        assert_eq!(manifest.snapshot, "20261101");
        assert_eq!(manifest.metadata.source.kind, SourceKind::PublicDump);
        assert_eq!(manifest.metadata.source.snapshot_id, "enwiki-2026-11-01");
        assert_eq!(manifest.metadata.counts.articles, 1);
        assert_eq!(
            manifest.metadata.counts.media, 3,
            "every image is in the pack"
        );
        assert_eq!(
            manifest.metadata.license.attribution_object.as_deref(),
            Some(MEDIA_INDEX_OBJECT)
        );

        // The pack installs, and each image reads back by its digest.
        let staged = staged_pack(&dir.join("library"), &pack);
        // Every required figure of the real revision is served locally, and
        // nothing else in the document loads: the other images are page
        // furniture (sister-project and portal icons) the extractor skips.
        let document = wiki_source::reader_document::reader_document(
            &article,
            wiki_source::reader_document::ReaderTheme::Light,
        );
        for asset in &article.media {
            let local = format!(
                "src=\"https://foundation.invalid/media/{}\"",
                asset.sha256.as_deref().unwrap()
            );
            assert_eq!(document.matches(&local).count(), 1, "{}", asset.source_url);
        }
        // Attribution (SEC-002): each embedded image is credited offline,
        // with its creator, licence and file page.
        assert!(document.contains("foundation-attribution"), "{document}");
        assert!(document.contains("oldid="), "{document}");
        for asset in &article.media {
            let name = wiki_source::media_download::media_file_name(&asset.source_url).unwrap();
            assert!(
                document.contains(&format!("<strong>{name}</strong>")),
                "{name} not credited"
            );
            assert!(document.contains(&asset.license), "{name}");
            assert!(
                document.contains(&format!("/wiki/File:{}\"", name.replace(' ', "_"))),
                "{name} has no file page link"
            );
        }
        assert_eq!(
            document.matches(" src=").count(),
            article.media.len(),
            "only pack images have a source"
        );
        assert_eq!(document.matches("<img").count(), 6, "3 figures, 3 icons");

        for asset in &article.media {
            let digest = asset.sha256.as_deref().unwrap();
            let (mime, bytes) = wiki_store::pack_media::read_pack_image(&staged, digest)
                .unwrap()
                .unwrap();
            assert_eq!(mime, "image/svg+xml");
            assert!(bytes.starts_with(b"<svg xmlns=\"http://www.w3.org/2000/svg\""));
            assert!(wiki_store::pack_svg::is_clean_svg(&bytes));
        }
        assert!(media.svg_fallbacks().is_empty());

        // An article whose image lost its bytes cannot be packed.
        let mut incomplete = article.clone();
        incomplete.media[1].sha256 = None;
        assert!(matches!(
            write_dump_pack(&[incomplete], &media, &identity, &dir.join("tree2"), &mut Vec::new()),
            Err(DumpPackError::Write(reason)) if reason.contains("no downloaded bytes")
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn diagrams_are_packed_as_lossless_webp_and_say_so() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-webp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut media = DumpMediaStore::create(&dir.join("images")).unwrap();
        let mut transport = Replay {
            diagrams: true,
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        article.validate().unwrap();
        let originals: Vec<Vec<u8>> = transport.requests[2..]
            .iter()
            .map(|url| diagram_png(url))
            .collect();
        assert_eq!(originals.len(), 3);
        for (asset, original) in article.media.iter().zip(&originals) {
            assert_eq!(asset.mime_type, "image/webp");
            assert_eq!(asset.derivation, Some(MediaDerivation::LosslessWebp));
            let stored = fs::read(media.path().join(asset.sha256.as_deref().unwrap())).unwrap();
            assert!(stored.len() < original.len());
            assert_eq!(
                image::load_from_memory(&stored).unwrap().to_rgba8(),
                image::load_from_memory(original).unwrap().to_rgba8(),
                "the same pixels as the downloaded file"
            );
        }

        let identity = DumpPackIdentity {
            pack_id: "hypotenuse-webp",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "hypotenuse",
        };
        let mut pack = Vec::new();
        write_dump_pack(
            std::slice::from_ref(&article),
            &media,
            &identity,
            &dir.join("tree"),
            &mut pack,
        )
        .unwrap();
        let staged = staged_pack(&dir.join("library"), &pack);
        // The installed record keeps the derivation, for attribution.
        let catalog = SnapshotCatalog::open_read_only(&staged.join("catalog.sqlite")).unwrap();
        let mut stored = Vec::new();
        catalog
            .visit_records(&staged, |record| {
                if let PageRecord::Article(article) = record {
                    stored.push(*article);
                }
                Ok::<(), wiki_store::catalog::CatalogError>(())
            })
            .unwrap();
        assert_eq!(stored, [article.clone()]);
        for asset in &article.media {
            let (mime, bytes) =
                wiki_store::pack_media::read_pack_image(&staged, asset.sha256.as_deref().unwrap())
                    .unwrap()
                    .unwrap();
            assert_eq!(mime, "image/webp");
            assert!(bytes.starts_with(b"RIFF"));
        }
        // Best effort: Windows keeps the open library's files.
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_svg_the_sanitiser_refuses_is_packed_as_its_rendering() {
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-svg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        // Wikimedia's hash matches, so the bytes are genuine; the script
        // keeps them from being packed as a vector.
        let hostile = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>x()</script></svg>";
        let sha1 = format!("{:x}", sha1::Sha1::digest(hostile));
        let download = wiki_source::media_download::ImageDownload {
            file_title: "File:Hostile.svg".into(),
            url: "https://upload.wikimedia.org/wikipedia/commons/a/ab/Hostile.svg".into(),
            expected: Some(wiki_source::media_download::Original {
                mime: "image/svg+xml",
                sha1,
                size: hostile.len() as u64,
            }),
            fallback: Some(
                "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/Hostile.svg/1280px-Hostile.svg.png"
                    .into(),
            ),
            original: None,
        };
        let mut transport = replay();
        transport.svg.insert("Hostile.svg".into(), hostile.to_vec());
        let stored = media.fetch(&mut transport, &download).unwrap();
        assert_eq!(stored.mime, "image/png", "the rendering");
        assert_eq!(stored.derivation, None);
        assert_eq!(transport.requests.len(), 2, "original, then rendering");
        assert_eq!(media.svg_fallbacks().len(), 1);
        assert!(media.svg_fallbacks()[0].1.contains("script"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Serves SVG originals; every rendering fails, as Wikimedia's
    /// thumbnailer did for `File:GLYX-133DanFrame1.svg` (2026-12-12).
    struct SvgNoRenderings {
        requests: Vec<String>,
        svg: Vec<u8>,
    }
    impl MediaFileTransport for SvgNoRenderings {
        type Error = String;
        fn get_media(&mut self, url: &str, _accept: &str, _max: usize) -> Result<Vec<u8>, String> {
            self.requests.push(url.to_owned());
            if url.starts_with("https://thumb.wikimedia.org/") {
                Err("HttpStatus(500)".into())
            } else {
                Ok(self.svg.clone())
            }
        }
    }

    fn svg_download(name: &str, svg: &[u8]) -> wiki_source::media_download::ImageDownload {
        wiki_source::media_download::ImageDownload {
            file_title: format!("File:{name}"),
            url: format!("https://upload.wikimedia.org/wikipedia/commons/8/85/{name}"),
            expected: Some(wiki_source::media_download::Original {
                mime: "image/svg+xml",
                sha1: format!("{:x}", sha1::Sha1::digest(svg)),
                size: svg.len() as u64,
            }),
            fallback: Some(format!(
                "https://thumb.wikimedia.org/wikipedia/commons/thumb/8/85/{name}/500px-{name}.png"
            )),
            original: None,
        }
    }

    fn temp_dir_for(label: &str) -> PathBuf {
        // The counter keeps two tests of one process apart when their
        // clock readings are equal, as they can be where the clock is coarse.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "dump-pack-{label}-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    #[test]
    fn an_svg_that_only_wraps_a_png_is_packed_as_that_png() {
        // enwiki *Rapastinel*: `File:GLYX-133DanFrame1.svg` is one <image>
        // holding a base64 PNG. The sanitiser refuses embedded images and
        // Wikimedia's thumbnailer failed on the file (chemistry pack 40).
        let png = diagram_png("Kseg-en.png");
        let encoded = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &png);
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\
             <image width=\"256\" height=\"256\" xlink:href=\"data:image/png;base64,{encoded}\"/></svg>"
        )
        .into_bytes();
        let dir = temp_dir_for("svg-png");
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let mut transport = SvgNoRenderings {
            requests: Vec::new(),
            svg: svg.clone(),
        };
        let download = svg_download("GLYX-133DanFrame1.svg", &svg);
        let stored = media.fetch(&mut transport, &download).unwrap();
        assert_eq!(stored.mime, "image/png");
        assert_eq!(stored.derivation, Some(MediaDerivation::EmbeddedPng));
        assert_eq!(
            fs::read(dir.join(&stored.sha256)).unwrap(),
            png,
            "unchanged"
        );
        assert_eq!(
            transport.requests,
            [download.url.clone()],
            "no rendering asked for"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_svg_with_neither_a_vector_nor_a_rendering_is_left_out() {
        // Genuine (its SHA-1 matches), refused by the sanitiser, and its
        // rendering fails: the image is left out, the build goes on.
        let hostile = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>x()</script></svg>";
        let dir = temp_dir_for("svg-left-out");
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let mut transport = SvgNoRenderings {
            requests: Vec::new(),
            svg: hostile.to_vec(),
        };
        let download = svg_download("Hostile.svg", hostile);
        assert!(media.fetch(&mut transport, &download).is_err());
        assert!(media.unpackable.contains(&download.url));
        assert_eq!(transport.requests.len(), 2, "original, then rendering");
        // A rendering that fails for an SVG the sanitiser accepts is never
        // asked for; a failing original is not a reason to leave out.
        let mut offline = DumpMediaStore::create(&dir.join("offline")).unwrap();
        struct Down;
        impl MediaFileTransport for Down {
            type Error = String;
            fn get_media(&mut self, _: &str, _: &str, _: usize) -> Result<Vec<u8>, String> {
                Err("connection refused".into())
            }
        }
        assert!(offline.fetch(&mut Down, &download).is_err());
        assert!(
            offline.unpackable.is_empty(),
            "an outage still stops the build"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_image_wikimedia_refuses_to_render_with_no_original_is_left_out() {
        // enwiki *Blue pigments*: `File:Van Gogh - Starry Night - Google Art
        // Project.jpg` is a 696 MB JPEG, too large to download, and the
        // thumbnailer answers 422 "Original too large to thumbnail"
        // (chemistry pack 61, 2026-12-12).
        struct Refusing {
            status: &'static str,
        }
        impl MediaFileTransport for Refusing {
            type Error = String;
            fn get_media(&mut self, _: &str, _: &str, _: usize) -> Result<Vec<u8>, String> {
                Err(self.status.to_owned())
            }
            fn is_refused(error: &String) -> bool {
                error == "HttpStatus(422)"
            }
        }
        let download = wiki_source::media_download::ImageDownload {
            file_title: "File:Starry Night.jpg".into(),
            url: "https://thumb.wikimedia.org/wikipedia/commons/thumb/e/ea/Starry_Night.jpg/1280px-Starry_Night.jpg".into(),
            expected: None,
            fallback: None,
            original: None,
        };
        let dir = temp_dir_for("refused");
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let mut refusing = Refusing {
            status: "HttpStatus(422)",
        };
        assert!(media.fetch(&mut refusing, &download).is_err());
        assert!(media.unpackable.contains(&download.url));
        // Rate limits, server errors and outages may pass: the build stops.
        let mut other = DumpMediaStore::create(&dir.join("other")).unwrap();
        for status in ["HttpStatus(429)", "HttpStatus(503)", "connection refused"] {
            let mut failing = Refusing { status };
            assert!(other.fetch(&mut failing, &download).is_err());
            assert!(other.unpackable.is_empty(), "{status}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_svg_that_does_not_match_its_stated_hash_is_packed_only_as_its_rendering() {
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-svg-hash-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        // enwiki *Freshman's dream*: enwiki's imageinfo for
        // `File:Freshman's Dream.svg` names one of two 2012 uploads made
        // 4 seconds apart, Commons and the media host the other.
        let stated = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect/></svg>";
        let served = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><circle/></svg>";
        let download = wiki_source::media_download::ImageDownload {
            file_title: "File:Freshman's Dream.svg".into(),
            url: "https://upload.wikimedia.org/wikipedia/commons/f/f0/Freshman%27s_Dream.svg"
                .into(),
            expected: Some(wiki_source::media_download::Original {
                mime: "image/svg+xml",
                sha1: format!("{:x}", sha1::Sha1::digest(stated)),
                size: stated.len() as u64,
            }),
            fallback: Some(
                "https://thumb.wikimedia.org/wikipedia/commons/thumb/f/f0/Freshman%27s_Dream.svg/500px-Freshman%27s_Dream.svg.png"
                    .into(),
            ),
            original: None,
        };
        let mut transport = replay();
        transport
            .svg
            .insert("Freshman%27s_Dream.svg".into(), served.to_vec());
        let stored = media.fetch(&mut transport, &download).unwrap();
        // The unmatched bytes are never packed, in any form: only the
        // rendering, which no hash covers, as for any rendering.
        assert_eq!(stored.mime, "image/png", "the rendering");
        assert_eq!(stored.derivation, None);
        assert_eq!(transport.requests.len(), 2, "original, then rendering");
        assert_eq!(media.svg_fallbacks().len(), 1);
        assert!(media.svg_fallbacks()[0].1.contains("SHA-1"));
        for object in fs::read_dir(&dir).unwrap() {
            let bytes = fs::read(object.unwrap().path()).unwrap();
            assert!(!bytes.windows(served.len()).any(|w| w == served));
        }
        // An SVG with no rendering to fall back on is still refused.
        let mut other = DumpMediaStore::create(&dir.join("other")).unwrap();
        let no_rendering = wiki_source::media_download::ImageDownload {
            fallback: None,
            ..download
        };
        assert!(other
            .fetch(&mut transport, &no_rendering)
            .unwrap_err()
            .contains("DigestMismatch"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Serves one page's map data, as the Action API does.
    struct MapApi {
        reply: String,
        requests: Vec<String>,
    }

    impl MediaWikiTransport for MapApi {
        type Error = String;
        fn get(&mut self, url: &str, _max: usize) -> Result<Vec<u8>, String> {
            assert!(WikipediaRequests::new("simplewiki")
                .unwrap()
                .accepts_transport_url(url));
            assert!(url.contains("prop=mapdata"), "{url}");
            self.requests.push(url.to_owned());
            Ok(self.reply.clone().into_bytes())
        }
    }

    #[test]
    fn interactive_maps_are_drawn_from_the_base_map_and_the_articles_data() {
        let group = "_477ba0a3c627b1ed526835dae69bd369beac7de4";
        // Real simplewiki markup and map data for Eiffel Tower (page 5246),
        // moved to the tiny test island at (0, 0).
        let html = format!(
            "<p>x</p><a class=\"mw-kartographer-map\" data-zoom=\"6\" data-width=\"250\" \
             data-height=\"200\" data-overlays=\"[&quot;{group}&quot;]\"><img src=\"x\"></a>\
             <a class=\"mw-kartographer-map\" data-lat=\"0.2\" data-lon=\"0.2\" data-zoom=\"7\" \
             data-width=\"300\" data-height=\"200\"><img src=\"y\"></a>"
        );
        let reply = format!(
            "{{\"batchcomplete\":true,\"query\":{{\"pages\":[{{\"pageid\":5246,\"title\":\"Eiffel Tower\",\
             \"mapdata\":[\"{{\\\"{group}\\\":[{{\\\"type\\\":\\\"Feature\\\",\\\"geometry\\\":{{\\\"coordinates\\\":[0.1,0.1],\
             \\\"type\\\":\\\"Point\\\"}},\\\"properties\\\":{{\\\"marker-color\\\":\\\"#5E74F3\\\"}}}}]}}\"]}}]}}}}"
        );
        let page = PublicDumpPage {
            page_id: 5246,
            title: "Eiffel Tower".into(),
            namespace: 0,
            revision_id: 11033818,
            timestamp: "2026-10-01T00:00:00Z".into(),
            redirect_target: None,
        };
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-maps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let requests = WikipediaRequests::new("simplewiki").unwrap();
        let base = crate::map_render::tests::base();
        let mut api = MapApi {
            reply: reply.clone(),
            requests: Vec::new(),
        };
        let mut planner = MapPlanner::default();
        collect_article_maps(&mut api, &requests, &page, &html, &mut planner).unwrap();
        let mut drawn = planner.draw(&base, &[], &mut media).unwrap();
        let maps = drawn.remove(&("simplewiki".to_owned(), 5246)).unwrap();
        assert_eq!(api.requests.len(), 1, "one request for all groups");
        assert_eq!(maps.len(), 2);
        assert_eq!(media.maps_drawn(), 2);
        for map in &maps {
            assert_eq!(map.derivation, Some(MediaDerivation::RenderedMap));
            assert_eq!(map.mime_type, "image/svg+xml");
            let svg = fs::read(dir.join(map.sha256.as_deref().unwrap())).unwrap();
            assert!(wiki_store::pack_svg::is_clean_svg(&svg));
        }
        // The first map fits its marker; the second is at its stated centre.
        assert!(
            maps[0]
                .source_url
                .contains("mlat=0.10000&mlon=0.10000#map=6/"),
            "{}",
            maps[0].source_url
        );
        assert!(
            maps[1].source_url.contains("#map=7/0.20000/0.20000"),
            "{}",
            maps[1].source_url
        );
        let marker =
            String::from_utf8(fs::read(dir.join(maps[0].sha256.as_deref().unwrap())).unwrap())
                .unwrap();
        assert!(marker.contains("fill=\"#5e74f3\""), "{marker}");

        // Map data for other groups (the article changed since the pinned
        // revision): nothing is drawn, and the reason is kept.
        let mut changed = MapApi {
            reply: reply.replace(group, "_0000000000000000000000000000000000000000"),
            requests: Vec::new(),
        };
        let mut other = DumpMediaStore::create(&dir.join("other")).unwrap();
        let mut planner = MapPlanner::default();
        collect_article_maps(&mut changed, &requests, &page, &html, &mut planner).unwrap();
        assert!(planner.draw(&base, &[], &mut other).unwrap().is_empty());
        assert!(
            other.map_notices()[0].1.contains("not the pinned revision"),
            "{:?}",
            other.map_notices()
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn maps_take_street_detail_from_an_extract_covering_them_and_credit_it() {
        use crate::osm_extract::memory::{Element, Memory};
        use crate::osm_extract::MemberKind;
        let extract = Memory {
            elements: vec![
                Element::Node(1, [-0.01, 0.0], vec![]),
                Element::Node(2, [0.01, 0.0], vec![]),
                Element::Node(3, [0.0, -0.02], vec![]),
                Element::Node(4, [0.02, 0.02], vec![]),
                Element::Node(5, [-0.02, 0.02], vec![]),
                Element::Way(10, vec![1, 2], vec![("highway", "primary")]),
                Element::Way(11, vec![3, 4, 5, 3], vec![]),
                Element::Relation(
                    20,
                    vec![(11, MemberKind::Way, "outer")],
                    vec![("type", "boundary"), ("wikidata", "Q42")],
                ),
            ],
            bounds: Some([-1.0, -1.0, 1.0, 1.0]),
            passes: std::cell::Cell::new(0),
        };
        let outline: serde_json::Value = serde_json::json!({
            "type": "ExternalData", "service": "geoshape",
            "url": "https://maps.wikimedia.org/geoshape?getgeojson=1&ids=Q42",
            "properties": {"stroke": "#ff0000"}
        });
        let mut planner = MapPlanner::default();
        planner.articles.push(ArticleMaps {
            key: ArticleKey {
                project: "simplewiki".into(),
                page_id: 7,
            },
            title: "Town".into(),
            frames: vec![MapFrame {
                lat: Some(0.0),
                lon: Some(0.0),
                zoom: Some(12),
                width: 300,
                height: 200,
                groups: vec![],
            }],
            data: vec![vec![outline]],
        });
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-osm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let base = crate::map_render::tests::base();
        let mut drawn = planner.draw(&base, &[&extract], &mut media).unwrap();
        let maps = drawn.remove(&("simplewiki".to_owned(), 7)).unwrap();
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].license, MAP_LICENSE_OSM);
        assert_eq!(media.maps_with_openstreetmap(), 1);
        assert!(media.map_notices().is_empty(), "{:?}", media.map_notices());
        let svg =
            String::from_utf8(fs::read(dir.join(maps[0].sha256.as_deref().unwrap())).unwrap())
                .unwrap();
        assert!(
            svg.contains("stroke=\"#fcd6a4\""),
            "the primary road: {svg}"
        );
        assert!(
            svg.contains("stroke=\"#ff0000\""),
            "the Wikidata outline: {svg}"
        );
        assert!(svg.contains("© OpenStreetMap contributors"), "{svg}");
        fs::remove_dir_all(&dir).unwrap();
    }

    // ---- SEC-002: the exported sample carries attribution for all media ----

    /// Every way an exported pack can fall short of the attribution the
    /// spec requires ("Pack export must retain attribution metadata"),
    /// judged from the manifest alone: the pack-level text licence and the
    /// declared media attribution object.
    fn audit_manifest(manifest: &wiki_pack_format::manifest::Manifest) -> Vec<String> {
        let mut gaps = Vec::new();
        let license = &manifest.metadata.license;
        if !wiki_pack_format::manifest::valid_spdx(&license.text_spdx) {
            gaps.push(format!(
                "pack text licence {:?} is not stated",
                license.text_spdx
            ));
        } else if wiki_source::attribution::text_license_name(&license.text_spdx).is_none() {
            gaps.push(format!(
                "pack text licence {} has no known name or link",
                license.text_spdx
            ));
        }
        if manifest.metadata.counts.media > 0 {
            match &license.attribution_object {
                Some(path) if manifest.objects.iter().any(|o| &o.path == path) => {}
                other => gaps.push(format!(
                    "media attribution object {other:?} is not in the pack"
                )),
            }
        }
        gaps
    }

    /// The gaps in one stored article's revision attribution and in the
    /// credit of each media object, including what the offline reader
    /// would show for it.
    fn audit_article(article: &Article, text_spdx: &str) -> Vec<String> {
        let mut gaps = Vec::new();
        let at = |what: &str| format!("{}: {what}", article.title);
        // Revision and history attribution: the exact revision, its time and
        // the language and title the reader links the history from.
        if article.revision.revision_id == 0 {
            gaps.push(at("no revision id"));
        }
        if article.revision.timestamp.trim().is_empty() {
            gaps.push(at("no revision timestamp"));
        }
        if article.revision.content_sha256.len() != 64 {
            gaps.push(at("no content digest"));
        }
        let credits =
            wiki_source::attribution::attribution_section_for_license(article, Some(text_spdx));
        if !credits.contains(&format!("oldid={}", article.revision.revision_id))
            || !credits.contains("action=history")
        {
            gaps.push(at("the reader cannot link the revision and its history"));
        }
        for (n, asset) in article.media.iter().enumerate() {
            let at =
                |what: &str| format!("{} media {n} ({}): {what}", article.title, asset.source_url);
            if asset.creator.trim().is_empty() {
                gaps.push(at("no creator"));
            }
            if asset.license.trim().is_empty() {
                gaps.push(at("no licence"));
            }
            if asset.attribution.trim().is_empty() {
                gaps.push(at("no attribution text"));
            }
            match url::Url::parse(&asset.source_url) {
                Ok(url) if url.scheme() == "https" && url.host_str().is_some() => {}
                _ => gaps.push(at("no https source or file page")),
            }
            let digest_ok = asset
                .sha256
                .as_deref()
                .is_some_and(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()));
            if !digest_ok {
                gaps.push(at("no content digest"));
            }
            // A pack that converted the file must say so, and the note must
            // match the format it stored. SVG is always rebuilt by the pack
            // and WebP is never a Wikimedia original here.
            let converted = asset.mime_type == "image/svg+xml"
                || (asset.mime_type == "image/webp" && !asset.source_url.ends_with(".webp"));
            match asset.derivation {
                None if converted => gaps.push(at("converted but no derivation note")),
                Some(d) if d.stored_mime() != asset.mime_type => {
                    gaps.push(at("derivation does not match the stored format"))
                }
                _ => {}
            }
        }
        // What the reader shows: one credit per media object, each with its
        // creator, licence, source link and conversion note.
        let items: Vec<&str> = credits.split("<li>").skip(1).collect();
        if items.len() != article.media.len() {
            gaps.push(at("the reader does not credit every media object"));
        } else {
            for (n, (asset, item)) in article.media.iter().zip(items).enumerate() {
                let escaped = |text: &str| {
                    text.trim()
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&quot;")
                        .replace('\'', "&#39;")
                };
                let shown = !asset.creator.trim().is_empty()
                    && !asset.license.trim().is_empty()
                    && item.contains(&escaped(&asset.creator))
                    && item.contains(&escaped(&asset.license))
                    && item.contains(">Source</a>")
                    && asset.derivation.is_none_or(|d| {
                        item.contains(wiki_source::attribution::derivation_note(d))
                    });
                if !shown {
                    gaps.push(format!(
                        "{} media {n}: its credit is incomplete in the reader",
                        article.title
                    ));
                }
            }
        }
        gaps
    }

    /// The built pack unpacked into `parent`, with what its format promises
    /// checked: every object against the manifest, the article shards
    /// against the catalog, the images against the articles and the
    /// declared counts against the records.
    fn staged_pack(parent: &Path, pack: &[u8]) -> PathBuf {
        // Staging accepts only a private directory.
        let mut private = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
        private.create(parent).unwrap();
        let (manifest, staged) =
            wiki_pack_format::stage::stage_container(&mut Cursor::new(pack), parent, "staged")
                .unwrap();
        let attribution = manifest.metadata.license.attribution_object.as_deref();
        let shards = manifest
            .objects
            .iter()
            .filter(|object| {
                let path = object.path.as_str();
                path != "catalog.sqlite"
                    && path != "search.sqlite"
                    && Some(path) != attribution
                    && !wiki_store::pack_media::is_media_object(path)
            })
            .map(|object| {
                (
                    object.path.clone(),
                    (object.bytes, object.sha256.to_ascii_lowercase()),
                )
            })
            .collect();
        let catalog = SnapshotCatalog::open_read_only(&staged.join("catalog.sqlite")).unwrap();
        catalog
            .verify_manifest_shard_hashes(&staged, &shards)
            .unwrap();
        let mut articles = Vec::new();
        catalog
            .visit_records(&staged, |record| {
                if let PageRecord::Article(article) = record {
                    articles.push(*article);
                }
                Ok::<(), wiki_store::catalog::CatalogError>(())
            })
            .unwrap();
        let (required, without_bytes) = required_images(&articles).unwrap();
        wiki_store::pack_media::check_pack_media(
            &staged,
            &manifest.objects,
            attribution,
            manifest.metadata.counts.media,
            &required,
            &without_bytes,
        )
        .unwrap();
        let metadata = snapshot_pack_metadata(
            &staged,
            manifest.metadata.source.clone(),
            &manifest.metadata.definition_sha256,
            &manifest.metadata.license.text_spdx,
        )
        .unwrap();
        assert_eq!(metadata.counts, manifest.metadata.counts);
        staged
    }

    /// Install `pack` as the app would and read back what it stored.
    fn exported_articles(
        pack: &[u8],
        root: &Path,
    ) -> (wiki_pack_format::manifest::Manifest, Vec<Article>, PathBuf) {
        let manifest =
            wiki_pack_format::container::verify_container(&mut Cursor::new(pack)).unwrap();
        let staged = staged_pack(root, pack);
        let catalog = SnapshotCatalog::open_read_only(&staged.join("catalog.sqlite")).unwrap();
        let mut stored = Vec::new();
        catalog
            .visit_records(&staged, |record| {
                if let PageRecord::Article(article) = record {
                    stored.push(*article);
                }
                Ok::<(), wiki_store::catalog::CatalogError>(())
            })
            .unwrap();
        (manifest, stored, staged)
    }

    /// Draw two maps, one from the base map alone and one with
    /// OpenStreetMap detail, as the builder does for an article's maps.
    fn sample_maps(media: &mut DumpMediaStore) -> Vec<MediaAsset> {
        use crate::osm_extract::memory::{Element, Memory};
        let base = crate::map_render::tests::base();
        let html = "<a class=\"mw-kartographer-map\" data-lat=\"0.2\" data-lon=\"0.2\" \
                    data-zoom=\"7\" data-width=\"300\" data-height=\"200\"><img src=\"y\"></a>";
        let page = PublicDumpPage {
            page_id: 5246,
            title: "Eiffel Tower".into(),
            namespace: 0,
            revision_id: 11033818,
            timestamp: "2026-10-01T00:00:00Z".into(),
            redirect_target: None,
        };
        let requests = WikipediaRequests::new("simplewiki").unwrap();
        let mut api = MapApi {
            reply: String::new(),
            requests: Vec::new(),
        };
        let mut planner = MapPlanner::default();
        collect_article_maps(&mut api, &requests, &page, html, &mut planner).unwrap();
        assert!(api.requests.is_empty(), "no map data needed");
        let mut maps = planner
            .draw(&base, &[], media)
            .unwrap()
            .remove(&("simplewiki".to_owned(), 5246))
            .unwrap();
        let extract = Memory {
            elements: vec![
                Element::Node(1, [-0.01, 0.0], vec![]),
                Element::Node(2, [0.01, 0.0], vec![]),
                Element::Way(10, vec![1, 2], vec![("highway", "primary")]),
            ],
            bounds: Some([-1.0, -1.0, 1.0, 1.0]),
            passes: std::cell::Cell::new(0),
        };
        let mut planner = MapPlanner::default();
        planner.articles.push(ArticleMaps {
            key: ArticleKey {
                project: "simplewiki".into(),
                page_id: 7,
            },
            title: "Town".into(),
            frames: vec![MapFrame {
                lat: Some(0.0),
                lon: Some(0.0),
                zoom: Some(12),
                width: 300,
                height: 200,
                groups: vec![],
            }],
            data: vec![vec![]],
        });
        maps.extend(
            planner
                .draw(&base, &[&extract], media)
                .unwrap()
                .remove(&("simplewiki".to_owned(), 7))
                .unwrap(),
        );
        maps
    }

    type ExportedSample = (
        PathBuf,
        wiki_pack_format::manifest::Manifest,
        Vec<Article>,
        PathBuf,
    );

    /// Build the Hypotenuse sample pack the way `wiki-pack build-dump-pack`
    /// does (dump page, rendered revision, downloaded and converted images,
    /// drawn maps, `write_dump_pack`), install the exported file, and read
    /// back what it stored.
    fn export_sample(label: &str, diagrams: bool) -> ExportedSample {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-sec002-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut media = DumpMediaStore::create(&dir.join("images")).unwrap();
        let mut transport = Replay {
            diagrams,
            ..replay()
        };
        let mut article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        let maps = sample_maps(&mut media);
        attach_maps(&mut article, maps).unwrap();
        let identity = DumpPackIdentity {
            pack_id: "hypotenuse-sec002",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "hypotenuse",
        };
        let mut pack = Vec::new();
        write_dump_pack(
            std::slice::from_ref(&article),
            &media,
            &identity,
            &dir.join("tree"),
            &mut pack,
        )
        .unwrap();
        let (manifest, stored, installed) = exported_articles(&pack, &dir.join("library"));
        assert_eq!(stored, [article], "the export stores the article as built");
        // Kept for tests that convert the exported pack (REM-014.3).
        fs::write(dir.join("exported.wpack"), &pack).unwrap();
        (dir, manifest, stored, installed)
    }

    /// REM-014.3 (R-014): a large animated diagram is packed as its first
    /// frame, and the article keeps the file's creator, licence and source
    /// with a derivation saying so. The export stores it unchanged, the
    /// credits section says the animation is online only, and the pack's
    /// bytes are the still the builder made.
    #[test]
    fn a_large_animation_is_packed_as_a_credited_still_through_export() {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, Rgba, RgbaImage};
        let mut seed = 7u32;
        let mut gif = Vec::new();
        {
            let mut encoder = GifEncoder::new_with_speed(&mut gif, 30);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for _ in 0..24 {
                let frame = RgbaImage::from_fn(480, 270, |_, _| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let v = (seed >> 24) as u8;
                    Rgba([v, v / 2, 255 - v, 255])
                });
                encoder
                    .encode_frame(Frame::from_parts(
                        frame,
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        assert!(gif.len() > crate::image_reencode::ANIMATION_STILL_BYTES);
        let animation_bytes = gif.len();

        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-rem014-3-gif-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let mut media = DumpMediaStore::create(&dir.join("images")).unwrap();
        let mut transport = Replay {
            animation: Some(("File:Pythagorean.svg", 480, gif)),
            ..replay()
        };
        let article = render_dump_article(
            &mut transport,
            "enwiki",
            "en",
            &selected[0],
            &mut media,
            None,
        )
        .unwrap();
        let still: Vec<_> = article
            .media
            .iter()
            .filter(|asset| asset.derivation == Some(MediaDerivation::FirstFrameStill))
            .collect();
        assert_eq!(still.len(), 1, "{:?}", article.media);
        let still = still[0];
        assert_eq!(still.mime_type, "image/webp");
        assert!(
            still.source_url.contains("Pythagorean"),
            "{}",
            still.source_url
        );
        assert!(!still.creator.trim().is_empty());
        assert!(!still.license.trim().is_empty());
        assert!(!still.attribution.trim().is_empty());
        assert!(
            article.omitted_media.is_empty(),
            "{:?}",
            article.omitted_media
        );
        assert_eq!(
            audit_article(&article, "CC-BY-SA-4.0"),
            Vec::<String>::new()
        );
        let credits = wiki_source::attribution::attribution_section_for_license(
            &article,
            Some("CC-BY-SA-4.0"),
        );
        assert!(credits.contains(wiki_source::attribution::derivation_note(
            MediaDerivation::FirstFrameStill
        )));

        let identity = DumpPackIdentity {
            pack_id: "hypotenuse-gif",
            project: "enwiki",
            generation: "2026-11-01",
            inventory_sha256: &"ab".repeat(32),
            definition_sha256: &"cd".repeat(32),
            definition_id: "hypotenuse",
        };
        let mut pack = Vec::new();
        write_dump_pack(
            std::slice::from_ref(&article),
            &media,
            &identity,
            &dir.join("tree"),
            &mut pack,
        )
        .unwrap();
        let (_, stored, installed) = exported_articles(&pack, &dir.join("library"));
        assert_eq!(
            stored,
            [article.clone()],
            "the export stores the still as built"
        );
        let (mime, packed) =
            wiki_store::pack_media::read_pack_image(&installed, still.sha256.as_deref().unwrap())
                .unwrap()
                .unwrap();
        assert_eq!(mime, "image/webp");
        assert!(packed.len() < animation_bytes / 4, "{} bytes", packed.len());
        let shown = image::load_from_memory(&packed).unwrap();
        assert_eq!(
            (shown.width(), shown.height()),
            (480, 270),
            "one whole frame"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// REM-014.3 (R-014): converting the exported science/maths sample to
    /// pack format v2 and installing it keeps the article exactly as built:
    /// its formulas, captions and references, and every media object's
    /// creator, licence, source, attribution and derivation, for both SVG
    /// and WebP diagrams and both drawn maps. Every image resolves to the
    /// bytes the builder made.
    #[test]
    fn converting_the_exported_sample_keeps_every_credit_and_visual() {
        use crate::convert_v2::{convert, ConvertOptions, SubjectInput};
        for (label, diagrams) in [("v2-svg", false), ("v2-webp", true)] {
            let (dir, _, built, installed) = export_sample(label, diagrams);
            let built = &built[0];
            assert!(built.rendered_html.contains("<math"));
            assert!(built.rendered_html.contains("<figcaption"));
            assert_eq!(built.media.len(), 5);
            let out = dir.join("v2");
            convert(
                &[SubjectInput {
                    subject: "maths".into(),
                    packs: vec![dir.join("exported.wpack")],
                }],
                &out,
                &ConvertOptions {
                    articles_per_pack: 10,
                    ..ConvertOptions::default()
                },
            )
            .unwrap();
            let library = wiki_store::library::Library::open(&dir.join("v2-library"), &[]).unwrap();
            let mut packs: Vec<_> = fs::read_dir(&out)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "wpack"))
                .collect();
            packs.sort();
            assert!(!packs.is_empty());
            for pack in &packs {
                library
                    .install(fs::File::open(pack).unwrap(), u64::MAX, |_| true)
                    .unwrap();
            }
            let converted = library
                .article("enwiki", built.key.page_id)
                .unwrap()
                .expect("the converted article reads");
            assert_eq!(converted.media, built.media, "{label}: a credit changed");
            assert_eq!(converted.references, built.references, "{label}");
            assert_eq!(converted.rendered_html, built.rendered_html, "{label}");
            assert_eq!(converted, *built, "{label}");
            for asset in &built.media {
                let digest = asset.sha256.as_deref().unwrap();
                let (_, expected) = wiki_store::pack_media::read_pack_image(&installed, digest)
                    .unwrap()
                    .unwrap();
                let (_, found) = library
                    .image(digest)
                    .unwrap()
                    .unwrap_or_else(|| panic!("{label}: {} does not resolve", asset.source_url));
                assert_eq!(found, expected, "{label}: {} changed", asset.source_url);
            }
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_exported_sample_credits_every_embedded_media_object() {
        let mut checked = 0;
        // SVG diagrams kept as vectors, and the same diagrams as lossless
        // WebP; both with drawn maps (plain and OpenStreetMap).
        for (label, diagrams, expect) in [
            ("svg", false, MediaDerivation::SanitizedSvg),
            ("webp", true, MediaDerivation::LosslessWebp),
        ] {
            let (dir, manifest, articles, installed) = export_sample(label, diagrams);
            assert_eq!(articles.len(), 1);
            let article = &articles[0];
            assert_eq!(article.media.len(), 5, "3 images and 2 drawn maps");
            assert_eq!(manifest.metadata.counts.media, 5, "maps are pack media too");
            assert_eq!(manifest.metadata.license.text_spdx, "CC-BY-SA-4.0");
            let derivations: Vec<_> = article.media.iter().map(|m| m.derivation).collect();
            let map = Some(MediaDerivation::RenderedMap);
            assert_eq!(
                derivations,
                [Some(expect), Some(expect), Some(expect), map, map]
            );

            // Positive: nothing is missing.
            let text = manifest.metadata.license.text_spdx.clone();
            assert_eq!(audit_manifest(&manifest), Vec::<String>::new());
            assert_eq!(audit_article(article, &text), Vec::<String>::new());
            // Every pack image is present with its recorded format.
            for asset in article.media.iter().filter(|m| m.derivation != map) {
                let digest = asset.sha256.as_deref().unwrap();
                let (mime, _) = wiki_store::pack_media::read_pack_image(&installed, digest)
                    .unwrap()
                    .unwrap();
                assert_eq!(mime, asset.mime_type);
            }
            checked += article.media.len();

            // Negative: damage one field of one object and the audit says
            // which object and what is missing.
            type Strip = fn(&mut MediaAsset);
            let strips: [(&str, Strip); 8] = [
                ("no creator", |m| m.creator = " ".into()),
                ("no licence", |m| m.license.clear()),
                ("no attribution text", |m| m.attribution.clear()),
                ("no https source", |m| m.source_url = "file:///x.svg".into()),
                ("no https source", |m| m.source_url.clear()),
                ("no content digest", |m| m.sha256 = None),
                ("derivation", |m| m.derivation = None),
                ("derivation does not match", |m| {
                    m.derivation = Some(if m.mime_type == "image/svg+xml" {
                        MediaDerivation::LosslessWebp
                    } else {
                        MediaDerivation::SanitizedSvg
                    })
                }),
            ];
            for index in 0..article.media.len() {
                for (expected, strip) in strips {
                    let mut damaged = article.clone();
                    strip(&mut damaged.media[index]);
                    assert_ne!(damaged, *article, "{expected} changes nothing");
                    let gaps = audit_article(&damaged, &text);
                    let mine = format!("media {index}");
                    assert!(
                        gaps.iter()
                            .any(|g| g.contains(&mine) && g.contains(expected)),
                        "{label}: media {index} {expected}: {gaps:?}"
                    );
                    assert!(
                        gaps.iter().all(|g| g.contains(&mine)),
                        "only the damaged object is reported: {gaps:?}"
                    );
                }
            }
            for strip in [
                (|a: &mut Article| a.revision.revision_id = 0) as fn(&mut Article),
                |a| a.revision.timestamp.clear(),
                |a| a.revision.content_sha256.clear(),
                |a| a.title.clear(),
                |a| a.language.clear(),
            ] {
                let mut damaged = article.clone();
                strip(&mut damaged);
                assert!(!audit_article(&damaged, &text).is_empty());
            }

            // Pack-level text licence and attribution object.
            type StripManifest = fn(&mut wiki_pack_format::manifest::Manifest);
            for strip in [
                (|m: &mut wiki_pack_format::manifest::Manifest| {
                    m.metadata.license.text_spdx.clear()
                }) as StripManifest,
                |m| m.metadata.license.text_spdx = "Proprietary".into(),
                |m| m.metadata.license.attribution_object = None,
                |m| m.metadata.license.attribution_object = Some("media/missing".into()),
            ] {
                let mut bad = manifest.clone();
                strip(&mut bad);
                assert!(!audit_manifest(&bad).is_empty());
            }
            fs::remove_dir_all(&dir).unwrap();
        }
        assert_eq!(checked, 10);
    }
    #[test]
    fn an_image_that_cannot_be_downloaded_fails_the_article() {
        let (bytes, member) = dump(1383416967);
        let selected = select(&bytes, &member, &["Hypotenuse"]).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-broken-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let mut broken = Replay {
            broken: Some("Pythagorean.svg"),
            ..replay()
        };
        match render_dump_article(&mut broken, "enwiki", "en", &selected[0], &mut media, None) {
            Err(DumpPackError::Render { title, reason }) => {
                assert_eq!(title, "Hypotenuse");
                assert!(
                    reason.contains("File:Pythagorean.svg: download failed"),
                    "{reason}"
                );
            }
            other => panic!("expected a failed download, got {other:?}"),
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mismatched_dumps_missing_titles_and_other_revisions_are_refused() {
        let (bytes, member) = dump(1383416967);
        // A corrupted member is refused before any page is used.
        let mut corrupt = bytes.clone();
        let last = corrupt.len() - 1;
        corrupt[last] ^= 1;
        assert!(matches!(
            select(&corrupt, &member, &["Hypotenuse"]),
            Err(DumpPackError::Dump(_))
        ));
        // Talk pages and absent titles are not articles of this dump.
        match select(&bytes, &member, &["Talk:Hypotenuse", "Nope"]) {
            Err(DumpPackError::NotInDump(missing)) => {
                assert_eq!(missing, ["Talk:Hypotenuse", "Nope"])
            }
            other => panic!("expected NotInDump, got {other:?}"),
        }
        // The API renders a different revision than the dump names: refused.
        let (older, member) = dump(1375841497);
        let selected = select(&older, &member, &["Hypotenuse"]).unwrap();
        let dir = std::env::temp_dir().join(format!(
            "dump-pack-mismatch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut media = DumpMediaStore::create(&dir).unwrap();
        let mut replay = replay();
        match render_dump_article(&mut replay, "enwiki", "en", &selected[0], &mut media, None) {
            Err(DumpPackError::RevisionChanged(title)) => assert_eq!(title, "Hypotenuse"),
            other => panic!("expected a revision mismatch, got {other:?}"),
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// PUI-004 accept: a build started from the workspace (as the desktop
    /// app starts it) is estimated from measured numbers, can be followed
    /// from a fresh view of the workspace while it runs, and leaves a pack
    /// that validates, stays listed and exports as a verified copy.
    #[test]
    fn a_build_started_from_the_workspace_is_followed_and_its_pack_kept() {
        use crate::build_job::{JobState, Takeover};
        use crate::pack_build::{BuildProgress, MapSources};
        use crate::workspace::Workspace;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("workspace-build");
        let download = dir.join("download.xml.bz2");
        fs::write(&download, &bytes).unwrap();
        let root = dir.join("ws");
        let workspace = Workspace::open(&root).unwrap();
        let definition = geometry_definition(&member);
        workspace.save_definition(&definition).unwrap();

        // Nothing starts before the source is imported.
        assert!(workspace
            .create_job(&definition.definition_id)
            .unwrap_err()
            .to_string()
            .contains("is not imported into this workspace yet"));
        workspace
            .import_source(&definition, &download, &mut |_| {})
            .unwrap();

        // No finished build yet: sizes are unknown, never guessed.
        let articles = workspace
            .selected_articles(&definition, &mut |_| {})
            .unwrap();
        assert_eq!(articles, 1);
        let before = workspace.estimate(&definition, articles).unwrap();
        assert_eq!(before.source_bytes, bytes.len() as u64);
        assert_eq!(before.based_on_builds, 0);
        assert_eq!(
            (
                before.download_bytes,
                before.pack_bytes,
                before.working_bytes
            ),
            (None, None, None)
        );

        let id = workspace.create_job(&definition.definition_id).unwrap();
        assert_eq!(id, "geometry-basics-1");
        let job = workspace.job(&id).unwrap();
        assert!(workspace.job("../ws").is_err(), "only listed jobs open");

        // While it runs, another view of the workspace sees its progress.
        let mut seen_running = Vec::new();
        let report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |step| {
                    if let BuildProgress::Article { .. } | BuildProgress::Writing = step {
                        let listed = Workspace::open(&root).unwrap().jobs().unwrap();
                        seen_running.push((
                            listed[0].state,
                            listed[0].stage.clone(),
                            listed[0].artifacts.clone(),
                        ));
                    }
                },
            )
            .unwrap();
        assert!(!seen_running.is_empty());
        for (state, stage, artifact) in &seen_running {
            assert_eq!(*state, Some(JobState::Running));
            assert!(stage.is_some());
            assert_eq!(*artifact, None, "nothing is offered while it runs");
        }

        // Afterwards, a fresh view lists the verified pack with the report.
        let listed = Workspace::open(&root).unwrap().jobs().unwrap();
        assert_eq!(listed[0].state, Some(JobState::Succeeded));
        assert_eq!(listed[0].report.as_ref(), Some(&report));
        assert_eq!(listed[0].downloaded_bytes, report.downloaded_bytes);
        assert!(report.downloaded_bytes > 0 && report.media_bytes > 0 && report.index_bytes > 0);
        let set = listed[0].artifacts.clone().unwrap();
        assert_eq!(set.files.len(), 2, "an article pack and its image volume");
        assert_eq!(set.files[0].output.kind, "images", "volumes first");
        assert_eq!(listed[0].artifact_bytes, Some(report.pack_bytes));
        assert_eq!(
            report.pack_bytes,
            set.files
                .iter()
                .map(|file| fs::metadata(&file.path).unwrap().len())
                .sum::<u64>(),
            "the measured size is the whole set"
        );

        // Measured sizes now scale the next estimate.
        let after = workspace.estimate(&definition, 2).unwrap();
        assert_eq!((after.based_on_builds, after.based_on_articles), (1, 1));
        assert_eq!(after.download_bytes, Some(2 * report.downloaded_bytes));
        assert_eq!(after.pack_bytes, Some(2 * report.pack_bytes));
        assert_eq!(after.images, Some(2 * report.images as u64));
        assert_eq!(
            after.working_bytes,
            Some(
                2 * (report.downloaded_bytes
                    + report.pack_bytes
                    + report.installed_bytes.max(report.pack_bytes))
            )
        );

        // Export writes a verified copy of the whole set into a new folder;
        // an existing folder, a bad name or a missing job is refused.
        let exported = dir.join("geometry");
        assert_eq!(
            workspace.export_job(&id, &exported).unwrap(),
            report.pack_bytes
        );
        for file in &set.files {
            assert_eq!(
                fs::read(exported.join(&file.output.file)).unwrap(),
                fs::read(&file.path).unwrap()
            );
        }
        assert_eq!(fs::read_dir(&exported).unwrap().count(), set.files.len());
        // REM-013.3: the verified export released the job's image cache.
        assert!(!job.dir().join("images").exists());
        assert!(job.record().unwrap().image_cleanup.is_some());
        assert!(workspace.export_job(&id, &exported).is_err(), "it exists");
        for bad in [
            dir.join(".hidden"),
            dir.join("missing/x"),
            PathBuf::from("/"),
        ] {
            assert!(workspace.export_job(&id, &bad).is_err(), "{bad:?}");
        }
        assert!(workspace.export_job("nope", &dir.join("x")).is_err());
        assert_eq!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
                .count(),
            0
        );

        // A second build of the same definition is a new job.
        assert_eq!(
            workspace.create_job(&definition.definition_id).unwrap(),
            "geometry-basics-2"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// UPD-003 accept: a definition built from one dump generation is
    /// pinned to a newer one only through that generation's checksum list
    /// (digest checked, member declared), keeps the user's selection, and
    /// rebuilds as a new pack (its own name and snapshot) that can be
    /// compared with the earlier build article by article.
    #[test]
    fn a_definition_is_rebuilt_from_a_newer_dump_and_compared_with_its_earlier_pack() {
        use crate::build_job::Takeover;
        use crate::pack_build::MapSources;
        use crate::workspace::Workspace;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("rebuild");
        let workspace = Workspace::open(&dir.join("ws")).unwrap();
        let definition = geometry_definition(&member);
        workspace.save_definition(&definition).unwrap();
        let download = dir.join("download.xml.bz2");
        fs::write(&download, &bytes).unwrap();
        workspace
            .import_source(&definition, &download, &mut |_| {})
            .unwrap();
        let run = |id: &str| {
            workspace
                .job(id)
                .unwrap()
                .run(
                    &mut replay(),
                    &MapSources::default(),
                    Takeover::IfStale,
                    &mut |_| {},
                )
                .unwrap()
        };
        let first = workspace.create_job("geometry-basics").unwrap();
        run(&first);

        // The newer generation's checksum list, as published.
        let newer = "enwiki-2026-12-01-p1p2.xml.bz2";
        let inventory = format!("{}  {newer}\n", member.sha256);
        let digest = format!("{:x}", Sha256::digest(inventory.as_bytes()));
        let rebase = |generation: &str, inventory: &[u8], digest: &str, member: Option<&str>| {
            workspace.rebase_definition(
                "geometry-basics",
                &crate::workspace::RebaseRequest {
                    generation,
                    inventory,
                    inventory_sha256: digest,
                    member,
                    tables_from: None,
                },
                &mut |_| {},
            )
        };
        // Refused: a digest that does not match, a list for another
        // generation, a member it does not declare, an older generation.
        assert!(rebase("2026-12-01", inventory.as_bytes(), &"0".repeat(64), None).is_err());
        assert!(rebase("2027-01-01", inventory.as_bytes(), &digest, None).is_err());
        assert!(rebase(
            "2026-12-01",
            inventory.as_bytes(),
            &digest,
            Some("other.xml.bz2")
        )
        .is_err());
        let older = format!("{}  enwiki-2026-10-01-p1p2.xml.bz2\n", member.sha256);
        let older_digest = format!("{:x}", Sha256::digest(older.as_bytes()));
        assert!(rebase("2026-10-01", older.as_bytes(), &older_digest, None).is_err());
        assert_eq!(
            workspace.definition("geometry-basics").unwrap(),
            definition,
            "unchanged"
        );

        let rebased = rebase("2026-12-01", inventory.as_bytes(), &digest, None).unwrap();
        assert_eq!(rebased.previous, definition);
        let updated = workspace.definition("geometry-basics").unwrap();
        assert_eq!(updated, rebased.definition);
        assert_eq!(updated.pack_id, "geometry-basics-20261201");
        assert_eq!(updated.include, definition.include, "the selection is kept");
        assert_eq!(updated.source.member, newer);
        assert_eq!(updated.source.inventory_sha256, digest);

        // Building needs the new member, imported against its pinned digest.
        assert!(workspace.create_job("geometry-basics").is_err());
        let mut tampered = bytes.clone();
        tampered[0] ^= 1;
        fs::write(&download, &tampered).unwrap();
        assert!(workspace
            .import_source(&updated, &download, &mut |_| {})
            .is_err());
        fs::write(&download, &bytes).unwrap();
        workspace
            .import_source(&updated, &download, &mut |_| {})
            .unwrap();
        let second = workspace.create_job("geometry-basics").unwrap();
        let report = run(&second);
        assert_eq!(report.pack_id, "geometry-basics-20261201");
        assert_eq!(report.generation, "2026-12-01");

        // The earlier pack is kept and found as the one to compare with.
        assert_eq!(
            workspace.previous_build(&second).unwrap(),
            Some(first.clone())
        );
        assert_eq!(workspace.previous_build(&first).unwrap(), None);
        let comparison = workspace.compare_jobs(&first, &second).unwrap();
        // The same through a relative workspace path (as `wiki-pack
        // workspace ws compare …` run beside it gives one).
        // Unix paths: built by climbing from the working folder to `/`.
        #[cfg(unix)]
        {
            let cwd = std::env::current_dir().unwrap();
            let relative: PathBuf = cwd
                .components()
                .skip(1)
                .map(|_| std::path::Component::ParentDir.as_os_str())
                .collect::<PathBuf>()
                .join(dir.join("ws").strip_prefix("/").unwrap());
            assert!(relative.is_relative());
            assert_eq!(
                Workspace::open(&relative)
                    .unwrap()
                    .compare_jobs(&first, &second)
                    .unwrap(),
                comparison
            );
        }
        assert_eq!(comparison.old.snapshot, "20261101");
        assert_eq!(comparison.new.snapshot, "20261201");
        assert_eq!(comparison.new.pack_id, "geometry-basics-20261201-01");
        assert_eq!(comparison.unchanged, 1, "{comparison:?}");
        assert!(comparison.revised.is_empty() && comparison.added.is_empty());
        assert!(comparison.images_kept > 0 && comparison.images_added == 0);
        // Nothing is left behind by comparing.
        assert!(fs::read_dir(workspace.jobs_root())
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with(".compare")));

        // Exported, both install side by side (as the apps import them),
        // labelled custom: a rebuild is never passed off as official.
        let library = dir.join("library");
        fs::create_dir(&library).unwrap();
        for (job, pack_id) in [
            (&first, "geometry-basics"),
            (&second, "geometry-basics-20261201"),
        ] {
            let folder = dir.join(pack_id);
            workspace.export_job(job, &folder).unwrap();
            let mut files: Vec<PathBuf> = fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            files.sort();
            // As a folder import does: image volumes before article packs.
            files.sort_by_key(|path| !path.to_string_lossy().contains("-images-"));
            let library = wiki_store::library::Library::open(&library, &[]).unwrap();
            for file in files {
                let installed = library
                    .install(fs::File::open(&file).unwrap(), u64::MAX, |summary| {
                        summary.trust == wiki_pack_format::v2::signature::Trust::Custom
                    })
                    .unwrap();
                assert!(
                    installed.publisher.is_none(),
                    "{pack_id} claims no publisher"
                );
                assert!(
                    installed.pack_id.starts_with(pack_id),
                    "{}",
                    installed.pack_id
                );
            }
        }
        let library = wiki_store::library::Library::open(&library, &[]).unwrap();
        let listed = library.packs().unwrap();
        assert_eq!(listed.len(), 4, "both builds, side by side");
        assert!(listed.iter().all(|pack| pack.publisher.is_none()));
        let mut snapshots: Vec<&str> = listed.iter().map(|pack| pack.snapshot.as_str()).collect();
        snapshots.dedup();
        assert_eq!(snapshots, ["20261101", "20261201"]);
        assert!(library.article("enwiki", 251366).unwrap().is_some());
        // Best effort: Windows keeps the open library's files.
        let _ = fs::remove_dir_all(&dir);
    }

    /// PUI-005, REM-002 accept: the CLI's direct build (`wiki-pack build`,
    /// through `build_pack` and `build_output::complete`) and a workspace
    /// job (the desktop app and `wiki-pack workspace build`, through
    /// `Workspace::create_job` and `BuildJob::run`) turn the same source and
    /// definition into the same verified set of current-format packs, byte
    /// for byte, with the same report; and they fail the same way on the
    /// same bad input.
    #[test]
    fn the_cli_and_the_app_build_the_same_verified_pack() {
        use crate::build_job::{JobError, JobState, Takeover};
        use crate::pack_build::{build_pack, MapSources};
        use crate::workspace::Workspace;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("parity");
        let definition = geometry_definition(&member);

        // The CLI: `wiki-pack import` then `wiki-pack build`.
        let source_dir = dir.join("source");
        fs::create_dir(&source_dir).unwrap();
        let member_path = source_dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let cli_built = dir.join(".cli.built.wpack");
        let mut cli_report = build_pack(
            &definition,
            &member_path,
            &dir.join("cli-tree"),
            &cli_built,
            &mut replay(),
            &MapSources::default(),
            &mut |_| {},
        )
        .unwrap();
        let cli_folder = dir.join("cli");
        let cli_files =
            crate::build_output::complete(&definition, &cli_built, &cli_folder).unwrap();
        cli_report.pack_bytes = cli_files.iter().map(|file| file.bytes).sum();
        cli_report.installed_bytes =
            crate::build_output::installed_bytes(&cli_folder, &cli_files).unwrap();

        // The app: imported into a workspace, built as a job.
        let workspace = Workspace::open(&dir.join("ws")).unwrap();
        workspace.save_definition(&definition).unwrap();
        workspace
            .import_source(&definition, &member_path, &mut |_| {})
            .unwrap();
        let job_id = workspace.create_job(&definition.definition_id).unwrap();
        let job = workspace.job(&job_id).unwrap();
        let app_report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        let app_set = job.artifacts().unwrap().unwrap();
        let app_files: Vec<_> = app_set.files.iter().map(|f| f.output.clone()).collect();
        assert_eq!(cli_files, app_files, "the same files, names and digests");
        assert!(cli_files.len() >= 2, "article pack and image volume");
        for file in &app_set.files {
            assert_eq!(
                fs::read(cli_folder.join(&file.output.file)).unwrap(),
                fs::read(&file.path).unwrap(),
                "byte-identical {}",
                file.output.file
            );
        }
        assert_eq!(cli_report, app_report);
        // Both install, and read the same, through the apps' library.
        install_set(&dir.join("library"), &app_set);

        // The same bad input fails the same way: a dump member that is not
        // the one the definition pins (same name, other bytes).
        let (other, _) = dump(1383416968);
        let bad_dir = dir.join("bad");
        fs::create_dir(&bad_dir).unwrap();
        let bad_member = bad_dir.join(&member.relative_path);
        fs::write(&bad_member, &other).unwrap();
        let cli_error = build_pack(
            &definition,
            &bad_member,
            &dir.join("bad-tree"),
            &dir.join("bad.wpack"),
            &mut replay(),
            &MapSources::default(),
            &mut |_| {},
        )
        .unwrap_err()
        .to_string();
        let bad_job = crate::build_job::BuildJob::create(
            &dir.join("bad-jobs"),
            "bad-1",
            &definition,
            &bad_member,
        )
        .unwrap();
        let job_error = bad_job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap_err();
        assert_eq!(job_error, JobError::Build(cli_error.clone()));
        let record = bad_job.record().unwrap();
        assert_eq!(record.state, JobState::Failed);
        assert_eq!(record.error.as_deref(), Some(cli_error.as_str()));
        assert_eq!(bad_job.artifacts().unwrap(), None);
        assert!(!dir.join("bad.wpack").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_media_store_takes_only_standard_rendering_widths() {
        let dir = tempfile::tempdir().unwrap();
        let mut media = DumpMediaStore::create(&dir.path().join("images")).unwrap();
        assert_eq!(media.image_width(), 1280);
        media.set_image_width(500).unwrap();
        assert_eq!(media.image_width(), 500);
        assert!(media.set_image_width(640).is_err());
        assert_eq!(media.image_width(), 500);
    }

    /// REM-013.3: a finished job (real replayed build) in a scratch folder.
    fn finished_job(
        name: &str,
        series_input: bool,
    ) -> (
        PathBuf,
        crate::build_job::BuildJob,
        crate::pack_build::BuildReport,
    ) {
        use crate::build_job::{BuildJob, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = scratch(name);
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let create = if series_input {
            BuildJob::create_series_input
        } else {
            BuildJob::create
        };
        let job = create(
            &dir.join("jobs"),
            "geometry-k",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        let report = job
            .run(
                &mut replay(),
                &MapSources::default(),
                Takeover::IfStale,
                &mut |_| {},
            )
            .unwrap();
        (dir, job, report)
    }

    fn tree_bytes(dir: &Path) -> u64 {
        fs::read_dir(dir).map_or(0, |entries| {
            entries
                .map(|entry| {
                    let path = entry.unwrap().path();
                    let meta = fs::symlink_metadata(&path).unwrap();
                    if meta.is_dir() {
                        tree_bytes(&path)
                    } else {
                        meta.len()
                    }
                })
                .sum()
        })
    }

    #[test]
    fn cleaning_a_finished_job_frees_its_image_cache_and_keeps_its_packs() {
        use crate::build_job::ImageCleanupResult;
        let (dir, job, _) = finished_job("job-clean", false);
        let images = job.dir().join("images");
        let before = tree_bytes(&images);
        assert!(before > 0, "the build left a download cache");
        let packs = job.artifacts().unwrap().unwrap();
        let ImageCleanupResult::Cleaned(done) = job.clean_images().unwrap() else {
            panic!("cleaned");
        };
        assert_eq!(done.reclaimed_bytes, before, "measured bytes");
        assert!(done.files_removed > 0 && done.shared_entries_kept == 0);
        assert!(!images.exists() && !job.dir().join(".images.removing").exists());
        // The artifact set is untouched and the receipt is in the record.
        assert_eq!(job.artifacts().unwrap().as_ref(), Some(&packs));
        assert_eq!(job.record().unwrap().image_cleanup, Some(done));
        // Again: the receipt, nothing more.
        assert_eq!(
            job.clean_images().unwrap(),
            ImageCleanupResult::AlreadyClean(done)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    fn convert_inputs(
        dir: &Path,
        out: &str,
        packs: Vec<PathBuf>,
    ) -> Result<crate::convert_v2::ConvertReport, crate::convert_v2::ConvertError> {
        crate::convert_v2::convert(
            &[crate::convert_v2::SubjectInput {
                subject: "geometry".into(),
                packs,
            }],
            &dir.join(out),
            &crate::convert_v2::ConvertOptions::default(),
        )
    }

    #[test]
    fn converting_a_series_jobs_pack_frees_that_jobs_image_cache_and_keeps_its_pack() {
        use crate::build_job::{BuildJob, ImageCleanupResult};
        let (dir, job, _) = finished_job("convert-clean", true);
        let images = job.dir().join("images");
        let before = tree_bytes(&images);
        assert!(before > 0, "the build left a download cache");
        let built = job.series_input_pack().unwrap().unwrap();
        let built_bytes = fs::read(&built).unwrap();
        let report = convert_inputs(&dir, "series", vec![built.clone()]).unwrap();
        assert_eq!(report.job_image_cleanups.len(), 1);
        assert_eq!(report.job_image_cleanups[0].job, job.dir());
        assert_eq!(report.reclaimed_bytes(), before);
        assert!(!images.exists() && !job.dir().join(".images.removing").exists());
        // The job's pack stays and is still the verified input.
        assert_eq!(fs::read(&built).unwrap(), built_bytes);
        assert_eq!(job.series_input_pack().unwrap(), Some(built.clone()));
        let done = job.record().unwrap().image_cleanup.unwrap();
        assert_eq!(done.reclaimed_bytes, before);
        // A repeat conversion reports the receipt, not new bytes freed twice.
        let again = convert_inputs(&dir, "series", vec![built]).unwrap();
        assert!(matches!(
            again.job_image_cleanups[0].result,
            Ok(ImageCleanupResult::AlreadyClean(_))
        ));
        assert_eq!(
            BuildJob::open(job.dir())
                .unwrap()
                .record()
                .unwrap()
                .image_cleanup,
            Some(done)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn converting_cleans_only_jobs_that_may_be_cleaned() {
        let (dir, job, _) = finished_job("convert-skip", true);
        let built = job.series_input_pack().unwrap().unwrap();
        let before = tree_bytes(&job.dir().join("images"));
        // A bare pack that is not in a job is never attributed to one.
        let bare = dir.join("bare");
        fs::create_dir_all(&bare).unwrap();
        fs::copy(&built, bare.join("pack.wpack")).unwrap();
        fs::copy(&built, bare.join("other.wpack")).unwrap();
        let report = convert_inputs(&dir, "bare-out", vec![bare.join("pack.wpack")]).unwrap();
        assert!(report.job_image_cleanups.is_empty());
        assert_eq!(report.reclaimed_bytes(), 0);
        let report = convert_inputs(&dir, "other-out", vec![bare.join("other.wpack")]).unwrap();
        assert!(report.job_image_cleanups.is_empty());
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        // A job marked keep keeps its cache.
        job.keep_images(true).unwrap();
        let report = convert_inputs(&dir, "keep-out", vec![built.clone()]).unwrap();
        assert_eq!(report.reclaimed_bytes(), 0);
        assert_eq!(report.job_image_cleanups.len(), 1);
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        assert_eq!(job.record().unwrap().image_cleanup, None);
        // Turned off, nothing is attributed at all.
        job.keep_images(false).unwrap();
        let off = crate::convert_v2::convert(
            &[crate::convert_v2::SubjectInput {
                subject: "geometry".into(),
                packs: vec![built],
            }],
            &dir.join("off-out"),
            &crate::convert_v2::ConvertOptions {
                clean_job_images: false,
                ..crate::convert_v2::ConvertOptions::default()
            },
        )
        .unwrap();
        assert!(off.job_image_cleanups.is_empty());
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_conversion_cleans_no_job() {
        let (dir, job, _) = finished_job("convert-fail", true);
        let built = job.series_input_pack().unwrap().unwrap();
        let before = tree_bytes(&job.dir().join("images"));
        // The second input is missing: the conversion fails.
        let failed = convert_inputs(
            &dir,
            "fail-out",
            vec![built.clone(), dir.join("nope.wpack")],
        );
        assert!(failed.is_err());
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        assert_eq!(job.record().unwrap().image_cleanup, None);
        // A job whose pack is damaged is not Succeeded-and-verified: skipped.
        let original = fs::read(&built).unwrap();
        fs::write(&built, b"damaged").unwrap();
        assert!(convert_inputs(&dir, "damaged-out", vec![built.clone()]).is_err());
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        fs::write(&built, original).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_marked_to_keep_images_is_never_cleaned() {
        use crate::build_job::{BuildJob, ImageCleanupResult};
        let (dir, job, _) = finished_job("job-keep", false);
        job.keep_images(true).unwrap();
        assert!(job.record().unwrap().keep_images);
        let before = tree_bytes(&job.dir().join("images"));
        assert_eq!(job.clean_images().unwrap(), ImageCleanupResult::Kept);
        assert_eq!(job.clean_images_after_export(), None);
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        assert_eq!(job.record().unwrap().image_cleanup, None);
        // The mark survives and can be undone.
        assert!(
            BuildJob::open(job.dir())
                .unwrap()
                .record()
                .unwrap()
                .keep_images
        );
        job.keep_images(false).unwrap();
        assert!(matches!(
            job.clean_images().unwrap(),
            ImageCleanupResult::Cleaned(_)
        ));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cleaning_never_frees_bytes_something_else_still_links() {
        use crate::build_job::ImageCleanupResult;
        let (dir, job, _) = finished_job("job-shared", false);
        let images = job.dir().join("images");
        let own = tree_bytes(&images);
        // Another job (or the registry) holds a hard link to one cached
        // file, and a symlink points outside the cache.
        let first = fs::read_dir(&images)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_file() && p.extension().is_none())
            .expect("a cached image");
        let shared_len = fs::metadata(&first).unwrap().len();
        let elsewhere = dir.join("other-job-copy");
        fs::hard_link(&first, &elsewhere).unwrap();
        let outside = dir.join("outside.bin");
        fs::write(&outside, b"not ours").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, images.join("link")).unwrap();
        let ImageCleanupResult::Cleaned(done) = job.clean_images().unwrap() else {
            panic!("cleaned");
        };
        // Unix counts links, so the hard link and the symlink are kept
        // shared. Stable Rust has no link count on Windows: the cache's name
        // is removed all the same and the other copy stays (checked below),
        // but its bytes are reported as reclaimed.
        let (reclaimed, kept) = if cfg!(unix) {
            (own - shared_len, 2)
        } else {
            (own, 0)
        };
        assert_eq!(done.reclaimed_bytes, reclaimed);
        assert_eq!(done.shared_entries_kept, kept);
        assert_eq!(fs::metadata(&elsewhere).unwrap().len(), shared_len);
        assert_eq!(fs::read(&outside).unwrap(), b"not ours");
        assert!(!images.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_image_cache_is_left_alone() {
        use crate::build_job::ImageCleanupResult;
        let (dir, job, _) = finished_job("job-symlinked", false);
        let images = job.dir().join("images");
        let shared = dir.join("shared-cache");
        fs::rename(&images, &shared).unwrap();
        std::os::unix::fs::symlink(&shared, &images).unwrap();
        let bytes = tree_bytes(&shared);
        let ImageCleanupResult::Cleaned(done) = job.clean_images().unwrap() else {
            panic!("cleaned");
        };
        assert_eq!((done.reclaimed_bytes, done.shared_entries_kept), (0, 1));
        assert_eq!(tree_bytes(&shared), bytes, "the shared cache is intact");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_interrupted_cleanup_leaves_a_valid_job_and_finishes_when_repeated() {
        use crate::build_job::ImageCleanupResult;
        let (dir, job, _) = finished_job("job-crash", false);
        let images = job.dir().join("images");
        let own = tree_bytes(&images);
        let packs = job.artifacts().unwrap().unwrap();
        // The state a crash after the rename leaves: the cache half-removed
        // under its removal name, the receipt already recorded.
        let ImageCleanupResult::Cleaned(done) = job.clean_images().unwrap() else {
            panic!("cleaned");
        };
        fs::create_dir(job.dir().join(".images.removing")).unwrap();
        fs::write(job.dir().join(".images.removing/stray"), b"x").unwrap();
        assert_eq!(job.artifacts().unwrap().as_ref(), Some(&packs), "valid");
        assert_eq!(
            job.clean_images().unwrap(),
            ImageCleanupResult::AlreadyClean(done)
        );
        assert!(!job.dir().join(".images.removing").exists());
        assert_eq!(done.reclaimed_bytes, own);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cleaning_a_series_input_job_keeps_the_built_pack_for_conversion() {
        use crate::build_job::ImageCleanupResult;
        let (dir, job, _) = finished_job("job-series-clean", true);
        let built = job.series_input_pack().unwrap().unwrap();
        assert!(matches!(
            job.clean_images().unwrap(),
            ImageCleanupResult::Cleaned(done) if done.reclaimed_bytes > 0
        ));
        assert_eq!(job.series_input_pack().unwrap(), Some(built));
        assert!(!job.dir().join("images").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_whose_packs_no_longer_verify_keeps_its_cache() {
        let (dir, job, _) = finished_job("job-damaged", false);
        let set = job.artifacts().unwrap().unwrap();
        fs::write(&set.files[0].path, b"damaged").unwrap();
        let before = tree_bytes(&job.dir().join("images"));
        assert!(job.clean_images().is_err());
        assert_eq!(tree_bytes(&job.dir().join("images")), before);
        assert_eq!(job.record().unwrap().image_cleanup, None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unfinished_job_keeps_the_cache_a_retry_or_resume_needs() {
        use crate::build_job::{BuildJob, JobError, JobState, Takeover};
        use crate::pack_build::MapSources;
        let (bytes, member) = dump(1383416967);
        let dir = scratch("job-unfinished");
        let member_path = dir.join(&member.relative_path);
        fs::write(&member_path, &bytes).unwrap();
        let job = BuildJob::create(
            &dir.join("jobs"),
            "geometry-u",
            &geometry_definition(&member),
            &member_path,
        )
        .unwrap();
        // Queued: nothing to clean yet.
        let queued = job.clean_images();
        assert!(matches!(queued, Err(JobError::InvalidRequest(_))));
        let first = job.run(
            &mut replay(),
            &MapSources::default(),
            Takeover::IfStale,
            &mut |_| {},
        );
        assert!(first.is_ok());
        // Rewind the record to each unfinished state: the cache stays.
        let path = job.dir().join("job.json");
        for state in ["running", "failed", "cancelled", "queued"] {
            let mut record: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            record["state"] = state.into();
            fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
            let before = tree_bytes(&job.dir().join("images"));
            assert!(before > 0);
            assert!(
                matches!(job.clean_images(), Err(JobError::InvalidRequest(_))),
                "{state}"
            );
            assert_eq!(tree_bytes(&job.dir().join("images")), before, "{state}");
            assert_eq!(job.record().unwrap().image_cleanup, None);
        }
        // A job that succeeded before artifacts were converted can still be
        // rebuilt from its cache.
        let mut record: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        record["state"] = "succeeded".into();
        record["outputs"] = serde_json::json!([]);
        fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(job.clean_images().is_err());
        assert!(tree_bytes(&job.dir().join("images")) > 0);
        assert_eq!(job.record().unwrap().state, JobState::Succeeded);
        fs::remove_dir_all(&dir).unwrap();
    }
}
