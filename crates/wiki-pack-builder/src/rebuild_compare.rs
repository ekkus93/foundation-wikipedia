//! UPD-003: what changed between a pack and its rebuild from a newer dump.
//!
//! Both packs are verified and unpacked exactly as an installer would,
//! into a private scratch folder that is removed afterwards. Articles are
//! matched by page ID (a renamed page is the same article), and compared by
//! revision; images by the SHA-256 of their bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::Path;

use serde::Serialize;
use wiki_model::PageRecord;
use wiki_pack_format::stage::stage_container;
use wiki_store::pack_media::{MEDIA_DIR, MEDIA_INDEX_OBJECT};
use wiki_store::record_codec::{decode_record, MAX_COMPRESSED_RECORD_BYTES};

/// One article of a pack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackArticle {
    pub page_id: u64,
    pub title: String,
    pub revision_id: u64,
}

/// An article in both packs whose revision differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RevisedArticle {
    pub page_id: u64,
    pub title: String,
    pub old_revision_id: u64,
    pub new_revision_id: u64,
}

/// Which pack, from which dump.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackIdentity {
    pub pack_id: String,
    pub project: String,
    /// `YYYYMMDD` dump generation.
    pub snapshot: String,
    pub articles: usize,
    pub images: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackComparison {
    pub old: PackIdentity,
    pub new: PackIdentity,
    /// In the rebuild only (the selection now reaches them).
    pub added: Vec<PackArticle>,
    /// In the earlier pack only.
    pub removed: Vec<PackArticle>,
    pub revised: Vec<RevisedArticle>,
    /// In both, at the same revision.
    pub unchanged: usize,
    pub images_added: usize,
    pub images_removed: usize,
    pub images_kept: usize,
}

impl PackComparison {
    /// One line for people.
    pub fn summary(&self) -> String {
        format!(
            "{} → {}: {} articles revised, {} added, {} removed, {} unchanged; {} images added, {} removed, {} kept",
            self.old.snapshot,
            self.new.snapshot,
            self.revised.len(),
            self.added.len(),
            self.removed.len(),
            self.unchanged,
            self.images_added,
            self.images_removed,
            self.images_kept,
        )
    }
}

struct PackContents {
    identity: PackIdentity,
    articles: BTreeMap<u64, PackArticle>,
    images: BTreeSet<String>,
}

fn invalid(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

/// Every article record in a shard, read frame by frame.
fn read_shard(path: &Path, into: &mut BTreeMap<u64, PackArticle>) -> io::Result<()> {
    let mut input = BufReader::new(File::open(path)?);
    let limit = MAX_COMPRESSED_RECORD_BYTES + 32;
    loop {
        let mut prefix = [0u8; 8];
        match input.read_exact(&mut prefix) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        }
        let len = u64::from_le_bytes(prefix);
        if len > limit {
            return Err(invalid("an article record is too large"));
        }
        let mut frame = vec![0u8; len as usize];
        input.read_exact(&mut frame)?;
        let decoded = decode_record(&frame).map_err(|e| invalid(format!("{e:?}")))?;
        if let PageRecord::Article(article) = decoded.record {
            into.insert(
                article.key.page_id,
                PackArticle {
                    page_id: article.key.page_id,
                    title: article.title,
                    revision_id: article.revision.revision_id,
                },
            );
        }
    }
}

fn read_pack(pack: &Path, scratch: &Path, name: &str) -> io::Result<PackContents> {
    let (manifest, dir) = stage_container(&mut File::open(pack)?, scratch, name)
        .map_err(|e| invalid(format!("{} does not verify: {e:?}", pack.display())))?;
    let result = (|| {
        let mut articles = BTreeMap::new();
        let mut images = BTreeSet::new();
        for object in &manifest.objects {
            if object.path.ends_with(".shard") {
                read_shard(&dir.join(&object.path), &mut articles)?;
            } else if object.path.starts_with(&format!("{MEDIA_DIR}/"))
                && object.path != MEDIA_INDEX_OBJECT
            {
                images.insert(object.sha256.clone());
            }
        }
        Ok(PackContents {
            identity: PackIdentity {
                pack_id: manifest.pack_id.clone(),
                project: manifest.project.clone(),
                snapshot: manifest.snapshot.clone(),
                articles: articles.len(),
                images: images.len(),
            },
            articles,
            images,
        })
    })();
    let _ = fs::remove_dir_all(&dir);
    result
}

