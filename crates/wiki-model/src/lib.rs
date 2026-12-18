//! Versioned, platform-neutral Wikipedia article domain model.
//!
//! This implements the MOD-001 logical model contract: stable typed data,
//! validation, Serde roundtrips, and retained canonical render HTML. Upstream
//! adapters and physical record encodings are tracked separately.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

pub const ARTICLE_SCHEMA_VERSION: u32 = 1;
const MAX_SECTION_DEPTH: usize = 64;
const MAX_SECTIONS: usize = 10_000;
// A deep-but-valid tree must not bypass a per-article total block budget.
const MAX_BLOCKS: usize = 100_000;
// Bound nested collection fan-out even when the outer block count is small.
// Real lists run to 10,000 entries (the named minor planets pages, one per
// 10,000 numbers); the article-wide budget below bounds the total work.
const MAX_NESTED_ITEMS_PER_BLOCK: usize = 16_384;
const MAX_NESTED_ITEMS_PER_ARTICLE: usize = 100_000;
const MAX_TABLE_COLUMNS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ArticleKey {
    pub project: String,
    pub page_id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    pub revision_id: u64,
    pub timestamp: String,
    /// Hex-encoded SHA-256 of canonical content bytes.
    pub content_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Article {
    pub schema_version: u32,
    pub key: ArticleKey,
    pub revision: Revision,
    pub title: String,
    pub display_title: String,
    pub language: String,
    pub namespace: i32,
    pub aliases: Vec<String>,
    pub wikidata_id: Option<String>,
    pub lead: Vec<Block>,
    pub sections: Vec<Section>,
    pub references: Vec<Reference>,
    pub links: Vec<ArticleLink>,
    pub media: Vec<MediaAsset>,
    /// Sanitization is a renderer/security concern; never evaluate as script.
    pub rendered_html: String,
    pub is_disambiguation: bool,
    /// Visuals the pack builder deliberately left out, each under one of
    /// the accepted categories (REM-014.2). Empty, and not written, for
    /// articles with none and for records made before omissions were
    /// recorded; such a record hashes as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omitted_media: Vec<MediaOmission>,
}

/// Most omissions one article may record.
pub const MAX_OMITTED_MEDIA: usize = 10_000;

/// One visual left out of an article under an accepted category
/// (REM-014.2). It is not in [`Article::media`], so it has no bytes, no
/// digest and no volume: it is never a missing image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaOmission {
    /// The file title (`File:…`), or `map:<n>` for the article's n-th
    /// interactive map.
    pub file: String,
    pub category: OmissionCategory,
}

/// The closed list of accepted omissions (owner decisions, 2026-12-18).
/// Anything else missing is an error or an unavailable image, never an
/// omission; a record naming another category fails to decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OmissionCategory {
    /// The file states no licence, so it can be neither packed nor credited.
    NoLicence,
    /// The file did not match the size and SHA-1 the wiki states.
    Unverifiable,
    /// Too large to pack, even as Wikimedia's largest standard rendering.
    TooLarge,
    /// Wikimedia cannot render it and no original can be packed.
    NotConvertible,
    /// An interactive map the builder did not draw.
    MapNotDrawn,
}

impl OmissionCategory {
    /// Every category, in a stable order.
    pub const ALL: [Self; 5] = [
        Self::NoLicence,
        Self::Unverifiable,
        Self::TooLarge,
        Self::NotConvertible,
        Self::MapNotDrawn,
    ];

