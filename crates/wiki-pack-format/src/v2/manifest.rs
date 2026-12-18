//! The version-3 manifest of a `FWPACK02` pack (ADR 0012).
//!
//! A pack is either an **article pack** (an article shard and its record
//! table) or an **image volume** (images only). A pack's identity is the
//! SHA-256 of this transcript (its digest); `lineage` and `version` say
//! which series slot it fills and which pack supersedes which.

use std::collections::BTreeSet;

use crate::manifest::{
    append_field, lowercase_sha256, safe_id, unsafe_label_character, valid_spdx,
    valid_wiki_project, License, Origin, SourceSnapshot,
};

/// Manifest/identity-transcript version of `FWPACK02` packs.
pub const MANIFEST_VERSION: u32 = 3;
/// Domain-separation prefix of the version-3 identity transcript.
pub const TRANSCRIPT_PREFIX: &[u8] = b"foundation-wikipedia/manifest-identity/v3\0";
/// The object holding an article pack's shard.
pub const ARTICLE_SHARD: &str = "articles.shard";
/// The object holding an article pack's record table.
pub const RECORD_TABLE: &str = "records.bin";
/// An image volume's list of its images (SHA-256, media type, bytes), in
/// the v1 media-index format. Its path sorts before every image, so an
/// installer knows each image's type while its bytes stream past.
pub const IMAGE_INDEX: &str = "image-index.json";
/// Directory of an image volume's images, each named by its SHA-256.
pub const IMAGE_PREFIX: &str = "images/";
/// One image volume stays well under FAT32's 4 GiB file limit.
pub const MAX_VOLUME_BYTES: u64 = 1 << 30;
/// An article pack is a few thousand articles; a generous bound.
pub const MAX_ARTICLE_PACK_BYTES: u64 = 4 << 30;
/// Bound on images in one volume.
pub const MAX_VOLUME_IMAGES: usize = 200_000;
/// Bound on the volumes one article pack can name.
pub const MAX_IMAGE_VOLUMES: usize = 4096;
const MAX_LINEAGE_BYTES: usize = 256;

use super::image_volume_map::{IMAGE_VOLUME_MAP, MAX_MAP_BYTES};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PackKind {
    Articles,
    Images,
}

impl PackKind {
    pub const fn tag(self) -> u8 {
        match self {
            Self::Articles => 1,
            Self::Images => 2,
        }
    }

    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            1 => Some(Self::Articles),
            2 => Some(Self::Images),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Articles => "articles",
            Self::Images => "images",
        }
    }
}

/// Declared content counts, checked by installers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub articles: u64,
    pub titles: u64,
    pub images: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub pack_id: String,
    pub project: String,
    pub snapshot: String,
    pub origin: Origin,
    pub kind: PackKind,
    /// The series slot this pack fills, e.g. `enwiki/biology/07`.
    pub lineage: String,
    /// Increases with each new pack of the same lineage.
    pub version: u64,
    /// Article packs: the lineages of the image volumes their articles use.
    pub image_volumes: Vec<String>,
    pub source: SourceSnapshot,
    /// SHA-256 of the canonical topic definition the pack was built from.
    pub definition_sha256: String,
    pub license: License,
    pub counts: Counts,
    pub objects: Vec<Object>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    MissingMetadata,
    UnsafeMetadata,
    /// An object that does not belong in a pack of this kind, or a bad path.
    UnsafeObject,
    DuplicateObject,
    InvalidMetadata,
    ResourceBudget,
}

/// `lowercase/segments/like-this`: ASCII letters, digits, `-`, `_` and `.`
/// in non-empty `/`-separated segments.
pub fn valid_lineage(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_LINEAGE_BYTES
        && value.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}

fn image_digest(path: &str) -> Option<&str> {
    path.strip_prefix(IMAGE_PREFIX)
        .filter(|sha| lowercase_sha256(sha))
}

impl Manifest {
    /// The canonical identity transcript: deterministic for any object
    /// order. Its SHA-256 is the pack's digest and what signatures cover.
    pub fn identity_transcript(&self) -> Result<Vec<u8>, ManifestError> {
        self.validate()?;
        let mut out = TRANSCRIPT_PREFIX.to_vec();
        out.extend_from_slice(&MANIFEST_VERSION.to_be_bytes());
        append_field(&mut out, &self.pack_id);
        append_field(&mut out, &self.project);
        append_field(&mut out, &self.snapshot);
        match &self.origin {
            Origin::Official { publisher } => {
                out.push(1);
                append_field(&mut out, publisher);
            }
            Origin::Custom { definition_id } => {
                out.push(2);
                append_field(&mut out, definition_id);
            }
        }
        out.push(self.kind.tag());
        append_field(&mut out, &self.lineage);
        out.extend_from_slice(&self.version.to_be_bytes());
        out.extend_from_slice(&(self.image_volumes.len() as u64).to_be_bytes());
        for volume in &self.image_volumes {
            append_field(&mut out, volume);
        }
        out.push(self.source.kind.tag());
        append_field(&mut out, &self.source.snapshot_id);
        append_field(&mut out, &self.source.manifest_sha256);
        append_field(&mut out, &self.definition_sha256);
        append_field(&mut out, &self.license.text_spdx);
        match &self.license.attribution_object {
            None => out.push(0),
            Some(path) => {
                out.push(1);
                append_field(&mut out, path);
            }
        }
        out.extend_from_slice(&self.counts.articles.to_be_bytes());
        out.extend_from_slice(&self.counts.titles.to_be_bytes());
        out.extend_from_slice(&self.counts.images.to_be_bytes());
        out.extend_from_slice(&(self.objects.len() as u64).to_be_bytes());
        for object in self.canonical_objects() {
            append_field(&mut out, &object.path);
            append_field(&mut out, &object.sha256);
            out.extend_from_slice(&object.bytes.to_be_bytes());
        }
        Ok(out)
    }