/// Compare `old` with its rebuild `new` (both `.wpack` files). `scratch`
/// must be a private folder the caller owns; the unpacked copies are
/// removed before this returns. The packs must be for the same project.
pub fn compare_packs(old: &Path, new: &Path, scratch: &Path) -> io::Result<PackComparison> {
    // Staging checks every ancestor of its folder, so it needs a real
    // absolute path (a relative workspace path is fine for callers).
    let scratch = &fs::canonicalize(scratch)?;
    let old = read_pack(old, scratch, "compare-old")?;
    let new = read_pack(new, scratch, "compare-new")?;
    if old.identity.project != new.identity.project {
        return Err(invalid("the packs are for different Wikipedias"));
    }
    Ok(diff(old, new))
}

fn diff(old: PackContents, new: PackContents) -> PackComparison {
    let mut added = Vec::new();
    let mut revised = Vec::new();
    let mut unchanged = 0;
    for (page_id, article) in &new.articles {
        match old.articles.get(page_id) {
            None => added.push(article.clone()),
            Some(earlier) if earlier.revision_id != article.revision_id => {
                revised.push(RevisedArticle {
                    page_id: *page_id,
                    title: article.title.clone(),
                    old_revision_id: earlier.revision_id,
                    new_revision_id: article.revision_id,
                })
            }
            Some(_) => unchanged += 1,
        }
    }
    let removed = old
        .articles
        .iter()
        .filter(|(page_id, _)| !new.articles.contains_key(page_id))
        .map(|(_, article)| article.clone())
        .collect();
    let images_kept = new.images.intersection(&old.images).count();
    PackComparison {
        images_added: new.images.len() - images_kept,
        images_removed: old.images.len() - images_kept,
        images_kept,
        old: old.identity,
        new: new.identity,
        added,
        removed,
        revised,
        unchanged,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(snapshot: &str, articles: &[(u64, &str, u64)], images: &[&str]) -> PackContents {
        PackContents {
            identity: PackIdentity {
                pack_id: format!("science-{snapshot}"),
                project: "simplewiki".into(),
                snapshot: snapshot.into(),
                articles: articles.len(),
                images: images.len(),
            },
            articles: articles
                .iter()
                .map(|(page_id, title, revision_id)| {
                    (
                        *page_id,
                        PackArticle {
                            page_id: *page_id,
                            title: (*title).into(),
                            revision_id: *revision_id,
                        },
                    )
                })
                .collect(),
            images: images.iter().map(|i| (*i).to_owned()).collect(),
        }
    }

    #[test]
    fn articles_are_matched_by_page_id_and_compared_by_revision() {
        let old = contents(
            "20261001",
            &[(1, "Argon", 10), (2, "Neon", 20), (3, "Radon", 30)],
            &["a", "b"],
        );
        // Neon revised and renamed, Radon gone, Xenon new.
        let new = contents(
            "20261101",
            &[
                (1, "Argon", 10),
                (2, "Neon (element)", 21),
                (4, "Xenon", 40),
            ],
            &["b", "c", "d"],
        );
        let comparison = diff(old, new);
        assert_eq!(comparison.unchanged, 1);
        assert_eq!(
            comparison.revised,
            [RevisedArticle {
                page_id: 2,
                title: "Neon (element)".into(),
                old_revision_id: 20,
                new_revision_id: 21,
            }]
        );
        assert_eq!(comparison.added[0].title, "Xenon");
        assert_eq!(comparison.removed[0].title, "Radon");
        assert_eq!(
            (
                comparison.images_added,
                comparison.images_removed,
                comparison.images_kept
            ),
            (2, 1, 1)
        );
        assert_eq!(
            comparison.summary(),
            "20261001 → 20261101: 1 articles revised, 1 added, 1 removed, 1 unchanged; 2 images added, 1 removed, 1 kept"
        );
    }
}