    /// A short label for summaries ("Left out of this pack: …").
    pub fn label(self) -> &'static str {
        match self {
            Self::NoLicence => "no licence stated",
            Self::Unverifiable => "file could not be verified",
            Self::TooLarge => "too large to pack",
            Self::NotConvertible => "could not be converted",
            Self::MapNotDrawn => "map not drawn",
        }
    }

    /// The stable code written in records, e.g. `no-licence`.
    pub fn code(self) -> &'static str {
        match self {
            Self::NoLicence => "no-licence",
            Self::Unverifiable => "unverifiable",
            Self::TooLarge => "too-large",
            Self::NotConvertible => "not-convertible",
            Self::MapNotDrawn => "map-not-drawn",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageRecord {
    Article(Box<Article>),
    Redirect(Redirect),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Redirect {
    pub from: ArticleKey,
    pub title: String,
    pub to: ArticleKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub ordinal: u32,
    pub heading: String,
    pub blocks: Vec<Block>,
    pub subsections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    pub ordinal: u32,
    pub content: BlockContent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockContent {
    Paragraph(String),
    List(Vec<String>),
    Table(Vec<Vec<String>>),
    Quote(String),
    Math { source: String, html: String },
    Media { media_index: usize },
    Infobox(Vec<(String, String)>),
    Footnote(Footnote),
    HtmlFallback(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Footnote {
    /// Upstream note anchor/name within this exact Wikipedia revision.
    pub source_id: String,
    /// Human-visible marker such as "1" or "a".
    pub label: String,
    /// Canonical note text; rendered HTML remains in Article::rendered_html.
    pub text: String,
    /// IDs from Article::references that this note cites, if any.
    pub reference_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub id: String,
    pub label: String,
    pub source_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleLink {
    pub label: String,
    pub target: ArticleKey,
    pub fragment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub source_url: String,
    pub mime_type: String,
    pub sha256: Option<String>,
    pub license: String,
    pub creator: String,
    pub attribution: String,
    /// Audio/video are online-on-demand; the offline asset is its preview.
    pub is_av_preview: bool,
    /// How the pack's bytes were made from the source file, when they are
    /// not the file itself or Wikimedia's rendering (PACK-003). Absent in
    /// records written before derivations existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation: Option<MediaDerivation>,
}

/// A pack's own re-encoding of a Wikimedia image (PACK-003, PACK-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaDerivation {
    /// The same pixels, re-encoded as lossless WebP.
    LosslessWebp,
    /// The first frame of an animation; the animation itself is online only.
    FirstFrameStill,
    /// The SVG rebuilt from its drawing elements only, with editor metadata
    /// removed; drawn the same.
    SanitizedSvg,
    /// An interactive map drawn by the pack builder as SVG from open map
    /// data and the article's own map data; `source_url` names the map's
    /// place, not a file.
    RenderedMap,
    /// A photo re-compressed as JPEG to save space (PACK-005, owner
    /// decision 2026-12-09): close to the original, but not identical.
    LossyJpeg,
    /// The PNG an SVG file only wrapped (one embedded image, nothing else
    /// drawn), taken out of it byte for byte: the same picture.
    EmbeddedPng,
}

impl MediaDerivation {
    /// The format a pack stores this derivation in.
    pub fn stored_mime(self) -> &'static str {
        match self {
            Self::LosslessWebp | Self::FirstFrameStill => "image/webp",
            Self::SanitizedSvg | Self::RenderedMap => "image/svg+xml",
            Self::LossyJpeg => "image/jpeg",
            Self::EmbeddedPng => "image/png",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelError {
    InvalidIdentity,
    InvalidRevision,
    UnsupportedSchema(u32),
    InvalidHash,
    MissingTitle,
    MissingRenderedHtml,
    InvalidSectionHeading,
    SectionDepthExceeded,
    SectionCountExceeded,
    BlockCountExceeded,
    NestedItemCountExceeded,
    InvalidBlockContent,
    InvalidReferenceLabel,
    InvalidReferenceUrl(String),
    InvalidLinkLabel,
    InvalidWikidataId,
    InvalidAlias,
    InvalidTitle,
    DuplicateOrdinal,
    InvalidMediaIndex(usize),
    InvalidMediaMetadata(usize),
    DuplicateReference(String),
    InvalidFootnote(String),
    InvalidRedirect,
    InvalidOmission(usize),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl Error for ModelError {}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Reject executable/opaque URL schemes and authority confusion before
/// exposing upstream attribution or reference URLs to a renderer. This is
/// syntactic validation only, not an outbound network allowlist.
fn valid_external_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    if value
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return false;
    }
    let port = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((address, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        if suffix.is_empty() {
            None
        } else {
            let Some(port) = suffix.strip_prefix(':') else {
                return false;
            };
            Some(port)
        }
    } else {
        let (hostname, port) = match authority.rsplit_once(':') {
            Some((hostname, port)) => (hostname, Some(port)),
            None => (authority, None),
        };
        // Reject authority confusion before passing URLs to a browser.
        // Unicode paths are fine; DNS names must use ASCII/IDNA form.
        if hostname.len() > 253
            || !hostname.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && label.as_bytes()[0].is_ascii_alphanumeric()
                    && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return false;
        }
        port
    };
    port.is_none_or(|port| {
        !port.is_empty()
            && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|number| number > 0)
    })
}

/// MIME is metadata, not byte sniffing or an HTML sanitization guarantee.
/// Require a normalized type/subtype token rather than a renderer-executable
/// or header-injection string with MIME parameters and control characters.
fn valid_media_mime(value: &str) -> bool {
    let Some((major, subtype)) = value.split_once('/') else {
        return false;
    };
    !major.is_empty()
        && !subtype.is_empty()
        && major
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && subtype
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'+' | b'_'))
}

impl ArticleKey {
    pub fn validate(&self) -> Result<(), ModelError> {
        let bytes = self.project.as_bytes();
        if self.page_id == 0
            || self.page_id > i64::MAX as u64
            || bytes.is_empty()
            || bytes.len() > 255
            || !bytes.first().is_some_and(u8::is_ascii_lowercase)
            || !bytes.last().is_some_and(u8::is_ascii_alphanumeric)
            || !bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
        {
            return Err(ModelError::InvalidIdentity);
        }
        Ok(())
    }

    /// Revision IDs and block ordinals are included to make citations
    /// unequivocally revision-scoped rather than transferable bookmarks.
    pub fn block_id(&self, revision_id: u64, section_path: &[u32], ordinal: u32) -> String {
        let mut id = format!("wkb:{}:{}:{}", self.project, self.page_id, revision_id);
        for section in section_path {
            id.push(':');
            id.push_str(&section.to_string());
        }
        id.push_str(&format!(":b{ordinal}"));
        id
    }

    /// Stable hard identity for one nested section in one exact revision.
    pub fn section_id(&self, revision_id: u64, section_path: &[u32]) -> String {
        let mut id = format!("wks:{}:{}:{}", self.project, self.page_id, revision_id);
        for section in section_path {
            id.push(':');
            id.push_str(&section.to_string());
        }
        id
    }

    /// Stable hard identity for one Wikipedia footnote in one exact revision.
    /// Footnotes remain distinct from external/reference records.
    pub fn footnote_id(&self, revision_id: u64, source_footnote_id: &str) -> String {
        let mut id = format!("wkf:{}:{}:{}:", self.project, self.page_id, revision_id);
        for byte in source_footnote_id.bytes() {
            use std::fmt::Write;
            write!(&mut id, "{byte:02x}").expect("writing into String cannot fail");
        }
        id
    }

    /// Stable hard citation for one Wikipedia reference in one exact revision.
    /// Hex encoding avoids collisions between Unicode labels and delimiters.
    /// This is not a relocatable bookmark or an external-source endorsement.
    pub fn reference_id(&self, revision_id: u64, source_ref_id: &str) -> String {
        let mut id = format!("wkr:{}:{}:{}:", self.project, self.page_id, revision_id);
        for byte in source_ref_id.bytes() {
            use std::fmt::Write;
            write!(&mut id, "{byte:02x}").expect("writing into String cannot fail");
        }
        id
    }
}

// Canonical navigation identities must be safe even when a caller constructs
// typed Article/Redirect records without using the upstream source decoder.
// Keep Persian/Indic ZWNJ/ZWJ: they are meaningful in legitimate titles.
const MAX_NAVIGATION_TITLE_BYTES: usize = 4096;

/// Shared canonical title-input boundary for immutable article identities and
/// offline catalog navigation. A malformed lookup must not be treated as a
/// valid missing title or silently normalized to a different identity.
pub fn valid_navigation_title(title: &str) -> bool {
    !title.is_empty()
        && title.len() <= MAX_NAVIGATION_TITLE_BYTES
        && title == title.trim()
        && !title.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '\u{061c}'
                        | '\u{200b}'
                        | '\u{200e}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'
                        | '\u{2066}'..='\u{206f}'
                        | '\u{feff}'
                )
        })
}

impl Redirect {
    /// Redirects must preserve distinct, valid page identities and a title.
    pub fn validate(&self) -> Result<(), ModelError> {
        self.from.validate()?;
        self.to.validate()?;
        // Cross-project navigation is an interwiki link, not a redirect record.
        if !valid_navigation_title(&self.title)
            || self.from == self.to
            || self.from.project != self.to.project
        {
            return Err(ModelError::InvalidRedirect);
        }
        Ok(())
    }
}

impl PageRecord {
    pub fn validate(&self) -> Result<(), ModelError> {
        match self {
            Self::Article(article) => article.validate(),
            Self::Redirect(redirect) => redirect.validate(),
        }
    }
}