    /// Objects in container order (by path).
    pub fn canonical_objects(&self) -> Vec<&Object> {
        let mut objects: Vec<_> = self.objects.iter().collect();
        objects.sort_by(|a, b| a.path.cmp(&b.path));
        objects
    }

    /// Bytes of all objects together.
    pub fn payload_bytes(&self) -> u64 {
        self.objects.iter().map(|o| o.bytes).sum()
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        for value in [&self.pack_id, &self.project, &self.snapshot, &self.lineage] {
            if value.trim().is_empty() {
                return Err(ManifestError::MissingMetadata);
            }
        }
        let origin = match &self.origin {
            Origin::Official { publisher } => publisher,
            Origin::Custom { definition_id } => definition_id,
        };
        if !safe_id(&self.pack_id)
            || !valid_wiki_project(&self.project)
            || !safe_id(&self.snapshot)
            || !safe_id(origin)
            || !valid_lineage(&self.lineage)
            || self.version == 0
        {
            return Err(ManifestError::UnsafeMetadata);
        }
        if !safe_id(&self.source.snapshot_id)
            || !lowercase_sha256(&self.source.manifest_sha256)
            || !lowercase_sha256(&self.definition_sha256)
            || !valid_spdx(&self.license.text_spdx)
        {
            return Err(ManifestError::InvalidMetadata);
        }
        self.validate_objects()
    }

    fn validate_objects(&self) -> Result<(), ManifestError> {
        let mut paths = BTreeSet::new();
        let mut total = 0_u64;
        for object in &self.objects {
            if object.bytes == 0
                || !lowercase_sha256(&object.sha256)
                || object
                    .path
                    .chars()
                    .any(|c| c.is_control() || unsafe_label_character(c))
            {
                return Err(ManifestError::UnsafeObject);
            }
            if !paths.insert(object.path.as_str()) {
                return Err(ManifestError::DuplicateObject);
            }
            total = total
                .checked_add(object.bytes)
                .ok_or(ManifestError::ResourceBudget)?;
        }
        let attribution = self.license.attribution_object.as_deref();
        // The image index is the volume's attribution object, as in v1.
        if attribution.is_some_and(|path| path != IMAGE_INDEX) {
            return Err(ManifestError::InvalidMetadata);
        }
        let has_index = paths.contains(IMAGE_INDEX);
        if has_index != attribution.is_some() {
            return Err(ManifestError::InvalidMetadata);
        }
        match self.kind {
            PackKind::Articles => {
                if total > MAX_ARTICLE_PACK_BYTES {
                    return Err(ManifestError::ResourceBudget);
                }
                // The shard and its record table, and optionally the map of
                // which volume holds each image (REM-014), only when the
                // pack names volumes; images themselves live in volumes.
                let has_map = paths.contains(IMAGE_VOLUME_MAP);
                if has_index
                    || self.objects.len() != 2 + usize::from(has_map)
                    || !paths.contains(ARTICLE_SHARD)
                    || !paths.contains(RECORD_TABLE)
                {
                    return Err(ManifestError::UnsafeObject);
                }
                if has_map
                    && (self.image_volumes.is_empty()
                        || self
                            .objects
                            .iter()
                            .any(|o| o.path == IMAGE_VOLUME_MAP && o.bytes > MAX_MAP_BYTES))
                {
                    return Err(ManifestError::InvalidMetadata);
                }
                if self.counts.images != 0 || self.counts.articles == 0 {
                    return Err(ManifestError::InvalidMetadata);
                }
                if self.image_volumes.len() > MAX_IMAGE_VOLUMES {
                    return Err(ManifestError::ResourceBudget);
                }
                let mut seen = BTreeSet::new();
                let mut previous: Option<&str> = None;
                for volume in &self.image_volumes {
                    // Sorted and unique, so the transcript is canonical.
                    if !valid_lineage(volume)
                        || !seen.insert(volume.as_str())
                        || previous.is_some_and(|p| p >= volume.as_str())
                    {
                        return Err(ManifestError::InvalidMetadata);
                    }
                    previous = Some(volume);
                }
            }
            PackKind::Images => {
                if total > MAX_VOLUME_BYTES {
                    return Err(ManifestError::ResourceBudget);
                }
                if !self.image_volumes.is_empty()
                    || self.counts.articles != 0
                    || self.counts.titles != 0
                {
                    return Err(ManifestError::InvalidMetadata);
                }
                let mut images = 0_u64;
                for object in &self.objects {
                    if object.path == IMAGE_INDEX {
                        continue;
                    }
                    // An image is named by its own content digest.
                    match image_digest(&object.path) {
                        Some(sha) if sha == object.sha256 => images += 1,
                        _ => return Err(ManifestError::UnsafeObject),
                    }
                }
                if images == 0 || images > MAX_VOLUME_IMAGES as u64 {
                    return Err(ManifestError::ResourceBudget);
                }
                if images != self.counts.images || !has_index {
                    return Err(ManifestError::InvalidMetadata);
                }
            }
        }
        Ok(())
    }
}
