//! Pack metadata for a catalog-format pack tree, which the dump builder
//! writes for `wiki-pack convert-v2` to read.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use wiki_pack_format::manifest::{
    Counts, IndexEntry, IndexRole, License, PackMetadata, SourceSnapshot,
};

use crate::catalog::{CatalogError, SnapshotCatalog};
use crate::pack_media::{parse_media_index, required_images, PackMediaError, MEDIA_INDEX_OBJECT};

pub const CATALOG_OBJECT: &str = "catalog.sqlite";
pub const SEARCH_OBJECT: &str = "search.sqlite";

pub const CATALOG_SCHEMA: u32 = 1;
pub const FTS5_SCHEMA: u32 = 1;

#[derive(Debug)]
pub enum SnapshotMetadataError {
    Io(io::Error),
    MissingCatalog,
    Catalog(CatalogError),
    Media(PackMediaError),
    /// An article the readers could not display.
    ArticleTooComplex(String),
}

impl From<io::Error> for SnapshotMetadataError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Count verified catalog records by kind, decoding one frame at a time,
/// refusing an article beyond the display limits or an image two articles
/// give different formats.
fn count_catalog_records(
    catalog_path: &Path,
    root: &Path,
) -> Result<Counts, SnapshotMetadataError> {
    let catalog =
        SnapshotCatalog::open_read_only(catalog_path).map_err(SnapshotMetadataError::Catalog)?;
    let mut counts = Counts::default();
    let mut required = BTreeMap::new();
    let mut conflict = None;
    let mut too_complex = None;
    catalog
        .visit_records(root, |record| {
            match record {
                wiki_model::PageRecord::Article(article) => {
                    counts.articles += 1;
                    if too_complex.is_none()
                        && !wiki_model::html_within_display_limits(&article.rendered_html)
                    {
                        too_complex = Some(article.title.clone());
                    }
                    match required_images([&*article]) {
                        Ok((images, _)) => {
                            for (digest, mime) in images {
                                if let Some(previous) =
                                    required.insert(digest.clone(), mime.clone())
                                {
                                    if previous != mime {
                                        conflict = Some(digest);
                                    }
                                }
                            }
                        }
                        Err(PackMediaError::MissingImage(digest)) => conflict = Some(digest),
                        Err(_) => {}
                    }
                }
                wiki_model::PageRecord::Redirect(_) => counts.redirects += 1,
            }
            Ok::<(), CatalogError>(())
        })
        .map_err(SnapshotMetadataError::Catalog)?;
    if let Some(title) = too_complex {
        return Err(SnapshotMetadataError::ArticleTooComplex(title));
    }
    if let Some(digest) = conflict {
        return Err(SnapshotMetadataError::Media(PackMediaError::MissingImage(
            digest,
        )));
    }
    Ok(counts)
}

/// Derive manifest v2 metadata for a snapshot-layout tree: the declared
/// indexes come from the files present (`catalog.sqlite` required,
/// `search.sqlite` optional) and the counts from a verified catalog scan.
/// Source, definition hash and text licence are the builder's claims and
/// are passed through. A tree with [`MEDIA_INDEX_OBJECT`] declares it as the
/// attribution object and counts its images (PACK-003).
pub fn snapshot_pack_metadata(
    tree: &Path,
    source: SourceSnapshot,
    definition_sha256: &str,
    text_spdx: &str,
) -> Result<PackMetadata, SnapshotMetadataError> {
    let catalog_path = tree.join(CATALOG_OBJECT);
    if !catalog_path.is_file() {
        return Err(SnapshotMetadataError::MissingCatalog);
    }
    let mut indexes = vec![IndexEntry {
        path: CATALOG_OBJECT.into(),
        role: IndexRole::Catalog,
        schema: CATALOG_SCHEMA,
    }];
    if tree.join(SEARCH_OBJECT).is_file() {
        indexes.push(IndexEntry {
            path: SEARCH_OBJECT.into(),
            role: IndexRole::Fts5,
            schema: FTS5_SCHEMA,
        });
    }
    let mut counts = count_catalog_records(&catalog_path, tree)?;
    let index = tree.join(MEDIA_INDEX_OBJECT);
    let attribution_object = if index.is_file() {
        let images = parse_media_index(&fs::read(&index)?).map_err(SnapshotMetadataError::Media)?;
        counts.media = images.len() as u64;
        Some(MEDIA_INDEX_OBJECT.to_owned())
    } else {
        None
    };
    Ok(PackMetadata {
        source,
        definition_sha256: definition_sha256.into(),
        license: License {
            text_spdx: text_spdx.into(),
            attribution_object,
        },
        indexes,
        counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record_codec::append_record_frame;
    use wiki_model::{Article, ArticleKey, PageRecord, Revision, ARTICLE_SCHEMA_VERSION};

    fn tree_with_html(dir: &Path, html: String) {
        fs::create_dir_all(dir).unwrap();
        let article = Article {
            schema_version: ARTICLE_SCHEMA_VERSION,
            key: ArticleKey {
                project: "enwiki".into(),
                page_id: 11,
            },
            revision: Revision {
                revision_id: 3020,
                timestamp: "2026-11-01T00:00:00Z".into(),
                content_sha256: "c".repeat(64),
            },
            title: "Mars".into(),
            display_title: "Mars".into(),
            language: "en".into(),
            namespace: 0,
            aliases: vec![],
            wikidata_id: None,
            lead: vec![],
            sections: vec![],
            references: vec![],
            links: vec![],
            media: vec![],
            rendered_html: html,
            is_disambiguation: false,
            omitted_media: Vec::new(),
        };
        let mut shard = Vec::new();
        append_record_frame(&mut shard, &PageRecord::Article(Box::new(article))).unwrap();
        fs::write(dir.join("articles.shard"), &shard).unwrap();
        SnapshotCatalog::open(&dir.join(CATALOG_OBJECT))
            .unwrap()
            .insert_verified(dir, "articles.shard", 0, shard.len() as u64)
            .unwrap();
    }

    fn metadata(tree: &Path) -> Result<PackMetadata, SnapshotMetadataError> {
        snapshot_pack_metadata(
            tree,
            PackMetadata::synthetic_fixture().source,
            &"0".repeat(64),
            "CC-BY-SA-4.0",
        )
    }

    #[test]
    fn an_article_beyond_the_display_limits_is_refused() {
        let dir = std::env::temp_dir().join(format!(
            "wiki-snapshot-metadata-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let nested = |depth: usize| format!("{}x{}", "<div>".repeat(depth), "</div>".repeat(depth));
        tree_with_html(&dir.join("within"), nested(wiki_model::MAX_DISPLAY_NESTING));
        assert_eq!(metadata(&dir.join("within")).unwrap().counts.articles, 1);
        tree_with_html(
            &dir.join("beyond"),
            nested(wiki_model::MAX_DISPLAY_NESTING + 1),
        );
        assert!(matches!(
            metadata(&dir.join("beyond")),
            Err(SnapshotMetadataError::ArticleTooComplex(title)) if title == "Mars"
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}