/// Canonical first-letter title lookup key for Wikipedia snapshot navigation.
/// Only the initial Unicode scalar is uppercased (when it has a one-scalar
/// uppercase mapping); underscores become spaces and all other case remains.
/// This is not full locale-aware MediaWiki title normalization.
pub fn wikipedia_title_key(value: &str) -> String {
    let spaced = value.replace('_', " ");
    let mut chars = spaced.chars();
    let Some(first) = chars.next() else {
        return spaced;
    };
    let mut upper = first.to_uppercase();
    let Some(initial) = upper.next() else {
        return spaced;
    };
    if upper.next().is_some() {
        return spaced;
    }
    format!("{initial}{}", chars.as_str())
}

impl Article {
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.schema_version != ARTICLE_SCHEMA_VERSION {
            return Err(ModelError::UnsupportedSchema(self.schema_version));
        }
        self.key.validate()?;
        if self.revision.revision_id == 0
            || self.revision.revision_id > i64::MAX as u64
            || self.revision.timestamp.trim().is_empty()
        {
            return Err(ModelError::InvalidRevision);
        }
        if !valid_hash(&self.revision.content_sha256) {
            return Err(ModelError::InvalidHash);
        }
        if self.title.trim().is_empty()
            || self.display_title.trim().is_empty()
            || self.language.trim().is_empty()
        {
            return Err(ModelError::MissingTitle);
        }
        if !valid_navigation_title(&self.title) {
            return Err(ModelError::InvalidTitle);
        }
        if self.rendered_html.trim().is_empty() {
            return Err(ModelError::MissingRenderedHtml);
        }
        let mut aliases = HashSet::new();
        for alias in &self.aliases {
            if !valid_navigation_title(alias) || !aliases.insert(wikipedia_title_key(alias)) {
                return Err(ModelError::InvalidAlias);
            }
        }
        if let Some(id) = &self.wikidata_id {
            let digits = id.strip_prefix('Q').unwrap_or("");
            if id.len() > 64
                || digits.is_empty()
                || digits.starts_with('0')
                || !digits.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(ModelError::InvalidWikidataId);
            }
        }
        for link in &self.links {
            if link.label.trim().is_empty() {
                return Err(ModelError::InvalidLinkLabel);
            }
            link.target.validate()?;
        }
        let mut refs = HashSet::new();
        for reference in &self.references {
            if reference.label.trim().is_empty() {
                return Err(ModelError::InvalidReferenceLabel);
            }
            if reference.id.trim().is_empty() || !refs.insert(reference.id.as_str()) {
                return Err(ModelError::DuplicateReference(reference.id.clone()));
            }
            if let Some(url) = &reference.source_url {
                if !valid_external_url(url) {
                    return Err(ModelError::InvalidReferenceUrl(reference.id.clone()));
                }
            }
        }
        if self.omitted_media.len() > MAX_OMITTED_MEDIA {
            return Err(ModelError::InvalidOmission(MAX_OMITTED_MEDIA));
        }
        let mut omitted = HashSet::new();
        for (index, omission) in self.omitted_media.iter().enumerate() {
            let valid = match omission.file.strip_prefix("map:") {
                Some(n) => {
                    omission.category == OmissionCategory::MapNotDrawn
                        && !n.is_empty()
                        && n.bytes().all(|byte| byte.is_ascii_digit())
                        && n.parse::<u32>().is_ok()
                }
                None => {
                    omission.category != OmissionCategory::MapNotDrawn
                        && omission.file.starts_with("File:")
                        && valid_navigation_title(&omission.file)
                }
            };
            if !valid || !omitted.insert(omission.file.as_str()) {
                return Err(ModelError::InvalidOmission(index));
            }
        }
        for (index, media) in self.media.iter().enumerate() {
            if !valid_external_url(&media.source_url)
                || !valid_media_mime(&media.mime_type)
                || (media.is_av_preview && !media.mime_type.starts_with("image/"))
                || media.license.trim().is_empty()
                || media.creator.trim().is_empty()
                || media.attribution.trim().is_empty()
                || media.derivation.is_some_and(|derivation| {
                    media.mime_type != derivation.stored_mime() || media.sha256.is_none()
                })
            {
                return Err(ModelError::InvalidMediaMetadata(index));
            }
            if let Some(hash) = &media.sha256 {
                if !valid_hash(hash) {
                    return Err(ModelError::InvalidHash);
                }
            }
        }
        let mut footnote_ids = HashSet::new();
        let mut budget = ValidationBudget::default();
        check_blocks(
            &self.lead,
            self.media.len(),
            &refs,
            &mut footnote_ids,
            &mut budget,
        )?;
        check_sections(
            &self.sections,
            self.media.len(),
            &refs,
            &mut footnote_ids,
            0,
            &mut budget,
        )?;
        Ok(())
    }

    /// Return the retained sanitized, high-fidelity article HTML only after
    /// the complete canonical record has passed model validation.
    pub fn render_html(&self) -> Result<&str, ModelError> {
        self.validate()?;
        Ok(&self.rendered_html)
    }
}

#[derive(Default)]
struct ValidationBudget {
    sections: usize,
    blocks: usize,
    nested_items: usize,
}

/// The same article-wide budget is shared by all nested list entries, table
/// rows/cells, infobox fields, and footnote reference IDs. Fail before scanning
/// attacker-controlled child items when an individual collection is excessive.
fn count_nested_items(count: usize, total: &mut usize) -> Result<(), ModelError> {
    if count > MAX_NESTED_ITEMS_PER_BLOCK {
        return Err(ModelError::NestedItemCountExceeded);
    }
    *total = total
        .checked_add(count)
        .filter(|count| *count <= MAX_NESTED_ITEMS_PER_ARTICLE)
        .ok_or(ModelError::NestedItemCountExceeded)?;
    Ok(())
}

