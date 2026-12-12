//! Build `FWPACK02` article packs and image volumes (ADR 0012) from
//! articles and image bytes held in memory.
//!
//! Used by the in-app pack builder, the converter's title rules, test
//! fixtures and anything else that makes v2 packs. An article pack holds
//! its articles' frames in page-ID order and a record table with every
//! title that leads to one of them; an image volume holds images named by
//! their SHA-256 with the index the reader checks them against.

use std::collections::BTreeMap;
use std::io::{self, Write};

use sha2::{Digest, Sha256};
use wiki_model::{valid_navigation_title, wikipedia_title_key, Article, PageRecord};
use wiki_pack_format::manifest::{License, Origin, SourceSnapshot};
use wiki_pack_format::v2::container::{write_pack, ContainerError};
use wiki_pack_format::v2::manifest::{
    Counts, Manifest, Object, PackKind, ARTICLE_SHARD, IMAGE_INDEX, IMAGE_PREFIX, RECORD_TABLE,
};
use wiki_pack_format::v2::records::{Record, RecordTable, TitleEntry};
use wiki_pack_format::v2::signature::{sign, EmbeddedSignature};
use wiki_store::pack_media::{encode_media_index, PackImage};
use wiki_store::record_codec::append_record_frame;

/// What every pack names about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackLabel {
    pub pack_id: String,
    pub project: String,
    /// `YYYYMMDD` Wikimedia snapshot.
    pub snapshot: String,
    pub origin: Origin,
    pub lineage: String,
    pub version: u64,
    pub source: SourceSnapshot,
    pub definition_sha256: String,
    /// SPDX identifier of the article text licence.
    pub text_spdx: String,
}

#[derive(Debug)]
pub enum BuildError {
    /// Input the format cannot hold (an empty pack, a duplicate page, an
    /// invalid manifest).
    Invalid(String),
    Io(io::Error),
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(why) => write!(f, "{why}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BuildError {}

impl From<io::Error> for BuildError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<ContainerError> for BuildError {
    fn from(error: ContainerError) -> Self {
        match error {
            ContainerError::Io(error) => Self::Io(error),
            other => Self::Invalid(format!("{other:?}")),
        }
    }
}

/// A pack's manifest and object bytes, ready to write.
#[derive(Clone, Debug)]
pub struct BuiltPack {
    pub manifest: Manifest,
    /// Object path → bytes, in the manifest's object order.
    pub contents: Vec<(String, Vec<u8>)>,
}

impl BuiltPack {
    /// The pack's identity: the SHA-256 of its manifest transcript.
    pub fn digest(&self) -> String {
        let transcript = self
            .manifest
            .identity_transcript()
            .expect("a built manifest has a transcript");
        format!("{:x}", Sha256::digest(transcript))
    }

    /// Write the pack, signed with `secret` when given.
    pub fn write<W: Write>(
        &self,
        output: &mut W,
        secret: Option<&[u8; 32]>,
    ) -> Result<(), BuildError> {
        let signatures: Vec<EmbeddedSignature> = match secret {
            Some(secret) => vec![sign(&self.manifest, secret)
                .map_err(|error| BuildError::Invalid(format!("signing failed: {error:?}")))?],
            None => Vec::new(),
        };
        let by_path: BTreeMap<&str, &[u8]> = self
            .contents
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
            .collect();
        write_pack(output, &self.manifest, &signatures, |object, writer| {
            writer.write_all(by_path[object.path.as_str()])
        })?;
        Ok(())
    }

    /// The written pack as bytes.
    pub fn bytes(&self, secret: Option<&[u8; 32]>) -> Result<Vec<u8>, BuildError> {
        let mut bytes = Vec::new();
        self.write(&mut bytes, secret)?;
        Ok(bytes)
    }
}

fn manifest(label: &PackLabel, kind: PackKind) -> Manifest {
    Manifest {
        pack_id: label.pack_id.clone(),
        project: label.project.clone(),
        snapshot: label.snapshot.clone(),
        origin: label.origin.clone(),
        kind,
        lineage: label.lineage.clone(),
        version: label.version,
        image_volumes: Vec::new(),
        source: label.source.clone(),
        definition_sha256: label.definition_sha256.clone(),
        license: License {
            text_spdx: label.text_spdx.clone(),
            attribution_object: None,
        },
        counts: Counts::default(),
        objects: Vec::new(),
    }
}

fn object(path: &str, bytes: &[u8]) -> Object {
    Object {
        path: path.into(),
        sha256: format!("{:x}", Sha256::digest(bytes)),
        bytes: bytes.len() as u64,
    }
}

/// One article's names, for [`TitleTable`].
pub struct ArticleNames<'a> {
    pub page_id: u64,
    pub title: &'a str,
    pub aliases: &'a [String],
    pub redirects: &'a [String],
}

/// Which page each title leads to. An article's own title always leads to
/// it; otherwise an alias beats a redirect, and the lower page ID breaks a
/// tie. Titles that are not valid navigation titles are dropped.
#[derive(Default)]
pub struct TitleTable {
    /// Normalised title → (priority, page): own title 0, alias 1, redirect 2.
    titles: BTreeMap<String, (u8, u64)>,
    own: Vec<(String, u64)>,
    /// Titles left out: invalid, or leading to another page.
    pub dropped: u64,
}

impl TitleTable {
    pub fn add(&mut self, names: ArticleNames<'_>) {
        let all = std::iter::once((0_u8, names.title))
            .chain(names.aliases.iter().map(|alias| (1, alias.as_str())))
            .chain(names.redirects.iter().map(|name| (2, name.as_str())));
        for (priority, name) in all {
            if !valid_navigation_title(name) {
                self.dropped += 1;
                continue;
            }
            let key = wikipedia_title_key(name);
            if priority == 0 {
                self.own.push((key.clone(), names.page_id));
            }
            match self.titles.get(&key) {
                Some(&(held, page)) if (held, page) <= (priority, names.page_id) => {
                    if page != names.page_id {
                        self.dropped += 1;
                    }
                }
                Some(_) => {
                    self.dropped += 1;
                    self.titles.insert(key, (priority, names.page_id));
                }
                None => {
                    self.titles.insert(key, (priority, names.page_id));
                }
            }
        }
    }