fn check_blocks<'a>(
    blocks: &'a [Block],
    media_len: usize,
    references: &HashSet<&str>,
    footnote_ids: &mut HashSet<&'a str>,
    budget: &mut ValidationBudget,
) -> Result<(), ModelError> {
    budget.blocks = budget
        .blocks
        .checked_add(blocks.len())
        .filter(|count| *count <= MAX_BLOCKS)
        .ok_or(ModelError::BlockCountExceeded)?;
    let mut ordinals = HashSet::new();
    for block in blocks {
        if !ordinals.insert(block.ordinal) {
            return Err(ModelError::DuplicateOrdinal);
        }
        match &block.content {
            BlockContent::Media { media_index } => {
                if *media_index >= media_len {
                    return Err(ModelError::InvalidMediaIndex(*media_index));
                }
            }
            BlockContent::Paragraph(text)
            | BlockContent::Quote(text)
            | BlockContent::HtmlFallback(text) => {
                if text.trim().is_empty() {
                    return Err(ModelError::InvalidBlockContent);
                }
            }
            BlockContent::List(items) => {
                count_nested_items(items.len(), &mut budget.nested_items)?;
                if items.is_empty() || items.iter().any(|item| item.trim().is_empty()) {
                    return Err(ModelError::InvalidBlockContent);
                }
            }
            BlockContent::Table(rows) => {
                count_nested_items(rows.len(), &mut budget.nested_items)?;
                if rows.is_empty() {
                    return Err(ModelError::InvalidBlockContent);
                }
                for row in rows {
                    if row.is_empty() {
                        return Err(ModelError::InvalidBlockContent);
                    }
                    if row.len() > MAX_TABLE_COLUMNS {
                        return Err(ModelError::NestedItemCountExceeded);
                    }
                    count_nested_items(row.len(), &mut budget.nested_items)?;
                }
            }
            BlockContent::Math { source, html } => {
                if source.trim().is_empty() && html.trim().is_empty() {
                    return Err(ModelError::InvalidBlockContent);
                }
            }
            BlockContent::Infobox(fields) => {
                count_nested_items(fields.len(), &mut budget.nested_items)?;
                if fields.is_empty() || fields.iter().any(|(name, _)| name.trim().is_empty()) {
                    return Err(ModelError::InvalidBlockContent);
                }
            }
            BlockContent::Footnote(footnote) => {
                if footnote.source_id.trim().is_empty()
                    || footnote.label.trim().is_empty()
                    || footnote.text.trim().is_empty()
                    || !footnote_ids.insert(footnote.source_id.as_str())
                {
                    return Err(ModelError::InvalidFootnote(footnote.source_id.clone()));
                }
                count_nested_items(footnote.reference_ids.len(), &mut budget.nested_items)?;
                let mut linked = HashSet::new();
                for reference_id in &footnote.reference_ids {
                    if reference_id.trim().is_empty()
                        || !linked.insert(reference_id.as_str())
                        || !references.contains(reference_id.as_str())
                    {
                        return Err(ModelError::InvalidFootnote(footnote.source_id.clone()));
                    }
                }
            }
        }
    }
    Ok(())
}

fn check_sections<'a>(
    sections: &'a [Section],
    media_len: usize,
    references: &HashSet<&str>,
    footnote_ids: &mut HashSet<&'a str>,
    depth: usize,
    budget: &mut ValidationBudget,
) -> Result<(), ModelError> {
    if !sections.is_empty() && depth >= MAX_SECTION_DEPTH {
        return Err(ModelError::SectionDepthExceeded);
    }
    let mut ordinals = HashSet::new();
    for section in sections {
        budget.sections = budget
            .sections
            .checked_add(1)
            .filter(|count| *count <= MAX_SECTIONS)
            .ok_or(ModelError::SectionCountExceeded)?;
        if section.heading.trim().is_empty() {
            return Err(ModelError::InvalidSectionHeading);
        }
        if !ordinals.insert(section.ordinal) {
            return Err(ModelError::DuplicateOrdinal);
        }
        check_blocks(&section.blocks, media_len, references, footnote_ids, budget)?;
        check_sections(
            &section.subsections,
            media_len,
            references,
            footnote_ids,
            depth + 1,
            budget,
        )?;
    }
    Ok(())
}

/// Largest article HTML the readers display; the same as the extractor's.
pub const MAX_DISPLAY_BYTES: usize = 8 * 1024 * 1024;
/// Deepest element nesting the readers display (the extractor's limit).
/// The readers' sanitiser's time grows with the square of the nesting depth: in a
/// release build 16,000 levels take 0.5 s; a real article is about 15 deep.
pub const MAX_DISPLAY_NESTING: usize = 512;
/// Most character references (`&amp;` and so on) the readers display.
/// Their cost also grows faster than linearly: 160,000 take 0.25 s in a
/// release build, and a real 70 KB article has about 300.
pub const MAX_DISPLAY_REFERENCES: usize = 262_144;

/// Elements that never contain others, so they do not deepen nesting.
const VOID_ELEMENTS: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Whether `html` is within the display limits, judged by a single linear
/// pass before any parsing (TRUST-003: a hostile pack must not hang the
/// reader). Nesting is counted from the tags as written: closing tags the
/// source leaves out only make the count higher, never lower.
pub fn html_within_display_limits(html: &str) -> bool {
    if html.len() > MAX_DISPLAY_BYTES || html.matches('&').count() > MAX_DISPLAY_REFERENCES {
        return false;
    }
    let bytes = html.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(offset) = html[at..].find('<') {
        let start = at + offset;
        if html[start..].starts_with("<!--") {
            match html[start + 4..].find("-->") {
                Some(end) => at = start + 4 + end + 3,
                None => break,
            }
            continue;
        }
        // The end of the tag, outside quoted attribute values.
        let mut quote = None;
        let mut end = None;
        for (i, &b) in bytes[start + 1..].iter().enumerate() {
            match (quote, b) {
                (Some(q), _) if b == q => quote = None,
                (None, b'"' | b'\'') => quote = Some(b),
                (None, b'>') => {
                    end = Some(start + 1 + i);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        let tag = &html[start + 1..end];
        if tag.starts_with('/') {
            depth = depth.saturating_sub(1);
        } else if tag.starts_with(|c: char| c.is_ascii_alphabetic()) && !tag.ends_with('/') {
            let name = tag
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !VOID_ELEMENTS.contains(&name.as_str()) {
                depth += 1;
                if depth > MAX_DISPLAY_NESTING {
                    return false;
                }
            }
        }
        at = end + 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article() -> Article {
        Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id: 42,
            },
            revision: Revision {
                revision_id: 7,
                timestamp: "2026-10-09T00:00:00Z".into(),
                content_sha256: "a".repeat(64),
            },
            title: "Gravity".into(),
            display_title: "Gravity".into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec!["Gravity (physics)".into()],
            wikidata_id: Some("Q1140".into()),
            lead: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph("Gravité 🌍".into()),
            }],
            sections: vec![Section {
                ordinal: 1,
                heading: "Physics".into(),
                blocks: vec![Block {
                    ordinal: 0,
                    content: BlockContent::Math {
                        source: "F = ma".into(),
                        html: "<math>F = ma</math>".into(),
                    },
                }],
                subsections: vec![],
            }],
            references: vec![Reference {
                id: "ref1".into(),
                label: "Source".into(),
                source_url: None,
            }],
            links: vec![],
            media: vec![],
            rendered_html: "<article>Gravité 🌍</article>".into(),
            is_disambiguation: false,
            omitted_media: Vec::new(),
        }
    }

    #[test]
    fn omissions_take_only_accepted_categories_files_and_maps() {
        use super::{MediaOmission, OmissionCategory};
        let left = |file: &str, category| MediaOmission {
            file: file.into(),
            category,
        };
        let mut record = article();
        record.omitted_media = vec![
            left("File:Starry Night.jpg", OmissionCategory::TooLarge),
            left("File:Unlicensed.png", OmissionCategory::NoLicence),
            left("map:0", OmissionCategory::MapNotDrawn),
        ];
        record.validate().unwrap();
        for bad in [
            vec![left("Starry Night.jpg", OmissionCategory::TooLarge)],
            vec![left("File:A.png", OmissionCategory::MapNotDrawn)],
            vec![left("map:0", OmissionCategory::TooLarge)],
            vec![left("map:x", OmissionCategory::MapNotDrawn)],
            vec![left("map:", OmissionCategory::MapNotDrawn)],
            vec![
                left("File:A.png", OmissionCategory::TooLarge),
                left("File:A.png", OmissionCategory::NoLicence),
            ],
        ] {
            record.omitted_media = bad.clone();
            assert!(
                matches!(record.validate(), Err(ModelError::InvalidOmission(_))),
                "{bad:?}"
            );
        }
        let codes: Vec<&str> = OmissionCategory::ALL.iter().map(|c| c.code()).collect();
        assert_eq!(
            codes,
            [
                "no-licence",
                "unverifiable",
                "too-large",
                "not-convertible",
                "map-not-drawn"
            ]
        );
        for category in OmissionCategory::ALL {
            assert_eq!(
                serde_json::to_value(category).unwrap(),
                serde_json::Value::from(category.code())
            );
        }
    }

    #[test]
    fn canonical_ids_fit_the_signed_sqlite_catalog_range() {
        let mut a = article();
        a.key.page_id = i64::MAX as u64;
        a.revision.revision_id = i64::MAX as u64;
        assert_eq!(a.validate(), Ok(()));
        a.key.page_id += 1;
        assert_eq!(a.validate(), Err(ModelError::InvalidIdentity));
        a = article();
        a.revision.revision_id = i64::MAX as u64 + 1;
        assert_eq!(a.validate(), Err(ModelError::InvalidRevision));
        a = article();
        a.links.push(ArticleLink {
            label: "Too large".into(),
            target: ArticleKey {
                project: "enwiki".into(),
                page_id: u64::MAX,
            },
            fragment: None,
        });
        assert_eq!(a.validate(), Err(ModelError::InvalidIdentity));
    }

    #[test]
    fn rejects_excessive_section_nesting() {
        let mut section = Section {
            ordinal: 1,
            heading: "Nested".into(),
            blocks: vec![],
            subsections: vec![],
        };
        for _ in 0..MAX_SECTION_DEPTH {
            section = Section {
                ordinal: 1,
                heading: "Nested".into(),
                blocks: vec![],
                subsections: vec![section],
            };
        }
        let mut a = article();
        a.sections = vec![section];
        assert_eq!(a.validate(), Err(ModelError::SectionDepthExceeded));
    }

    #[test]
    fn canonical_block_budget_is_global_across_lead_and_nested_sections() {
        let mut a = article();
        a.lead = (0..MAX_BLOCKS as u32)
            .map(|ordinal| Block {
                ordinal,
                content: BlockContent::Paragraph("text".into()),
            })
            .collect();
        a.sections[0].blocks.clear();
        // Exactly the budget is allowed, including nested sections.
        assert_eq!(a.validate(), Ok(()));
        a.sections[0].subsections.push(Section {
            ordinal: 1,
            heading: "Nested".into(),
            blocks: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph("one more".into()),
            }],
            subsections: vec![],
        });
        assert_eq!(a.validate(), Err(ModelError::BlockCountExceeded));
        // A single oversized list of blocks is rejected before scanning
        // duplicate ordinals, bounding validation work for hostile input.
        a.lead = vec![a.lead[0].clone(); MAX_BLOCKS + 1];
        assert_eq!(a.validate(), Err(ModelError::BlockCountExceeded));
    }

    #[test]
    fn nested_collections_enforce_per_block_bounds() {
        let mut a = article();
        a.lead[0].content = BlockContent::List(vec!["entry".into(); MAX_NESTED_ITEMS_PER_BLOCK]);
        assert_eq!(a.validate(), Ok(()));
        a.lead[0].content =
            BlockContent::List(vec!["entry".into(); MAX_NESTED_ITEMS_PER_BLOCK + 1]);
        assert_eq!(a.validate(), Err(ModelError::NestedItemCountExceeded));

        a.lead[0].content = BlockContent::Table(vec![vec!["x".into(); MAX_TABLE_COLUMNS]]);
        assert_eq!(a.validate(), Ok(()));
        a.lead[0].content = BlockContent::Table(vec![vec!["x".into(); MAX_TABLE_COLUMNS + 1]]);
        assert_eq!(a.validate(), Err(ModelError::NestedItemCountExceeded));

        a.lead[0].content = BlockContent::Infobox(vec![
            ("field".into(), "value".into());
            MAX_NESTED_ITEMS_PER_BLOCK + 1
        ]);
        assert_eq!(a.validate(), Err(ModelError::NestedItemCountExceeded));

        a.lead[0].content = BlockContent::Footnote(Footnote {
            source_id: "note".into(),
            label: "1".into(),
            text: "text".into(),
            reference_ids: vec!["ref1".into(); MAX_NESTED_ITEMS_PER_BLOCK + 1],
        });
        assert_eq!(a.validate(), Err(ModelError::NestedItemCountExceeded));
    }

    #[test]
    fn a_list_as_long_as_a_real_article_has_is_valid() {
        // "List of named minor planets: 10000–19999" is one list of 4,907
        // names; each such page covers 10,000 numbers, so up to 10,000.
        let mut a = article();
        a.lead[0].content = BlockContent::List(vec!["10001 Palermo".into(); 10_000]);
        assert_eq!(a.validate(), Ok(()));
    }

    #[test]
    fn nested_collections_share_one_article_wide_budget() {
        let mut a = article();
        a.sections.clear();
        let full = (MAX_NESTED_ITEMS_PER_ARTICLE / MAX_NESTED_ITEMS_PER_BLOCK) as u32;
        a.lead = (0..full)
            .map(|ordinal| Block {
                ordinal,
                content: BlockContent::List(vec!["item".into(); MAX_NESTED_ITEMS_PER_BLOCK]),
            })
            .collect();
        assert_eq!(a.validate(), Ok(()));
        a.lead.push(Block {
            ordinal: full,
            content: BlockContent::List(vec!["item".into(); MAX_NESTED_ITEMS_PER_BLOCK]),
        });
        assert_eq!(a.validate(), Err(ModelError::NestedItemCountExceeded));
    }

    #[test]
    fn accepts_unicode_and_sections() {
        assert!(article().validate().is_ok());
    }

    #[test]
    fn serde_roundtrip_preserves_unicode_and_every_block_variant() {
        let mut a = article();
        a.is_disambiguation = true;
        a.media.push(MediaAsset {
            source_url: "https://upload.wikimedia.org/example.svg".into(),
            mime_type: "image/svg+xml".into(),
            sha256: Some("b".repeat(64)),
            license: "CC BY-SA 4.0".into(),
            creator: "Émilie Example".into(),
            attribution: "Émilie Example — CC BY-SA 4.0".into(),
            is_av_preview: false,
            derivation: None,
        });
        a.lead = vec![
            Block {
                ordinal: 0,
                content: BlockContent::Paragraph("Gravité 🌍".into()),
            },
            Block {
                ordinal: 1,
                content: BlockContent::List(vec!["Énergie".into(), "质量".into()]),
            },
            Block {
                ordinal: 2,
                content: BlockContent::Table(vec![vec!["量".into(), "Value".into()]]),
            },
            Block {
                ordinal: 3,
                content: BlockContent::Quote("«Science»".into()),
            },
            Block {
                ordinal: 4,
                content: BlockContent::Math {
                    source: "E = mc²".into(),
                    html: "<math>E = mc²</math>".into(),
                },
            },
            Block {
                ordinal: 5,
                content: BlockContent::Media { media_index: 0 },
            },
            Block {
                ordinal: 6,
                content: BlockContent::Infobox(vec![("Nom".into(), "Gravité".into())]),
            },
            Block {
                ordinal: 7,
                content: BlockContent::HtmlFallback("<span>fallback é</span>".into()),
            },
            Block {
                ordinal: 8,
                content: BlockContent::Footnote(Footnote {
                    source_id: "cite-note-é".into(),
                    label: "1".into(),
                    text: "Note de référence — 质量".into(),
                    reference_ids: vec!["ref1".into()],
                }),
            },
        ];
        a.sections[0].subsections.push(Section {
            ordinal: 2,
            heading: "Théorie 理論".into(),
            blocks: vec![Block {
                ordinal: 0,
                content: BlockContent::Paragraph("Nested Unicode ✓".into()),
            }],
            subsections: vec![],
        });
        a.references[0].source_url = Some("https://example.org/référence".into());
        a.links.push(ArticleLink {
            label: "Relativité".into(),
            target: ArticleKey {
                project: "frwiki".into(),
                page_id: 123,
            },
            fragment: Some("Théorie".into()),
        });
        assert_eq!(a.validate(), Ok(()));

        let encoded = serde_json::to_vec(&a).unwrap();
        let decoded: Article = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded, a);
        assert_eq!(decoded.validate(), Ok(()));
        assert_eq!(decoded.render_html(), Ok("<article>Gravité 🌍</article>"));
        let json = String::from_utf8(encoded).unwrap();
        assert!(json.contains("Gravité"));
        assert!(json.contains("质量"));
        assert!(json.contains("🌍"));

        let redirect = PageRecord::Redirect(Redirect {
            from: ArticleKey {
                project: "enwiki".into(),
                page_id: 10,
            },
            title: "Old title".into(),
            to: ArticleKey {
                project: "enwiki".into(),
                page_id: 11,
            },
        });
        let redirect_json = serde_json::to_vec(&redirect).unwrap();
        let decoded_redirect: PageRecord = serde_json::from_slice(&redirect_json).unwrap();
        assert_eq!(decoded_redirect, redirect);
        assert_eq!(decoded_redirect.validate(), Ok(()));
    }

    #[test]
    fn block_ids_change_with_revision() {
        let key = article().key;
        let a = key.block_id(7, &[2, 3], 0);
        assert_ne!(a, key.block_id(8, &[2, 3], 0));
        assert_ne!(a, key.block_id(7, &[2, 4], 0));
        assert_eq!(a, "wkb:enwiki:42:7:2:3:b0");
    }

    #[test]
    fn reference_ids_are_revision_scoped_and_unambiguous() {
        let key = article().key;
        let original = key.reference_id(7, "cite:é");
        assert!(original.starts_with("wkr:enwiki:42:7:"));
        assert_ne!(original, key.reference_id(8, "cite:é"));
        assert_ne!(original, key.reference_id(7, "cite-é"));
        assert_ne!(original, key.reference_id(7, "cite:É"));
        assert_ne!(original, key.block_id(7, &[], 0));
        assert_eq!(original, key.reference_id(7, "cite:é"));
    }

    #[test]
    fn duplicate_ordinals_are_invalid() {
        let mut a = article();
        a.lead.push(a.lead[0].clone());
        assert_eq!(a.validate(), Err(ModelError::DuplicateOrdinal));
    }

    #[test]
    fn invalid_revision_and_media_refs_are_rejected() {
        let mut a = article();
        a.revision.content_sha256 = "not a sha".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidHash));
        a.revision.content_sha256 = "a".repeat(64);
        a.lead[0].content = BlockContent::Media { media_index: 9 };
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaIndex(9)));
    }

    #[test]
    fn media_requires_source_license_and_attribution() {
        let mut a = article();
        a.media.push(MediaAsset {
            source_url: "https://upload.wikimedia.org/wikipedia/commons/example.svg".into(),
            mime_type: "image/svg+xml".into(),
            sha256: Some("b".repeat(64)),
            license: "CC BY-SA 4.0".into(),
            creator: "Example contributor".into(),
            attribution: "Example contributor, CC BY-SA 4.0".into(),
            is_av_preview: false,
            derivation: None,
        });
        a.lead[0].content = BlockContent::Media { media_index: 0 };
        assert_eq!(a.validate(), Ok(()));
        a.media[0].license = " ".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
        a.media[0].license = "CC BY-SA 4.0".into();
        a.media[0].source_url.clear();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
        a.media[0].source_url = "https://upload.wikimedia.org/example.svg".into();
        a.media[0].attribution.clear();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
        a.media[0].attribution = "Example contributor, CC BY-SA 4.0".into();
        a.media[0].creator.clear();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
    }

    #[test]
    fn media_mime_must_be_safe_metadata_and_preview_must_be_an_image() {
        let mut a = article();
        a.media.push(MediaAsset {
            source_url: "https://upload.wikimedia.org/example.webp".into(),
            mime_type: "image/webp".into(),
            sha256: Some("b".repeat(64)),
            license: "CC BY-SA".into(),
            creator: "Contributor".into(),
            attribution: "Contributor under CC BY-SA".into(),
            is_av_preview: true,
            derivation: None,
        });
        assert_eq!(a.validate(), Ok(()));
        for mime in [
            "",
            "image",
            "image/;foo",
            "image/png; charset=utf-8",
            "image/evil\\r\\n",
            "image/png path",
            " /png",
        ] {
            a.media[0].mime_type = mime.into();
            assert_eq!(
                a.validate(),
                Err(ModelError::InvalidMediaMetadata(0)),
                "malformed MIME accepted: {mime:?}"
            );
        }
        a.media[0].mime_type = "video/webm".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
        a.media[0].is_av_preview = false;
        assert_eq!(a.validate(), Ok(()));
    }

    #[test]
    fn rejects_blank_reference_labels_and_nested_headings() {
        let mut a = article();
        a.references[0].label = "  ".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidReferenceLabel));
        a.references[0].label = "Source".into();
        a.sections[0].heading = "\t".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidSectionHeading));
        a.sections[0].heading = "Physics".into();
        a.sections[0].subsections.push(Section {
            ordinal: 2,
            heading: "  ".into(),
            blocks: vec![],
            subsections: vec![],
        });
        assert_eq!(a.validate(), Err(ModelError::InvalidSectionHeading));
    }

    #[test]
    fn aliases_preserve_unicode_and_reject_blanks_and_collisions() {
        let mut a = article();
        a.aliases = vec!["Gravité".into(), "GRAVITÉ".into(), "引力".into()];
        assert_eq!(a.validate(), Ok(()));
        a.aliases.push("gravité".into());
        assert_eq!(a.validate(), Err(ModelError::InvalidAlias));
        a.aliases = vec!["Gravité".into(), " GRAVITÉ ".into()];
        assert_eq!(a.validate(), Err(ModelError::InvalidAlias));
        a.aliases = vec!["  ".into()];
        assert_eq!(a.validate(), Err(ModelError::InvalidAlias));
    }

    #[test]
    fn rejects_blank_revision_display_title_and_render_html() {
        let mut a = article();
        a.revision.timestamp = " ".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidRevision));
        a.revision.timestamp = "2026-10-09T00:00:00Z".into();
        a.display_title.clear();
        assert_eq!(a.validate(), Err(ModelError::MissingTitle));
        a.display_title = "Gravity".into();
        a.rendered_html = " \t".into();
        assert_eq!(a.validate(), Err(ModelError::MissingRenderedHtml));
        assert_eq!(a.render_html(), Err(ModelError::MissingRenderedHtml));
    }

    #[test]
    fn rejects_structurally_empty_article_blocks() {
        let invalid = [
            BlockContent::Paragraph(" ".into()),
            BlockContent::Quote("".into()),
            BlockContent::HtmlFallback("\t".into()),
            BlockContent::List(vec![]),
            BlockContent::List(vec!["valid".into(), " ".into()]),
            BlockContent::Table(vec![]),
            BlockContent::Table(vec![vec![]]),
            BlockContent::Math {
                source: " ".into(),
                html: "".into(),
            },
            BlockContent::Infobox(vec![]),
            BlockContent::Infobox(vec![(" ".into(), "value".into())]),
        ];
        for content in invalid {
            let mut a = article();
            a.lead[0].content = content;
            assert_eq!(a.validate(), Err(ModelError::InvalidBlockContent));
        }
    }

    #[test]
    fn accepts_sparse_but_structurally_present_complex_blocks() {
        let valid = [
            BlockContent::List(vec!["Einstein — Énergie".into()]),
            BlockContent::Table(vec![vec!["".into(), "Value".into()]]),
            BlockContent::Math {
                source: "E = mc²".into(),
                html: String::new(),
            },
            BlockContent::Infobox(vec![("Name".into(), "".into())]),
        ];
        for content in valid {
            let mut a = article();
            a.sections[0].blocks[0].content = content;
            assert_eq!(a.validate(), Ok(()));
        }
    }

    #[test]
    fn footnotes_are_distinct_validated_reference_links() {
        let mut a = article();
        a.lead.push(Block {
            ordinal: 8,
            content: BlockContent::Footnote(Footnote {
                source_id: "cite-note-é".into(),
                label: "1".into(),
                text: "Source explanation".into(),
                reference_ids: vec!["ref1".into()],
            }),
        });
        assert_eq!(a.validate(), Ok(()));

        if let BlockContent::Footnote(footnote) = &mut a.lead[1].content {
            footnote.reference_ids[0] = "missing".into();
        }
        assert_eq!(
            a.validate(),
            Err(ModelError::InvalidFootnote("cite-note-é".into()))
        );

        if let BlockContent::Footnote(footnote) = &mut a.lead[1].content {
            footnote.reference_ids = vec!["ref1".into()];
        }
        a.sections[0].blocks.push(Block {
            ordinal: 9,
            content: BlockContent::Footnote(Footnote {
                source_id: "cite-note-é".into(),
                label: "2".into(),
                text: "Duplicate upstream anchor".into(),
                reference_ids: vec![],
            }),
        });
        assert_eq!(
            a.validate(),
            Err(ModelError::InvalidFootnote("cite-note-é".into()))
        );
    }

    #[test]
    fn article_links_require_readable_labels() {
        let mut a = article();
        a.links.push(ArticleLink {
            label: " ".into(),
            target: ArticleKey {
                project: "enwiki".into(),
                page_id: 7,
            },
            fragment: None,
        });
        assert_eq!(a.validate(), Err(ModelError::InvalidLinkLabel));
        a.links[0].label = "Related page".into();
        assert_eq!(a.validate(), Ok(()));
    }

    #[test]
    fn whitespace_reference_ids_are_invalid() {
        let mut a = article();
        a.references[0].id = "  ".into();
        assert_eq!(
            a.validate(),
            Err(ModelError::DuplicateReference("  ".into()))
        );
    }

    #[test]
    fn source_and_reference_urls_reject_executable_or_ambiguous_origins() {
        let mut a = article();
        a.references[0].source_url = Some("https://example.org/source".into());
        assert_eq!(a.validate(), Ok(()));
        for url in [
            "javascript:alert(1)",
            "data:text/html,unsafe",
            "file:///etc/passwd",
            "https://user@example.org/path",
            "https://example.org\\\\evil.test/",
            "https://example.org/white space",
            "https://",
            "https://:443/article",
            "https://example.org:bad/article",
            "https://example.org:65536/article",
            "https://example.org:0/article",
            "https://bad..example.org/page",
            "https://-bad.example.org/page",
            "https://example.org%40bad.test/page",
            "https://[::1]suffix/page",
        ] {
            a.references[0].source_url = Some(url.into());
            assert_eq!(
                a.validate(),
                Err(ModelError::InvalidReferenceUrl("ref1".into())),
                "unsafe reference URL: {url}"
            );
        }
        a.references[0].source_url = Some("https://en.wikipedia.org:443/wiki/Gravit%C3%A9".into());
        assert_eq!(a.validate(), Ok(()));
        a.references[0].source_url = Some("https://[2001:db8::1]:443/article".into());
        assert_eq!(a.validate(), Ok(()));
        a.references[0].source_url = None;
        a.media.push(MediaAsset {
            source_url: "https://upload.wikimedia.org/example.svg".into(),
            mime_type: "image/svg+xml".into(),
            sha256: Some("b".repeat(64)),
            license: "CC BY-SA 4.0".into(),
            creator: "Contributor".into(),
            attribution: "Contributor, CC BY-SA 4.0".into(),
            is_av_preview: false,
            derivation: None,
        });
        assert_eq!(a.validate(), Ok(()));
        a.media[0].source_url = "javascript:alert(1)".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidMediaMetadata(0)));
    }

    #[test]
    fn invalid_wikidata_ids_are_rejected() {
        let mut a = article();
        for id in ["", "Q", "Q0", "Q01", "q42", "Q-1", "Q42x"] {
            a.wikidata_id = Some(id.into());
            assert_eq!(a.validate(), Err(ModelError::InvalidWikidataId));
        }
        // Verified catalog Q-ID lookups are bounded at 64 bytes. The
        // canonical record must not accept an unqueryable longer identity.
        a.wikidata_id = Some(format!("Q{}", "1".repeat(64)));
        assert_eq!(a.validate(), Err(ModelError::InvalidWikidataId));
        a.wikidata_id = Some(format!("Q{}", "1".repeat(63)));
        assert_eq!(a.validate(), Ok(()));
        a.wikidata_id = Some("Q42".into());
        assert_eq!(a.validate(), Ok(()));
    }

    #[test]
    fn typed_article_navigation_titles_reject_spoofing_and_oversize() {
        let mut a = article();
        for title in [
            " Bad",
            "Bad ",
            "Bad\\nName",
            "Bad\\u{200e}Name",
            "Bad\\u{202e}Name",
            "Bad\\u{206a}Name",
            "Bad\\u{feff}Name",
        ] {
            a.title = title
                .replace("\\n", "\n")
                .replace("\\u{200e}", "\u{200e}")
                .replace("\\u{202e}", "\u{202e}")
                .replace("\\u{206a}", "\u{206a}")
                .replace("\\u{feff}", "\u{feff}");
            assert_eq!(a.validate(), Err(ModelError::InvalidTitle));
            a.title = "Earth".into();
            a.aliases = vec![title
                .replace("\\n", "\n")
                .replace("\\u{200e}", "\u{200e}")
                .replace("\\u{202e}", "\u{202e}")
                .replace("\\u{206a}", "\u{206a}")
                .replace("\\u{feff}", "\u{feff}")];
            assert_eq!(a.validate(), Err(ModelError::InvalidAlias));
            a.aliases.clear();
        }
        a.title = "x".repeat(MAX_NAVIGATION_TITLE_BYTES + 1);
        assert_eq!(a.validate(), Err(ModelError::InvalidTitle));
        a.title = "زمین".into();
        a.aliases = vec!["می\\u{200c}روم".replace("\\u{200c}", "\u{200c}")];
        assert_eq!(a.validate(), Ok(()));
    }

    #[test]
    fn article_identity_must_be_unambiguous() {
        let mut a = article();
        a.key.project = "en:wiki".into();
        assert_eq!(a.validate(), Err(ModelError::InvalidIdentity));
        a.key.project = "enwiki".into();
        a.key.page_id = 0;
        assert_eq!(a.validate(), Err(ModelError::InvalidIdentity));
    }
}