    /// The sorted title entries.
    pub fn finish(mut self) -> Vec<TitleEntry> {
        for (key, page) in std::mem::take(&mut self.own) {
            self.titles.insert(key, (0, page));
        }
        self.titles
            .into_iter()
            .map(|(normalized, (_, page_id))| TitleEntry {
                normalized,
                page_id,
            })
            .collect()
    }
}

/// An article pack holding `articles` (each with the redirect titles that
/// lead to it), whose images are in the volume lineages `image_volumes`.
pub fn article_pack(
    label: &PackLabel,
    articles: Vec<(Article, Vec<String>)>,
    image_volumes: Vec<String>,
) -> Result<BuiltPack, BuildError> {
    if articles.is_empty() {
        return Err(BuildError::Invalid(
            "an article pack needs an article".into(),
        ));
    }
    let mut articles = articles;
    articles.sort_by_key(|(article, _)| article.key.page_id);
    let mut shard = Vec::new();
    let mut table = RecordTable::default();
    let mut titles = TitleTable::default();
    for (article, redirects) in &articles {
        if article.key.project != label.project {
            return Err(BuildError::Invalid(format!(
                "page {} is from {}, not {}",
                article.key.page_id, article.key.project, label.project
            )));
        }
        if table
            .records
            .last()
            .is_some_and(|last| last.page_id == article.key.page_id)
        {
            return Err(BuildError::Invalid(format!(
                "page {} is listed twice",
                article.key.page_id
            )));
        }
        let offset = shard.len();
        append_record_frame(&mut shard, &PageRecord::Article(Box::new(article.clone())))
            .map_err(|error| BuildError::Invalid(format!("{error:?}")))?;
        let frame = &shard[offset..];
        table.records.push(Record {
            page_id: article.key.page_id,
            title: article.title.clone(),
            revision_id: Some(article.revision.revision_id),
            wikidata_id: article.wikidata_id.clone(),
            frame_offset: offset as u64,
            frame_bytes: frame.len() as u64,
            frame_sha256: Sha256::digest(frame).into(),
        });
        titles.add(ArticleNames {
            page_id: article.key.page_id,
            title: &article.title,
            aliases: &article.aliases,
            redirects,
        });
    }
    table.titles = titles.finish();
    let records = table
        .encode(shard.len() as u64)
        .map_err(|error| BuildError::Invalid(error.to_string()))?;
    let mut manifest = manifest(label, PackKind::Articles);
    manifest.counts = Counts {
        articles: table.records.len() as u64,
        titles: table.titles.len() as u64,
        images: 0,
    };
    let mut image_volumes = image_volumes;
    image_volumes.sort();
    image_volumes.dedup();
    manifest.image_volumes = image_volumes;
    let contents = vec![
        (ARTICLE_SHARD.to_owned(), shard),
        (RECORD_TABLE.to_owned(), records),
    ];
    manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    manifest
        .validate()
        .map_err(|error| BuildError::Invalid(format!("{error:?}")))?;
    Ok(BuiltPack { manifest, contents })
}

/// An image volume holding `images` as (MIME type, bytes); a repeated
/// image is held once.
pub fn image_volume(
    label: &PackLabel,
    images: Vec<(String, Vec<u8>)>,
) -> Result<BuiltPack, BuildError> {
    let mut by_sha: BTreeMap<String, (String, Vec<u8>)> = BTreeMap::new();
    for (mime, bytes) in images {
        by_sha.insert(format!("{:x}", Sha256::digest(&bytes)), (mime, bytes));
    }
    if by_sha.is_empty() {
        return Err(BuildError::Invalid("an image volume needs an image".into()));
    }
    let listed: Vec<PackImage> = by_sha
        .iter()
        .map(|(sha256, (mime, bytes))| PackImage {
            sha256: sha256.clone(),
            mime: mime.clone(),
            bytes: bytes.len() as u64,
        })
        .collect();
    let index =
        encode_media_index(&listed).map_err(|error| BuildError::Invalid(format!("{error:?}")))?;
    let mut manifest = manifest(label, PackKind::Images);
    manifest.license.attribution_object = Some(IMAGE_INDEX.into());
    manifest.counts.images = by_sha.len() as u64;
    let mut contents = vec![(IMAGE_INDEX.to_owned(), index)];
    contents.extend(
        by_sha
            .into_iter()
            .map(|(sha, (_, bytes))| (format!("{IMAGE_PREFIX}{sha}"), bytes)),
    );
    manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    manifest
        .validate()
        .map_err(|error| BuildError::Invalid(format!("{error:?}")))?;
    Ok(BuiltPack { manifest, contents })
}

#[cfg(test)]
mod tests;