#[cfg(test)]
mod record_contract_tests {
    use super::*;

    fn key(page_id: u64) -> ArticleKey {
        ArticleKey {
            project: "enwiki".into(),
            page_id,
        }
    }

    #[test]
    fn article_key_project_matches_canonical_source_and_pack_identity() {
        let mut candidate = key(10);
        for project in [
            "ENWIKI", "en-wiki", "en wiki", "_enwiki", "enwiki_", "éwiki",
        ] {
            candidate.project = project.into();
            assert_eq!(candidate.validate(), Err(ModelError::InvalidIdentity));
        }
        candidate.project = "a".repeat(256);
        assert_eq!(candidate.validate(), Err(ModelError::InvalidIdentity));
        candidate.project = "zh_min_nanwiki".into();
        assert_eq!(candidate.validate(), Ok(()));
    }

    #[test]
    fn redirect_record_rejects_self_redirect_and_missing_title() {
        let mut redirect = Redirect {
            from: key(10),
            title: "Old title".into(),
            to: key(11),
        };
        assert_eq!(PageRecord::Redirect(redirect.clone()).validate(), Ok(()));
        redirect.to = key(10);
        assert_eq!(redirect.validate(), Err(ModelError::InvalidRedirect));
        redirect.to = key(11);
        redirect.title = " ".into();
        assert_eq!(redirect.validate(), Err(ModelError::InvalidRedirect));
    }

    #[test]
    fn redirect_title_uses_the_same_navigation_identity_boundary() {
        let mut redirect = Redirect {
            from: key(10),
            title: "Valid".into(),
            to: key(11),
        };
        for title in [" A", "A\\u{061c}B", "A\\u{200b}B", "A\\u{2029}B"] {
            redirect.title = title
                .replace("\\u{061c}", "\u{061c}")
                .replace("\\u{200b}", "\u{200b}")
                .replace("\\u{2029}", "\u{2029}");
            assert_eq!(redirect.validate(), Err(ModelError::InvalidRedirect));
        }
        redirect.title = "x".repeat(MAX_NAVIGATION_TITLE_BYTES + 1);
        assert_eq!(redirect.validate(), Err(ModelError::InvalidRedirect));
        redirect.title = "فارسی".into();
        assert_eq!(redirect.validate(), Ok(()));
    }

    #[test]
    fn redirect_record_rejects_cross_project_targets() {
        let redirect = Redirect {
            from: key(10),
            title: "Old title".into(),
            to: ArticleKey {
                project: "frwiki".into(),
                page_id: 11,
            },
        };
        assert_eq!(redirect.validate(), Err(ModelError::InvalidRedirect));
    }

    #[test]
    fn redirect_record_rejects_invalid_target_identity() {
        let redirect = Redirect {
            from: key(10),
            title: "Old title".into(),
            to: key(0),
        };
        assert_eq!(redirect.validate(), Err(ModelError::InvalidIdentity));
    }
}
