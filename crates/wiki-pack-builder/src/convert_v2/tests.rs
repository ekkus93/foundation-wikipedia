use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wiki_model::{
    Article, ArticleKey, Block, BlockContent, MediaAsset, PageRecord, Redirect, Revision,
    ARTICLE_SCHEMA_VERSION,
};
use wiki_pack_format::container::write_container;
use wiki_pack_format::manifest::{
    Counts, License, Manifest, Object, Origin, PackMetadata, SourceKind, SourceSnapshot,
    FORMAT_VERSION,
};
use wiki_pack_format::signature::TrustedKey;
use wiki_pack_format::v2::manifest::PackKind;
use wiki_store::library::{Library, LibraryError};
use wiki_store::pack_media::{encode_media_index, PackImage, MEDIA_INDEX_OBJECT};
use wiki_store::record_codec::append_record_frame;
use wiki_store::search_index::TermMatch;

use super::{
    add_image_volume_map, add_redirect_titles, bucket_of, convert, ConvertOptions, OutputNames,
    Registry, SubjectInput, REGISTRY_FILE,
};

use crate::dump_redirect_names::RedirectTables;

/// The table layouts a test dump is written with.
mod dump_tables {
    pub use crate::dump_categories::{PAGE, REDIRECT};
    pub use crate::dump_sql::SqlTable;
}

const SECRET: [u8; 32] = [7; 32];
/// The key test-publisher rotates to in the REM-007.4 capstone (REM-004's
/// library tests use the same throwaway rotation key).
const ROTATED: [u8; 32] = [31; 32];

fn keyring() -> Vec<TrustedKey> {
    vec![TrustedKey {
        publisher: "test-publisher",
        public_key: wiki_pack_format::signature::public_key(&SECRET),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }]
}

/// The keyring after test-publisher rotates keys: the first key retires
/// before the second generation's snapshot, the new key is valid from it.
/// Both stay pinned, so packs signed by either remain trusted (REM-007.4).
fn rotated_keyring() -> Vec<TrustedKey> {
    vec![
        TrustedKey {
            valid_until: Some("20261130"),
            ..keyring()[0].clone()
        },
        TrustedKey {
            publisher: "test-publisher",
            public_key: wiki_pack_format::signature::public_key(&ROTATED),
            valid_from: "20261201",
            valid_until: None,
            revoked: false,
        },
    ]
}

static NEXT_TEMP_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // The counter keeps two tests of one process apart when their clock
    // readings are equal, as they can be where the clock is coarse.
    let dir = std::env::temp_dir().join(format!(
        "wiki-convert-{name}-{}-{stamp}-{}",
        std::process::id(),
        NEXT_TEMP_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn png(seed: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10".to_vec();
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, seed]);
    bytes
}

fn article(page_id: u64, title: &str, text: &str, images: &[&[u8]]) -> Article {
    article_rev(page_id, title, text, 1000 + page_id, images)
}

/// Like [`article`], with an explicit revision id so a test can present the
/// same page at two revisions across two source generations (REM-007.2).
fn article_rev(
    page_id: u64,
    title: &str,
    text: &str,
    revision_id: u64,
    images: &[&[u8]],
) -> Article {
    Article {
        schema_version: ARTICLE_SCHEMA_VERSION,
        key: ArticleKey {
            project: "enwiki".into(),
            page_id,
        },
        revision: Revision {
            revision_id,
            timestamp: "2026-10-10T00:00:00Z".into(),
            content_sha256: "a".repeat(64),
        },
        title: title.into(),
        display_title: title.into(),
        language: "en".into(),
        namespace: 0,
        aliases: vec![],
        wikidata_id: None,
        lead: vec![Block {
            ordinal: 0,
            content: BlockContent::Paragraph(text.into()),
        }],
        sections: vec![],
        references: vec![],
        links: vec![],
        media: images
            .iter()
            .map(|bytes| MediaAsset {
                source_url: "https://upload.wikimedia.org/x.png".into(),
                mime_type: "image/png".into(),
                sha256: Some(sha(bytes)),
                license: "CC0".into(),
                creator: "Someone".into(),
                attribution: "Someone, CC0".into(),
                is_av_preview: false,
                derivation: None,
            })
            .collect(),
        rendered_html: format!("<p>{text}</p>"),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

fn redirect(page_id: u64, title: &str, to: u64) -> PageRecord {
    PageRecord::Redirect(Redirect {
        from: ArticleKey {
            project: "enwiki".into(),
            page_id,
        },
        title: title.into(),
        to: ArticleKey {
            project: "enwiki".into(),
            page_id: to,
        },
    })
}

/// A v1 pack holding `records` and the images they use, at the 2026-11-01
/// generation.
fn v1_pack(dir: &Path, name: &str, records: Vec<PageRecord>, images: &[Vec<u8>]) -> PathBuf {
    v1_pack_at(dir, name, "20261101", records, images)
}

/// Like [`v1_pack`], at an explicit snapshot date: the converted packs carry
/// it, and a key's validity window is checked against it, so two generations
/// can fall on different sides of a key rotation (REM-007.4).
fn v1_pack_at(
    dir: &Path,
    name: &str,
    snapshot: &str,
    records: Vec<PageRecord>,
    images: &[Vec<u8>],
) -> PathBuf {
    let mut shard = Vec::new();
    for record in &records {
        append_record_frame(&mut shard, record).unwrap();
    }
    let mut contents: Vec<(String, Vec<u8>)> = vec![("articles.shard".into(), shard)];
    for image in images {
        contents.push((format!("media/{}", sha(image)), image.clone()));
    }
    let mut metadata = PackMetadata::synthetic_fixture();
    metadata.source = SourceSnapshot {
        kind: SourceKind::PublicDump,
        snapshot_id: format!("enwiki-{snapshot}"),
        manifest_sha256: "c".repeat(64),
    };
    if !images.is_empty() {
        let index = encode_media_index(
            &images
                .iter()
                .map(|image| PackImage {
                    sha256: sha(image),
                    mime: "image/png".into(),
                    bytes: image.len() as u64,
                })
                .collect::<Vec<_>>(),
        )
        .unwrap();
        contents.push((MEDIA_INDEX_OBJECT.into(), index));
        metadata.license = License {
            text_spdx: "CC-BY-SA-4.0".into(),
            attribution_object: Some(MEDIA_INDEX_OBJECT.into()),
        };
        metadata.counts = Counts {
            articles: 0,
            redirects: 0,
            media: images.len() as u64,
        };
    }
    let manifest = Manifest {
        version: FORMAT_VERSION,
        pack_id: name.into(),
        project: "enwiki".into(),
        snapshot: snapshot.into(),
        origin: Origin::Custom {
            definition_id: name.into(),
        },
        metadata,
        objects: contents
            .iter()
            .map(|(path, bytes)| Object {
                path: path.clone(),
                sha256: sha(bytes),
                bytes: bytes.len() as u64,
            })
            .collect(),
    };
    let path = dir.join(format!("{name}.wpack"));
    let mut out = Vec::new();
    write_container(&mut out, &manifest, |object, writer| {
        writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
    })
    .unwrap();
    std::fs::write(&path, out).unwrap();
    path
}

struct Fixture {
    inputs: PathBuf,
    shared: Vec<u8>,
    maths_only: Vec<u8>,
    biology_only: Vec<u8>,
    subjects: Vec<SubjectInput>,
}

fn fixture() -> Fixture {
    let inputs = temp_dir("inputs");
    let shared = png(1);
    let maths_only = png(2);
    let biology_only = png(3);
    let maths_a = v1_pack(
        &inputs,
        "maths-01",
        vec![
            PageRecord::Article(Box::new(article(
                1,
                "Algebra",
                "Algebra uses symbols.",
                &[&shared],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Geometry",
                "Geometry studies shape.",
                &[&maths_only],
            ))),
            redirect(90, "Algebraic", 1),
            // A redirect to a page no maths pack has.
            redirect(91, "Calculus", 77),
        ],
        &[shared.clone(), maths_only.clone()],
    );
    let maths_b = v1_pack(
        &inputs,
        "maths-02",
        vec![
            PageRecord::Article(Box::new(article(
                3,
                "Topology",
                "Topology studies spaces.",
                &[],
            ))),
            // The same page as in maths-01: kept once.
            PageRecord::Article(Box::new(article(
                2,
                "Geometry",
                "Geometry studies shape.",
                &[&maths_only],
            ))),
        ],
        &[maths_only.clone()],
    );
    let biology = v1_pack(
        &inputs,
        "biology-01",
        vec![
            PageRecord::Article(Box::new(article(
                10,
                "Cell",
                "The cell is the unit of life.",
                &[&shared, &biology_only],
            ))),
            PageRecord::Article(Box::new(article(
                11,
                "Enzyme",
                "Enzymes speed reactions.",
                &[],
            ))),
        ],
        &[shared.clone(), biology_only.clone()],
    );
    Fixture {
        inputs,
        subjects: vec![
            SubjectInput {
                subject: "maths".into(),
                packs: vec![maths_a, maths_b],
            },
            SubjectInput {
                subject: "biology".into(),
                packs: vec![biology],
            },
        ],
        shared,
        maths_only,
        biology_only,
    }
}

fn options(per_pack: usize) -> ConvertOptions {
    ConvertOptions {
        articles_per_pack: per_pack,
        ..ConvertOptions::default()
    }
}

#[test]
fn converted_packs_install_and_read_back_with_each_image_shipped_once() {
    let fixture = fixture();
    let out = temp_dir("out");
    let report = convert(&fixture.subjects, &out, &options(2)).unwrap();
    assert_eq!(report.duplicate_pages, 1);
    assert_eq!(report.redirects_dropped, 1);
    // biology's shared image is already in a maths volume.
    assert_eq!(report.images_reused, 1);
    assert_eq!(report.images_missing, 0);
    let volumes: Vec<_> = report
        .packs
        .iter()
        .filter(|p| p.kind == PackKind::Images)
        .collect();
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes.iter().map(|v| v.images).sum::<u64>(), 3);

    let library_root = temp_dir("library");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in &report.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    for (page, title) in [
        (1, "Algebra"),
        (2, "Geometry"),
        (3, "Topology"),
        (10, "Cell"),
        (11, "Enzyme"),
    ] {
        assert_eq!(
            library.article("enwiki", page).unwrap().unwrap().title,
            title
        );
    }
    assert_eq!(
        library
            .lookup_title("enwiki", "Algebraic")
            .unwrap()
            .map(|k| k.page_id),
        Some(1)
    );
    assert_eq!(library.lookup_title("enwiki", "Calculus").unwrap(), None);
    for image in [&fixture.shared, &fixture.maths_only, &fixture.biology_only] {
        assert_eq!(library.image(&sha(image)).unwrap().unwrap().1, *image);
    }
    let hits = library.search("unit life", 10, TermMatch::All).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0.title, "Cell");

    // The biology article pack names the maths volume for its shared image.
    let biology_pack = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|p| {
            p.lineage.starts_with("enwiki/biology/")
                && p.articles > 0
                && p.kind == PackKind::Articles
        })
        .unwrap();
    assert!(biology_pack
        .image_volumes
        .iter()
        .any(|v| v.starts_with("enwiki/images/maths/")));
    assert!(biology_pack
        .image_volumes
        .iter()
        .any(|v| v.starts_with("enwiki/images/biology/")));
}

#[test]
fn conversion_is_deterministic_and_pages_keep_their_pack() {
    let fixture = fixture();
    let first = temp_dir("first");
    let second = temp_dir("second");
    let a = convert(&fixture.subjects, &first, &options(2)).unwrap();
    let b = convert(&fixture.subjects, &second, &options(2)).unwrap();
    assert_eq!(a.packs.len(), b.packs.len());
    for (x, y) in a.packs.iter().zip(&b.packs) {
        assert_eq!(x.digest, y.digest);
        assert_eq!(
            std::fs::read(&x.path).unwrap(),
            std::fs::read(&y.path).unwrap()
        );
    }
    let registry = Registry::load(&first).unwrap();
    assert_eq!(registry.buckets["maths"], 2);
    assert_eq!(registry.buckets["biology"], 1);
    assert_eq!(registry.images.len(), 3);
    // A page's pack depends only on its ID and the bucket count.
    assert_eq!(bucket_of(42, 7), bucket_of(42, 7));
    let spread: std::collections::BTreeSet<u32> = (1..200).map(|page| bucket_of(page, 4)).collect();
    assert_eq!(spread.len(), 4);
}

#[test]
fn a_later_build_reuses_published_images_and_bucket_counts() {
    let fixture = fixture();
    let out = temp_dir("later");
    let first = convert(&fixture.subjects[..1], &out, &options(2)).unwrap();
    // Biology alone, later: its shared image is not shipped again.
    let report = convert(&fixture.subjects[1..], &out, &options(2)).unwrap();
    assert_eq!(report.images_reused, 1);
    let volume = report
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Images)
        .unwrap();
    assert_eq!(volume.images, 1);
    // Converting maths again into the same directory resumes it (REM-007.3)
    // instead of being refused: what the first run published is verified
    // byte-for-byte and kept, never overwritten. A pack that differs from
    // what the conversion would publish is still refused rather than mixed
    // in (see an_existing_pack_that_differs_is_refused).
    let maths_volume = first
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Images)
        .unwrap();
    let maths_volume_bytes = std::fs::read(&maths_volume.path).unwrap();
    let resumed = convert(&fixture.subjects[..1], &out, &options(2)).unwrap();
    assert_eq!(
        resumed.images_reused, 2,
        "maths images are already published, so none ship again"
    );
    assert_eq!(
        std::fs::read(&maths_volume.path).unwrap(),
        maths_volume_bytes,
        "the published volume is kept byte-for-byte"
    );
}

#[test]
fn signed_conversions_install_as_official_packs() {
    let fixture = fixture();
    let out = temp_dir("signed");
    let report = convert(
        &fixture.subjects[1..],
        &out,
        &ConvertOptions {
            signer: Some(("test-publisher".into(), SECRET)),
            ..options(5)
        },
    )
    .unwrap();
    let library_root = temp_dir("signed-library");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in &report.packs {
        let installed = library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
        assert_eq!(installed.publisher.as_deref(), Some("test-publisher"));
    }
}

#[test]
fn a_damaged_input_pack_is_refused() {
    let fixture = fixture();
    let path = &fixture.subjects[1].packs[0];
    let mut bytes = std::fs::read(path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(path, bytes).unwrap();
    let out = temp_dir("damaged");
    assert!(convert(&fixture.subjects[1..], &out, &options(5)).is_err());
    let _ = fixture.inputs;
}

/// REM-007.2: a changed second generation of one subject publishes one
/// version above the first, an unchanged retry reuses the version and the
/// bytes, and the installer accepts the changed generation as an update to
/// the same family instead of stranding it. This inverts the reproduction
/// recorded in `docs/REM_007_1_GENERATION_IDENTITY_2026-12-17.md`, where
/// both generations were version 1 and the official update was refused.
#[test]
fn a_changed_generation_versions_above_the_published_one_and_installs_as_an_update() {
    let inputs = temp_dir("gen-inputs");
    let shared = png(1);
    // Generation 1: page 1 at revision 1001, page 2 unchanged throughout.
    let gen1 = v1_pack(
        &inputs,
        "gen1",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Repro topic alpha",
                "Alpha first-revision text.",
                1001,
                &[&shared],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Repro topic beta",
                "Beta text, unchanged across generations.",
                &[&shared],
            ))),
        ],
        &[shared.clone()],
    );
    // Generation 2: the same subject with page 1 changed (revision and text).
    let gen2 = v1_pack(
        &inputs,
        "gen2",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Repro topic alpha",
                "Alpha second-revision text, changed.",
                2001,
                &[&shared],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Repro topic beta",
                "Beta text, unchanged across generations.",
                &[&shared],
            ))),
        ],
        &[shared.clone()],
    );
    let subject = || SubjectInput {
        subject: "gensynth".into(),
        packs: Vec::new(),
    };
    // One registry directory survives all three conversions, so each sees
    // what the earlier ones published even though each output dir is fresh.
    let registry_dir = temp_dir("gen-registry");
    let official = || ConvertOptions {
        signer: Some(("test-publisher".into(), SECRET)),
        registry_dir: Some(registry_dir.clone()),
        ..options(5)
    };

    // Generation 1 publishes at version 1.
    let out1 = temp_dir("gen-out1");
    let mut gen1_subject = subject();
    gen1_subject.packs.push(gen1.clone());
    let report1 = convert(&[gen1_subject], &out1, &official()).unwrap();
    assert!(!report1.packs.is_empty());
    for pack in &report1.packs {
        assert_eq!(pack.version, 1, "{} first publishes at 1", pack.pack_id);
    }
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(registry.versions["gensynth"], 1);
    let article_digest_gen1 = report1
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap()
        .digest
        .clone();

    // An unchanged retry reuses version 1 and the exact same bytes.
    let out1_retry = temp_dir("gen-out1-retry");
    let mut retry_subject = subject();
    retry_subject.packs.push(gen1.clone());
    let report1_retry = convert(&[retry_subject], &out1_retry, &official()).unwrap();
    for pack in &report1_retry.packs {
        assert_eq!(pack.version, 1, "unchanged retry keeps version 1");
    }
    let retry_article = report1_retry
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(
        retry_article.digest, article_digest_gen1,
        "unchanged retry reproduces the same digest"
    );
    assert_eq!(
        std::fs::read(&retry_article.path).unwrap(),
        std::fs::read(out1.join(retry_article.path.file_name().unwrap())).unwrap(),
        "unchanged retry is byte-identical"
    );
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(
        registry.versions["gensynth"], 1,
        "retry consumes no version"
    );

    // Generation 2 (changed content) publishes one version above.
    let out2 = temp_dir("gen-out2");
    let mut gen2_subject = subject();
    gen2_subject.packs.push(gen2);
    let report2 = convert(&[gen2_subject], &out2, &official()).unwrap();
    for pack in &report2.packs {
        assert_eq!(
            pack.version, 2,
            "{} changed content versions to 2",
            pack.pack_id
        );
    }
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(registry.versions["gensynth"], 2);
    // Family identity is stable: the article pack keeps generation 1's
    // pack id and lineage. Generation 2 ships no new image volume (its
    // images are already published), so it is not required to re-list one.
    let gen1_article = report1
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    let gen2_article = report2
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(
        (gen1_article.pack_id.as_str(), gen1_article.lineage.as_str()),
        (gen2_article.pack_id.as_str(), gen2_article.lineage.as_str()),
        "a changed generation keeps the family identity"
    );

    // The installer accepts the changed official generation as an update:
    // it supersedes version 1 rather than being refused as Superseded.
    let library_root = temp_dir("gen-library");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in &report1.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let updated: Vec<_> = report2
        .packs
        .iter()
        .filter(|p| {
            library
                .install(std::fs::File::open(&p.path).unwrap(), u64::MAX, |_| true)
                .is_ok()
        })
        .collect();
    assert!(
        !updated.is_empty(),
        "the changed official generation installs as an update"
    );
    // The library now serves the changed revision, and the old one is gone.
    let alpha = library.article("enwiki", 1).unwrap().unwrap();
    assert_eq!(
        alpha.revision.revision_id, 2001,
        "the changed generation is what the library serves"
    );
    let families: BTreeSet<(String, u64)> = library
        .packs()
        .unwrap()
        .into_iter()
        .filter(|p| p.publisher.as_deref() == Some("test-publisher"))
        .map(|p| (p.lineage.clone(), p.version))
        .collect();
    assert!(
        !families
            .iter()
            .any(|(lineage, version)| lineage.starts_with("enwiki/gensynth/") && *version == 1),
        "the superseded version 1 is retired: {families:?}"
    );
}

/// Every file in `dir`, by name, so two directories can be compared whole.
fn dir_bytes(dir: &Path) -> BTreeSet<(String, Vec<u8>)> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read(&path).unwrap())
        })
        .collect()
}

/// REM-007.3: an interrupted run leaves complete packs behind (each lands by
/// rename) and the registry may not name them yet. Re-running the same
/// conversion into the same directory resumes it: a pack the earlier run
/// already published is verified byte-for-byte and kept, missing ones are
/// published, and the run ends with the registry and output exactly as an
/// uninterrupted run would leave them.
#[test]
fn publication_resumes_after_an_interrupted_run() {
    let inputs = temp_dir("resume-inputs");
    let img_a = png(1);
    let img_b = png(2);
    let gen = v1_pack(
        &inputs,
        "resume-gen",
        vec![
            PageRecord::Article(Box::new(article(
                1,
                "Resume topic alpha",
                "Alpha text.",
                &[&img_a],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Resume topic beta",
                "Beta text.",
                &[&img_b],
            ))),
        ],
        &[img_a.clone(), img_b.clone()],
    );
    let subject = || SubjectInput {
        subject: "resum".into(),
        packs: vec![gen.clone()],
    };
    let opts = || options(1);

    // The uninterrupted reference: what a complete run leaves behind.
    let reference = temp_dir("resume-reference");
    let reference_report = convert(&[subject()], &reference, &opts()).unwrap();
    // One image volume plus one article pack per page.
    assert_eq!(reference_report.packs.len(), 3);

    // An interrupted run: the volume landed, but the process died before the
    // registry was saved and before any article pack was published.
    let out = temp_dir("resume-out");
    let first = convert(&[subject()], &out, &opts()).unwrap();
    let volume_name = first
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Images)
        .unwrap()
        .path
        .file_name()
        .unwrap()
        .to_owned();
    for entry in std::fs::read_dir(&out).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() != volume_name.as_os_str() {
            std::fs::remove_file(&path).unwrap();
        }
    }

    // Resuming publishes the missing packs, keeps the volume it finds, and
    // reproduces the uninterrupted run exactly.
    let resumed = convert(&[subject()], &out, &opts()).unwrap();
    assert_eq!(resumed.packs.len(), 3);
    assert_eq!(dir_bytes(&out), dir_bytes(&reference));
    assert_eq!(
        Registry::load(&out).unwrap(),
        Registry::load(&reference).unwrap()
    );

    // A second interruption, this time after the registry named the volume
    // and versions: one article pack never landed. The images are already
    // published, so a resume ships no volume again — it re-plans only the
    // article packs and still converges to the uninterrupted run.
    let article_name = resumed
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap()
        .path
        .file_name()
        .unwrap()
        .to_owned();
    std::fs::remove_file(out.join(&article_name)).unwrap();
    let resumed_again = convert(&[subject()], &out, &opts()).unwrap();
    assert_eq!(
        resumed_again
            .packs
            .iter()
            .filter(|p| p.kind == PackKind::Articles)
            .count(),
        2,
        "both article packs are re-planned"
    );
    assert!(
        resumed_again
            .packs
            .iter()
            .all(|p| p.kind == PackKind::Articles),
        "the published volume is reused, not shipped again"
    );
    assert_eq!(dir_bytes(&out), dir_bytes(&reference));
}

/// REM-007.3: resuming must not overwrite a pack that differs from what the
/// conversion would publish. A damaged or foreign pack is refused, the
/// existing file is left untouched, and no partial file is left behind.
#[test]
fn an_existing_pack_that_differs_is_refused() {
    let inputs = temp_dir("diff-inputs");
    let img = png(1);
    let gen = v1_pack(
        &inputs,
        "diff-gen",
        vec![PageRecord::Article(Box::new(article(
            1,
            "Diff topic",
            "Text.",
            &[&img],
        )))],
        &[img.clone()],
    );
    let subject = || SubjectInput {
        subject: "diff".into(),
        packs: vec![gen.clone()],
    };
    let out = temp_dir("diff-out");
    let report = convert(&[subject()], &out, &options(5)).unwrap();
    // Damage one published pack. The image is already in the registry, so a
    // resume re-plans only the article packs and reaches this one.
    let victim = report
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    let mut bytes = std::fs::read(&victim.path).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&victim.path, bytes).unwrap();
    let damaged = std::fs::read(&victim.path).unwrap();

    let err = convert(&[subject()], &out, &options(5)).unwrap_err();
    assert!(err.to_string().contains("differs"), "{err}");
    // The damaged file is untouched and no partial file remains.
    assert_eq!(std::fs::read(&victim.path).unwrap(), damaged);
    let parts: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "part"))
        .collect();
    assert!(parts.is_empty(), "no partial file left: {parts:?}");
}

/// REM-007.3: an article pack that reuses an image from an earlier volume
/// keeps a resolvable dependency on that volume, and the conversion preserves
/// the image bytes and the article's attribution (creator/attribution) from
/// the v1 source.
#[test]
fn reused_image_dependency_stays_resolvable_and_credits_survive() {
    let inputs = temp_dir("credit-inputs");
    let img_a = png(1);
    let img_b = png(2);
    let mut alpha = article(1, "Credit topic alpha", "Alpha first revision.", &[&img_a]);
    alpha.media[0].creator = "Alice".into();
    alpha.media[0].attribution = "Alice, CC0".into();
    let mut beta = article(2, "Credit topic beta", "Beta first revision.", &[&img_b]);
    beta.media[0].creator = "Bob".into();
    beta.media[0].attribution = "Bob, CC0".into();
    let gen1 = v1_pack(
        &inputs,
        "credit-gen1",
        vec![
            PageRecord::Article(Box::new(alpha)),
            PageRecord::Article(Box::new(beta)),
        ],
        &[img_a.clone(), img_b.clone()],
    );
    // Second generation: same pages and images, changed text, its own credits.
    let mut alpha2 = article_rev(
        1,
        "Credit topic alpha",
        "Alpha second revision.",
        2001,
        &[&img_a],
    );
    alpha2.media[0].creator = "Alice v2".into();
    alpha2.media[0].attribution = "Alice v2, CC0".into();
    let mut beta2 = article_rev(
        2,
        "Credit topic beta",
        "Beta second revision.",
        2002,
        &[&img_b],
    );
    beta2.media[0].creator = "Bob v2".into();
    beta2.media[0].attribution = "Bob v2, CC0".into();
    let gen2 = v1_pack(
        &inputs,
        "credit-gen2",
        vec![
            PageRecord::Article(Box::new(alpha2)),
            PageRecord::Article(Box::new(beta2)),
        ],
        &[img_a.clone(), img_b.clone()],
    );

    // One registry carries the first generation's volume into the second.
    let registry_dir = temp_dir("credit-registry");
    let opts = || ConvertOptions {
        registry_dir: Some(registry_dir.clone()),
        ..options(5)
    };
    let out1 = temp_dir("credit-out1");
    let report1 = convert(
        &[SubjectInput {
            subject: "credit".into(),
            packs: vec![gen1],
        }],
        &out1,
        &opts(),
    )
    .unwrap();
    let out2 = temp_dir("credit-out2");
    let report2 = convert(
        &[SubjectInput {
            subject: "credit".into(),
            packs: vec![gen2],
        }],
        &out2,
        &opts(),
    )
    .unwrap();

    // The second generation ships no new volume: both images are reused.
    assert_eq!(report2.images_reused, 2);
    assert!(report2.packs.iter().all(|p| p.kind == PackKind::Articles));
    let volume = report1
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Images)
        .unwrap();

    // Install the first generation's volume and the second generation's
    // article pack: the dependency must resolve across the two conversions.
    let library = Library::open(&temp_dir("credit-library"), &keyring()).unwrap();
    library
        .install(std::fs::File::open(&volume.path).unwrap(), u64::MAX, |_| {
            true
        })
        .unwrap();
    for pack in &report2.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }

    // The reused images resolve to their original bytes through the earlier
    // volume the second generation's article pack depends on.
    assert_eq!(library.image(&sha(&img_a)).unwrap().unwrap().1, img_a);
    assert_eq!(library.image(&sha(&img_b)).unwrap().unwrap().1, img_b);

    // The second-generation article pack names the earlier volume lineage.
    let article_pack = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|p| p.kind == PackKind::Articles && p.articles > 0)
        .unwrap();
    assert!(
        article_pack
            .image_volumes
            .iter()
            .any(|v| v == &volume.lineage),
        "{:?}",
        article_pack.image_volumes
    );

    // The served articles are the changed second revision, and the
    // conversion preserved each image's attribution from its v1 source.
    let alpha = library.article("enwiki", 1).unwrap().unwrap();
    assert_eq!(alpha.revision.revision_id, 2001);
    assert_eq!(alpha.media[0].creator, "Alice v2");
    assert_eq!(alpha.media[0].attribution, "Alice v2, CC0");
    let beta = library.article("enwiki", 2).unwrap().unwrap();
    assert_eq!(beta.revision.revision_id, 2002);
    assert_eq!(beta.media[0].creator, "Bob v2");
    assert_eq!(beta.media[0].attribution, "Bob v2, CC0");
}

/// REM-007.4 capstone, official path: a second generation whose article and
/// image content changed installs as an authorized update across a publisher
/// key rotation, through an interrupted publication, and across library and
/// registry reopens. The unchanged retry stays idempotent and is recognized
/// as already installed (no re-download, no new version), the earlier
/// volume's reused-image dependency stays resolvable, and the superseded
/// version is retired. This ties REM-007.2's versioning and REM-007.3's
/// recoverable publication to REM-004's replacement and rotation behaviour
/// through the production `convert` entrypoint and the public `Library`.
#[test]
fn an_official_update_with_changed_images_and_a_rotated_key_survives_an_interrupted_publication() {
    let inputs = temp_dir("capstone-inputs");
    let keep_a = png(21);
    let keep_b = png(22);
    let fresh_c = png(23);
    // Generation 1, at the 2026-11-01 snapshot: two pages, one image each.
    let gen1 = v1_pack_at(
        &inputs,
        "capstone-gen1",
        "20261101",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Capstone alpha",
                "Alpha first revision.",
                1001,
                &[&keep_a],
            ))),
            PageRecord::Article(Box::new(article_rev(
                2,
                "Capstone beta",
                "Beta text, unchanged across generations.",
                1002,
                &[&keep_b],
            ))),
        ],
        &[keep_a.clone(), keep_b.clone()],
    );
    // Generation 2, at the 2026-12-01 snapshot (after the rotation): page 1
    // changed (revision and text) and gains a fresh image; page 2 unchanged.
    let gen2 = v1_pack_at(
        &inputs,
        "capstone-gen2",
        "20261201",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Capstone alpha",
                "Alpha second revision with a fresh image.",
                2001,
                &[&keep_a, &fresh_c],
            ))),
            PageRecord::Article(Box::new(article_rev(
                2,
                "Capstone beta",
                "Beta text, unchanged across generations.",
                1002,
                &[&keep_b],
            ))),
        ],
        &[keep_a.clone(), keep_b.clone(), fresh_c.clone()],
    );

    // One registry directory survives both generations; each output dir is
    // fresh, so the registry alone carries versions, buckets and volumes.
    let registry_dir = temp_dir("capstone-registry");
    let official = |secret: [u8; 32]| ConvertOptions {
        signer: Some(("test-publisher".into(), secret)),
        registry_dir: Some(registry_dir.clone()),
        ..options(5)
    };
    let subject = |pack: PathBuf| SubjectInput {
        subject: "capstone".into(),
        packs: vec![pack],
    };

    // Generation 1 publishes at version 1 and installs under the first key.
    let out1 = temp_dir("capstone-out1");
    let report1 = convert(&[subject(gen1.clone())], &out1, &official(SECRET)).unwrap();
    assert!(
        report1.packs.iter().all(|p| p.version == 1),
        "generation 1 publishes at version 1"
    );
    let gen1_registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(gen1_registry.versions["capstone"], 1);

    let library_root = temp_dir("capstone-library");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in &report1.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    assert_eq!(
        library
            .article("enwiki", 1)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        1001
    );
    for image in [&keep_a, &keep_b] {
        assert_eq!(library.image(&sha(image)).unwrap().unwrap().1, *image);
    }
    drop(library);

    // The publisher rotates its key and the library reopens under the
    // rotated keyring: generation 1 stays trusted, its snapshot inside the
    // first key's (now retired) window.
    let library = Library::open(&library_root, &rotated_keyring()).unwrap();
    assert!(
        library.article("enwiki", 1).unwrap().is_some(),
        "the installed generation must stay trusted across a key rotation"
    );

    // Generation 2 converts at version 2: the changed content versions the
    // subject up, the two unchanged images are reused, and only the fresh
    // image ships — in a new volume of the same family.
    let out2 = temp_dir("capstone-out2");
    let report2 = convert(&[subject(gen2.clone())], &out2, &official(ROTATED)).unwrap();
    assert!(
        report2.packs.iter().all(|p| p.version == 2),
        "changed content versions the whole subject to 2"
    );
    assert_eq!(report2.images_reused, 2, "the unchanged images are reused");
    let volume = report2
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Images)
        .unwrap();
    assert_eq!(volume.images, 1, "only the fresh image ships");
    assert_eq!(volume.lineage, "enwiki/images/capstone/02");
    let article2 = report2
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(
        article2.lineage, "enwiki/capstone/01",
        "the changed generation keeps the family identity"
    );
    let article2_digest = article2.digest.clone();

    // Interrupted publication: the volume landed and the registry recorded
    // it, but the run died before any article pack published and before the
    // subject's version was recorded — exactly what a crash between the
    // volume save and the end-of-subject save leaves (REM-007.3).
    let full_registry = Registry::load(&registry_dir).unwrap();
    let interrupted = Registry {
        versions: BTreeMap::from([("capstone".to_owned(), 1_u64)]),
        content_hashes: BTreeMap::from([(
            "capstone".to_owned(),
            gen1_registry.content_hashes["capstone"].clone(),
        )]),
        ..full_registry.clone()
    };
    std::fs::write(
        registry_dir.join(REGISTRY_FILE),
        serde_json::to_vec_pretty(&interrupted).unwrap(),
    )
    .unwrap();
    for entry in std::fs::read_dir(&out2).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.contains("-images-") {
            std::fs::remove_file(&path).unwrap();
        }
    }

    // The resume re-versions the subject to 2, ships no volume again, and
    // restores the registry the uninterrupted run recorded.
    let resumed = convert(&[subject(gen2.clone())], &out2, &official(ROTATED)).unwrap();
    assert!(
        resumed.packs.iter().all(|p| p.kind == PackKind::Articles),
        "the published volume is reused, not shipped again"
    );
    assert!(resumed.packs.iter().all(|p| p.version == 2));
    assert_eq!(
        Registry::load(&registry_dir).unwrap(),
        full_registry,
        "the resume restores the registry the uninterrupted run recorded"
    );

    // The changed official generation installs as an authorized update:
    // the rotated key verifies it, its higher version retires version 1,
    // and the earlier volume stays because the update still depends on it.
    library
        .install(std::fs::File::open(&volume.path).unwrap(), u64::MAX, |_| {
            true
        })
        .unwrap();
    for pack in &resumed.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let alpha = library.article("enwiki", 1).unwrap().unwrap();
    assert_eq!(
        alpha.revision.revision_id, 2001,
        "the changed generation is what the library serves"
    );
    assert_eq!(
        library
            .article("enwiki", 2)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        1002,
        "the unchanged page keeps serving"
    );
    for image in [&keep_a, &keep_b, &fresh_c] {
        assert_eq!(library.image(&sha(image)).unwrap().unwrap().1, *image);
    }
    let packs = library.packs().unwrap();
    let families: BTreeSet<(String, u64)> = packs
        .iter()
        .filter(|p| p.publisher.as_deref() == Some("test-publisher"))
        .map(|p| (p.lineage.clone(), p.version))
        .collect();
    assert!(
        !families
            .iter()
            .any(|(lineage, version)| lineage == "enwiki/capstone/01" && *version == 1),
        "the superseded version 1 is retired: {families:?}"
    );
    let updated = packs
        .iter()
        .find(|p| p.lineage == "enwiki/capstone/01")
        .unwrap();
    assert_eq!(updated.version, 2);
    assert!(
        updated
            .image_volumes
            .iter()
            .any(|v| v == "enwiki/images/capstone/01"),
        "the reused volume's dependency stays named: {:?}",
        updated.image_volumes
    );
    assert!(updated
        .image_volumes
        .iter()
        .any(|v| v == "enwiki/images/capstone/02"));
    assert!(
        packs
            .iter()
            .any(|p| p.lineage == "enwiki/images/capstone/01" && p.version == 1),
        "the earlier volume is kept for the images it still ships"
    );
    let hits = library.search("fresh", 10, TermMatch::All).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0.title, "Capstone alpha");
    drop(library);

    // Registry and library reopen: the update persists, the registry still
    // reads version 2, and an unchanged retry reproduces the bytes, consumes
    // no version, and is recognized as already installed — nothing is
    // re-downloaded or re-imported merely because the conversion ran again.
    let library = Library::open(&library_root, &rotated_keyring()).unwrap();
    assert_eq!(
        library
            .article("enwiki", 1)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        2001
    );
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(registry.versions["capstone"], 2);
    let out3 = temp_dir("capstone-out3");
    let retry = convert(&[subject(gen2)], &out3, &official(ROTATED)).unwrap();
    let retry_article = retry
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(retry_article.version, 2, "the retry consumes no version");
    assert_eq!(retry_article.digest, article2_digest);
    assert_eq!(
        std::fs::read(&retry_article.path).unwrap(),
        std::fs::read(out2.join(format!("{}.wpack", retry_article.pack_id))).unwrap(),
        "the retry is byte-identical to the installed generation"
    );
    assert!(
        library
            .is_installed(std::fs::File::open(&retry_article.path).unwrap(), u64::MAX)
            .unwrap(),
        "the retry is recognized as already installed"
    );
}

/// REM-007.4 capstone, custom path: a custom rebuild is versioned by the
/// carried registry like an official generation, but a custom version alone
/// replaces nothing — only an explicitly approved replacement retires the
/// exact installed generations it names, a declined approval installs
/// nothing, and no other family (official or another definition's) is
/// touched. This is the custom-replacement review R-007's acceptance
/// requires, through the production converter and the public installer.
#[test]
fn an_explicitly_approved_custom_rebuild_replaces_only_the_generations_it_names() {
    let inputs = temp_dir("rebuild-inputs");
    let img_x = png(31);
    let img_y = png(32);
    let img_bystander = png(33);
    let img_other_x = png(34);
    let img_other_y = png(35);
    let names = OutputNames {
        pack_id: "capstone-custom".into(),
        lineage: "enwiki/custom/capstone-def/20261101".into(),
        definition_id: "capstone-def".into(),
    };
    let article_lineage = "enwiki/custom/capstone-def/20261101/01";
    let volume_lineage = "enwiki/custom/capstone-def/20261101/images/01";

    // Three generations of one definition: page 1 changes from gen 1 to gen
    // 2, page 2 from gen 2 to gen 3, the images never change.
    let gen1 = v1_pack(
        &inputs,
        "rebuild-gen1",
        vec![
            PageRecord::Article(Box::new(article(
                1,
                "Rebuild alpha",
                "Alpha first revision.",
                &[&img_x],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Rebuild beta",
                "Beta first revision.",
                &[&img_y],
            ))),
        ],
        &[img_x.clone(), img_y.clone()],
    );
    let gen2 = v1_pack(
        &inputs,
        "rebuild-gen2",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Rebuild alpha",
                "Alpha second revision.",
                2001,
                &[&img_x],
            ))),
            PageRecord::Article(Box::new(article(
                2,
                "Rebuild beta",
                "Beta first revision.",
                &[&img_y],
            ))),
        ],
        &[img_x.clone(), img_y.clone()],
    );
    let gen3 = v1_pack(
        &inputs,
        "rebuild-gen3",
        vec![
            PageRecord::Article(Box::new(article_rev(
                1,
                "Rebuild alpha",
                "Alpha second revision.",
                2001,
                &[&img_x],
            ))),
            PageRecord::Article(Box::new(article_rev(
                2,
                "Rebuild beta",
                "Beta second revision.",
                2002,
                &[&img_y],
            ))),
        ],
        &[img_x.clone(), img_y.clone()],
    );
    let subject = |pack: PathBuf| SubjectInput {
        subject: "capstone-custom".into(),
        packs: vec![pack],
    };
    let registry_dir = temp_dir("rebuild-registry");
    let custom = || ConvertOptions {
        names: Some(names.clone()),
        registry_dir: Some(registry_dir.clone()),
        ..options(5)
    };

    // Generation 1 publishes at version 1 and installs as a custom family.
    let out1 = temp_dir("rebuild-out1");
    let report1 = convert(&[subject(gen1.clone())], &out1, &custom()).unwrap();
    assert!(report1.packs.iter().all(|p| p.version == 1));
    let gen1_article = report1
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(gen1_article.lineage, article_lineage);
    assert_eq!(
        report1
            .packs
            .iter()
            .find(|p| p.kind == PackKind::Images)
            .unwrap()
            .lineage,
        volume_lineage
    );

    // Bystanders no rebuild may touch: an official pack of another family
    // and a custom pack of another definition.
    let bystander_out = temp_dir("rebuild-bystander-out");
    let bystander = convert(
        &[SubjectInput {
            subject: "bystand".into(),
            packs: vec![v1_pack(
                &inputs,
                "bystand-gen1",
                vec![PageRecord::Article(Box::new(article(
                    3,
                    "Bystand topic",
                    "Untouched by the rebuild.",
                    &[&img_bystander],
                )))],
                &[img_bystander.clone()],
            )],
        }],
        &bystander_out,
        &ConvertOptions {
            signer: Some(("test-publisher".into(), SECRET)),
            registry_dir: Some(registry_dir.clone()),
            ..options(5)
        },
    )
    .unwrap();
    let other_names = OutputNames {
        pack_id: "other-custom".into(),
        lineage: "enwiki/custom/other-def/20261101".into(),
        definition_id: "other-def".into(),
    };
    let other_out = temp_dir("rebuild-other-out");
    let other = convert(
        &[SubjectInput {
            subject: "other-custom".into(),
            packs: vec![v1_pack(
                &inputs,
                "other-gen1",
                vec![PageRecord::Article(Box::new(article(
                    4,
                    "Other topic",
                    "Another definition's pack.",
                    &[&img_other_x, &img_other_y],
                )))],
                &[img_other_x.clone(), img_other_y.clone()],
            )],
        }],
        &other_out,
        &ConvertOptions {
            names: Some(other_names),
            registry_dir: Some(registry_dir.clone()),
            ..options(5)
        },
    )
    .unwrap();
    let bystander_article = bystander
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    let other_article = other
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();

    let library = Library::open(&temp_dir("rebuild-library"), &keyring()).unwrap();
    for pack in report1
        .packs
        .iter()
        .chain(&bystander.packs)
        .chain(&other.packs)
    {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }

    // Generations 2 and 3 version up under the carried registry, keeping the
    // family identity and shipping no new volume (the images are reused).
    let out2 = temp_dir("rebuild-out2");
    let report2 = convert(&[subject(gen2.clone())], &out2, &custom()).unwrap();
    assert!(report2.packs.iter().all(|p| p.version == 2));
    assert!(report2.packs.iter().all(|p| p.kind == PackKind::Articles));
    let gen2_article = &report2.packs[0];
    assert_eq!(gen2_article.lineage, article_lineage);
    let out3 = temp_dir("rebuild-out3");
    let report3 = convert(&[subject(gen3.clone())], &out3, &custom()).unwrap();
    assert!(report3.packs.iter().all(|p| p.version == 3));
    let gen3_article = &report3.packs[0];
    assert_eq!(gen3_article.lineage, article_lineage);

    // A bare install of the changed rebuild installs beside version 1 and
    // retires nothing: a custom version claim alone is no replacement.
    library
        .install(
            std::fs::File::open(&gen2_article.path).unwrap(),
            u64::MAX,
            |_| true,
        )
        .unwrap();
    let installed: BTreeSet<String> = library
        .packs()
        .unwrap()
        .into_iter()
        .map(|p| p.digest)
        .collect();
    assert!(
        installed.contains(&gen1_article.digest) && installed.contains(&gen2_article.digest),
        "a custom version alone replaces nothing"
    );

    // A replacement naming a pack of another family is refused outright.
    let wrong_family = library.install_replacing(
        std::fs::File::open(&gen3_article.path).unwrap(),
        u64::MAX,
        &[other_article.digest.clone()],
        |_| true,
    );
    assert!(matches!(
        wrong_family,
        Err(LibraryError::InvalidReplacement(_))
    ));

    // A declined approval installs nothing and retires nothing.
    let declined = library.install_replacing(
        std::fs::File::open(&gen3_article.path).unwrap(),
        u64::MAX,
        &[gen1_article.digest.clone(), gen2_article.digest.clone()],
        |_| false,
    );
    assert!(matches!(declined, Err(LibraryError::Declined)));
    let installed: BTreeSet<String> = library
        .packs()
        .unwrap()
        .into_iter()
        .map(|p| p.digest)
        .collect();
    assert!(installed.contains(&gen1_article.digest));
    assert!(installed.contains(&gen2_article.digest));
    assert!(!installed.contains(&gen3_article.digest));

    // The explicitly approved replacement retires exactly the generations
    // it names: the approval saw them, and nothing else moved.
    let mut seen = Vec::new();
    let replaced = library
        .install_replacing(
            std::fs::File::open(&gen3_article.path).unwrap(),
            u64::MAX,
            &[gen1_article.digest.clone(), gen2_article.digest.clone()],
            |summary| {
                seen = summary.replaces.clone();
                true
            },
        )
        .unwrap();
    let mut named = vec![gen1_article.digest.clone(), gen2_article.digest.clone()];
    named.sort();
    seen.sort();
    assert_eq!(
        seen, named,
        "the approval saw exactly the named generations"
    );
    let packs = library.packs().unwrap();
    let installed: BTreeSet<String> = packs.iter().map(|p| p.digest.clone()).collect();
    assert!(!installed.contains(&gen1_article.digest));
    assert!(!installed.contains(&gen2_article.digest));
    assert!(installed.contains(&replaced.digest));
    let family: Vec<_> = packs
        .iter()
        .filter(|p| p.lineage == article_lineage)
        .collect();
    assert_eq!(
        family.len(),
        1,
        "the family holds only the approved generation"
    );
    assert_eq!(family[0].version, 3);
    assert!(
        packs.iter().any(|p| p.lineage == volume_lineage),
        "the volume the rebuild still depends on stays"
    );
    assert!(
        installed.contains(&bystander_article.digest),
        "the official bystander is untouched"
    );
    assert!(
        installed.contains(&other_article.digest),
        "another definition's custom family is untouched"
    );
    assert_eq!(
        library
            .article("enwiki", 1)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        2001
    );
    assert_eq!(
        library
            .article("enwiki", 2)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        2002
    );
    assert_eq!(library.image(&sha(&img_x)).unwrap().unwrap().1, img_x);
    assert_eq!(library.image(&sha(&img_y)).unwrap().unwrap().1, img_y);
}

/// REM-014 (owner decision 3): a converted article pack records which of its
/// volumes holds each image, so with no volume installed the library still
/// names the exact volume each missing image is in, even when the pack
/// names several.
#[test]
fn converted_article_packs_name_the_volume_of_each_image() {
    let fixture = fixture();
    let out = temp_dir("out-map");
    let report = convert(&fixture.subjects, &out, &options(2)).unwrap();
    let library_root = temp_dir("library-map");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in report.packs.iter().filter(|p| p.kind == PackKind::Articles) {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let biology_pack = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|p| p.lineage.starts_with("enwiki/biology/") && p.kind == PackKind::Articles)
        .unwrap();
    assert_eq!(biology_pack.image_volumes.len(), 2);
    let missing = library
        .missing_images(
            &biology_pack.digest,
            &[sha(&fixture.shared), sha(&fixture.biology_only)],
        )
        .unwrap();
    let volume_of = |image: &[u8]| {
        missing
            .iter()
            .find(|m| m.sha256 == sha(image))
            .and_then(|m| m.volume.clone())
            .unwrap()
    };
    assert!(volume_of(&fixture.shared).starts_with("enwiki/images/maths/"));
    assert!(volume_of(&fixture.biology_only).starts_with("enwiki/images/biology/"));
}

/// Found 2026-12-23 converting the official chemistry series again to add
/// the image-volume map: the official registry was written before REM-007.2,
/// so it recorded no version for the subject and the conversion published a
/// second, different "version 1" that the installer refused over the first.
/// A subject such a registry already published counts as published at
/// version 1, so its next conversion is version 2 and installs as an update.
#[test]
fn a_registry_from_before_versioning_still_versions_the_next_conversion_above_it() {
    let inputs = temp_dir("legacy-inputs");
    let image = png(7);
    let pack = v1_pack(
        &inputs,
        "legacy",
        vec![
            PageRecord::Article(Box::new(article(
                1,
                "Legacy alpha",
                "Alpha text.",
                &[&image],
            ))),
            PageRecord::Article(Box::new(article(2, "Legacy beta", "Beta text.", &[]))),
        ],
        &[image.clone()],
    );
    let subject = || SubjectInput {
        subject: "legacysynth".into(),
        packs: vec![pack.clone()],
    };
    let registry_dir = temp_dir("legacy-registry");
    let official = || ConvertOptions {
        signer: Some(("test-publisher".into(), SECRET)),
        registry_dir: Some(registry_dir.clone()),
        ..options(5)
    };
    let out1 = temp_dir("legacy-out1");
    let report1 = convert(&[subject()], &out1, &official()).unwrap();

    // Rewrite the registry as the pre-REM-007.2 converter left it: format 1,
    // no versions and no content hashes.
    let path = registry_dir.join(REGISTRY_FILE);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.insert("version".into(), 1.into());
    object.remove("versions");
    object.remove("content_hashes");
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();

    let out2 = temp_dir("legacy-out2");
    let report2 = convert(&[subject()], &out2, &official()).unwrap();
    for pack in &report2.packs {
        assert_eq!(
            pack.version, 2,
            "{} versions above the published 1",
            pack.pack_id
        );
    }
    // A subject the old registry never published still starts at 1.
    let fresh = v1_pack(
        &inputs,
        "fresh",
        vec![PageRecord::Article(Box::new(article(
            5,
            "Fresh",
            "Fresh text.",
            &[],
        )))],
        &[],
    );
    let out3 = temp_dir("legacy-out3");
    let report3 = convert(
        &[SubjectInput {
            subject: "freshsynth".into(),
            packs: vec![fresh],
        }],
        &out3,
        &official(),
    )
    .unwrap();
    assert!(report3.packs.iter().all(|p| p.version == 1));

    let library_root = temp_dir("legacy-library");
    let library = Library::open(&library_root, &keyring()).unwrap();
    for pack in &report1.packs {
        library
            .install(std::fs::File::open(&pack.path).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let article2 = report2
        .packs
        .iter()
        .find(|p| p.kind == PackKind::Articles)
        .unwrap();
    library
        .install(
            std::fs::File::open(&article2.path).unwrap(),
            u64::MAX,
            |_| true,
        )
        .expect("the reconverted pack installs as an update");
    assert!(
        !library
            .packs()
            .unwrap()
            .iter()
            .any(|p| p.lineage.starts_with("enwiki/legacysynth/")
                && p.version == 1
                && p.kind == PackKind::Articles),
        "the version 1 article pack is retired"
    );
}

/// Rewrite a converted official article pack as the converter of
/// 12 December wrote it: version 1, no image-volume map, signed.
fn without_image_map(pack: &Path, out_dir: &Path) -> PathBuf {
    use wiki_pack_format::v2::container::{read_header, read_objects};
    use wiki_pack_format::v2::image_volume_map::IMAGE_VOLUME_MAP;
    let mut input = std::io::BufReader::new(std::fs::File::open(pack).unwrap());
    let header = read_header(&mut input, u64::MAX).unwrap();
    let mut objects: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    read_objects(&mut input, &header, |object, _, reader| {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(reader, &mut bytes)?;
        objects.insert(object.path.clone(), bytes);
        Ok(())
    })
    .unwrap();
    let mut manifest = header.manifest.clone();
    manifest.version = 1;
    manifest
        .objects
        .retain(|object| object.path != IMAGE_VOLUME_MAP);
    let options = ConvertOptions {
        signer: Some(("test-publisher".into(), SECRET)),
        ..options(2)
    };
    super::publish(out_dir, &manifest, &options, |object, writer| {
        writer.write_all(&objects[&object.path])
    })
    .unwrap()
    .path
}

fn object_digests(pack: &Path) -> BTreeMap<String, String> {
    let header = wiki_pack_format::v2::container::read_header(
        &mut std::io::BufReader::new(std::fs::File::open(pack).unwrap()),
        u64::MAX,
    )
    .unwrap();
    header
        .manifest
        .objects
        .iter()
        .map(|object| (object.path.clone(), object.sha256.clone()))
        .collect()
}

/// 2026-12-23: maths, physics, computer science and biology were converted
/// on 12 December, before article packs carried the image-volume map, and
/// their v1 inputs are gone. `add_image_volume_map` adds the map to the
/// published v2 article packs from their own article records and the
/// registry: text and records unchanged, the next version, signed again.
#[test]
fn the_image_volume_map_is_added_to_published_packs_as_their_next_version() {
    use std::io::Write as _;
    let fixture = fixture();
    let registry_dir = temp_dir("addmap-registry");
    let official = ConvertOptions {
        signer: Some(("test-publisher".into(), SECRET)),
        registry_dir: Some(registry_dir.clone()),
        ..options(2)
    };
    let converted = convert(&fixture.subjects, &temp_dir("addmap-converted"), &official).unwrap();
    // The 12 December state: map-less version 1 article packs under a
    // registry from before versioning.
    let old_dir = temp_dir("addmap-old");
    let old: Vec<PathBuf> = converted
        .packs
        .iter()
        .filter(|p| p.kind == PackKind::Articles)
        .map(|p| without_image_map(&p.path, &old_dir))
        .collect();
    assert!(old.len() >= 3, "maths spans two packs, biology one");
    let path = registry_dir.join(REGISTRY_FILE);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let object = json.as_object_mut().unwrap();
    object.insert("version".into(), 1.into());
    object.remove("versions");
    object.remove("content_hashes");
    std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let signer = ("test-publisher".to_owned(), SECRET);

    let out = temp_dir("addmap-out");
    let report = add_image_volume_map(&old, &out, &registry_dir, &signer, &keyring()).unwrap();
    assert_eq!(report.packs.len(), old.len());
    for (before, after) in old.iter().zip(&report.packs) {
        assert_eq!(after.version, 2, "{} is the next version", after.pack_id);
        let (before, after) = (object_digests(before), object_digests(&after.path));
        for object in ["articles.shard", "records.bin"] {
            assert_eq!(before[object], after[object], "{object} is unchanged");
        }
        assert!(
            after.contains_key(IMAGE_VOLUME_MAP_PATH),
            "the map is added"
        );
    }
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(registry.versions["maths"], 2);
    assert_eq!(registry.versions["biology"], 2);

    // The new packs install over the old ones, and the library now knows
    // which volume each image is in.
    let library = Library::open(&temp_dir("addmap-library"), &keyring()).unwrap();
    for pack in old.iter().chain(report.packs.iter().map(|p| &p.path)) {
        library
            .install(std::fs::File::open(pack).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    let packs = library.packs().unwrap();
    assert!(packs.iter().all(|p| p.version == 2), "version 1 is retired");
    let biology = packs
        .iter()
        .find(|p| p.lineage.starts_with("enwiki/biology/"))
        .unwrap();
    let missing = library
        .missing_images(
            &biology.digest,
            &[sha(&fixture.shared), sha(&fixture.biology_only)],
        )
        .unwrap();
    assert!(missing.iter().all(|m| m.volume.is_some()), "{missing:?}");

    // A retry publishes the same bytes at the same version.
    let again = add_image_volume_map(
        &old,
        &temp_dir("addmap-again"),
        &registry_dir,
        &signer,
        &keyring(),
    )
    .unwrap();
    for (first, second) in report.packs.iter().zip(&again.packs) {
        assert_eq!(
            (first.version, &first.digest),
            (second.version, &second.digest)
        );
    }
    // Refused: a subject given only in part, and a pack that has a map.
    let maths_one: Vec<PathBuf> = old
        .iter()
        .filter(|p| p.to_string_lossy().contains("maths"))
        .take(1)
        .cloned()
        .collect();
    assert!(add_image_volume_map(
        &maths_one,
        &temp_dir("addmap-part"),
        &registry_dir,
        &signer,
        &keyring()
    )
    .is_err());
    let mapped = vec![report.packs[0].path.clone()];
    assert!(add_image_volume_map(
        &mapped,
        &temp_dir("addmap-mapped"),
        &registry_dir,
        &signer,
        &keyring()
    )
    .is_err());
    let _ = std::io::stdout().flush();
}

const IMAGE_VOLUME_MAP_PATH: &str = wiki_pack_format::v2::image_volume_map::IMAGE_VOLUME_MAP;

/// One `mysqldump` table, gzipped, and the SHA-256 of the file.
fn sql_table(dir: &Path, table: &dump_tables::SqlTable, rows: &[String]) -> (PathBuf, String) {
    let mut sql = format!("CREATE TABLE `{}` (\n", table.name);
    for column in table.columns {
        sql.push_str(&format!("  `{column}` int NOT NULL,\n"));
    }
    sql.push_str("  KEY `k` (`x`)\n) ENGINE=InnoDB DEFAULT CHARSET=binary;\n");
    sql.push_str(&format!(
        "INSERT INTO `{}` VALUES\n{};\n",
        table.name,
        rows.join(",\n")
    ));
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, sql.as_bytes()).unwrap();
    let bytes = gz.finish().unwrap();
    let path = dir.join(format!("{}.sql.gz", table.name));
    std::fs::write(&path, &bytes).unwrap();
    (path, sha(&bytes))
}

fn redirect_dump() -> RedirectTables {
    let dir = temp_dir("redirect-dump");
    // (page ID, namespace, title, is redirect)
    let pages = [
        (1, 0, "Algebra", 0),
        (2, 0, "Geometry", 0),
        // In the dump under another page ID than the pack's.
        (300, 0, "Topology", 0),
        (10, 0, "Cell", 0),
        (20, 0, "Algebraic_maths", 1),
        (21, 0, "Algebra_basics", 1),
        (22, 0, "Cell_wall", 1),
        (23, 0, "Geometrie", 1),
        // Page 11 "Enzyme" is not in the dump; a redirect has its name.
        (25, 0, "Enzyme", 1),
        (26, 1, "Algebra_talk", 1),
        (29, 0, "No_longer_a_redirect", 0),
        (32, 0, "Analysis_situs", 1),
        (33, 0, "Bad\u{200e}name", 1),
        (34, 0, "Loop_a", 1),
        (35, 0, "Loop_b", 1),
        (36, 0, "Enzymes", 1),
    ];
    // (from, target namespace, target title, interwiki, fragment)
    let redirects = [
        (20, 0, "Algebra", "", ""),
        (21, 0, "Algebraic_maths", "", ""),
        (22, 0, "Cell", "", "Wall"),
        (23, 0, "Geometry", "fr", ""),
        (25, 0, "Cell", "", ""),
        (26, 0, "Algebra", "", ""),
        (29, 0, "Algebra", "", ""),
        (32, 0, "Topology", "", ""),
        (33, 0, "Algebra", "", ""),
        (34, 0, "Loop_b", "", ""),
        (35, 0, "Loop_a", "", ""),
        (36, 0, "Enzyme", "", ""),
        (37, 14, "Algebra", "", ""),
    ];
    let pages: Vec<String> = pages
        .iter()
        .map(|(id, ns, title, redirect)| {
            format!("({id},{ns},'{title}',{redirect},0,0.5,'x',NULL,1,1,'wikitext',NULL)")
        })
        .collect();
    let redirects: Vec<String> = redirects
        .iter()
        .map(|(from, ns, title, wiki, fragment)| {
            format!("({from},{ns},'{title}','{wiki}','{fragment}')")
        })
        .collect();
    let (page, page_sha256) = sql_table(&dir, &dump_tables::PAGE, &pages);
    let (redirect, redirect_sha256) = sql_table(&dir, &dump_tables::REDIRECT, &redirects);
    RedirectTables {
        page,
        page_sha256,
        redirect,
        redirect_sha256,
    }
}

/// The official packs as the dump-built series has them: no redirect names.
fn packs_without_redirects(registry_dir: &Path) -> Vec<PathBuf> {
    let inputs = temp_dir("redirect-inputs");
    let plain =
        |id: u64, title: &str| PageRecord::Article(Box::new(article(id, title, "Some text.", &[])));
    let subjects = vec![
        SubjectInput {
            subject: "maths".into(),
            packs: vec![v1_pack(
                &inputs,
                "maths-01",
                vec![
                    plain(1, "Algebra"),
                    plain(2, "Geometry"),
                    plain(3, "Topology"),
                ],
                &[],
            )],
        },
        SubjectInput {
            subject: "biology".into(),
            packs: vec![v1_pack(
                &inputs,
                "biology-01",
                vec![plain(10, "Cell"), plain(11, "Enzyme")],
                &[],
            )],
        },
    ];
    let official = ConvertOptions {
        signer: Some(("test-publisher".into(), SECRET)),
        registry_dir: Some(registry_dir.to_owned()),
        ..options(2)
    };
    convert(&subjects, &temp_dir("redirect-converted"), &official)
        .unwrap()
        .packs
        .into_iter()
        .map(|p| p.path)
        .collect()
}

fn run_add_redirects(
    packs: &[PathBuf],
    tables: &RedirectTables,
    registry_dir: &Path,
    name: &str,
) -> Result<super::AddRedirectsReport, super::ConvertError> {
    add_redirect_titles(
        packs,
        tables,
        &temp_dir(name),
        registry_dir,
        &("test-publisher".to_owned(), SECRET),
        &keyring(),
        &mut |_, _| {},
    )
}

/// REM-022.4: the dump-built packs carry no redirect names, so links that
/// use one fail offline. `add_redirect_titles` republishes them with the
/// names added and nothing else changed.
#[test]
fn redirect_titles_are_added_to_published_packs_as_their_next_version() {
    let registry_dir = temp_dir("redirect-registry");
    let old = packs_without_redirects(&registry_dir);
    let tables = redirect_dump();
    let report = run_add_redirects(&old, &tables, &registry_dir, "redirect-out").unwrap();

    assert_eq!(report.packs.len(), old.len());
    // Algebraic maths, Algebra basics, Cell wall, Analysis situs, Enzymes.
    assert_eq!(report.counts.iter().map(|c| c.names_added).sum::<u64>(), 5);
    assert_eq!(report.skipped_shadowing, 1, "Enzyme names an article");
    assert_eq!(report.skipped_invalid, 1);
    assert_eq!(report.section_names, 1);
    assert_eq!(report.dump.interwiki, 1);
    assert_eq!(report.dump.other_namespace, 1);
    assert_eq!(report.dump.stale, 1);
    assert_eq!(report.dump.matched_by_title, 2, "Topology and Enzyme");
    for (before, after) in old.iter().zip(&report.packs) {
        assert_eq!(after.version, 2, "{}", after.pack_id);
        let (mut old_objects, mut new_objects) =
            (object_digests(before), object_digests(&after.path));
        // A pack whose articles gain nothing still moves with its subject.
        let gained = report
            .counts
            .iter()
            .find(|c| c.pack_id == after.pack_id)
            .unwrap()
            .names_added;
        assert_eq!(
            old_objects.remove("records.bin") == new_objects.remove("records.bin"),
            gained == 0
        );
        assert_eq!(old_objects, new_objects, "every other object is unchanged");
        let (old_table, old_manifest) = record_table(before);
        let (new_table, new_manifest) = record_table(&after.path);
        assert_eq!(old_table.records, new_table.records);
        assert!(old_table
            .titles
            .iter()
            .all(|t| new_table.titles.contains(t)));
        assert_eq!(new_manifest.counts.titles, new_table.titles.len() as u64);
        assert_eq!(new_manifest.counts.articles, old_manifest.counts.articles);
        assert_eq!(new_manifest.lineage, old_manifest.lineage);
        assert_eq!(new_manifest.image_volumes, old_manifest.image_volumes);
    }
    let registry = Registry::load(&registry_dir).unwrap();
    assert_eq!(registry.versions["maths"], 2);
    assert_eq!(registry.versions["biology"], 2);

    let library = Library::open(&temp_dir("redirect-library"), &keyring()).unwrap();
    for pack in old.iter().chain(report.packs.iter().map(|p| &p.path)) {
        library
            .install(std::fs::File::open(pack).unwrap(), u64::MAX, |_| true)
            .unwrap();
    }
    assert!(library.packs().unwrap().iter().all(|p| p.version == 2));
    let page = |title: &str| {
        library
            .lookup_title("enwiki", title)
            .unwrap()
            .map(|key| key.page_id)
    };
    assert_eq!(page("Algebraic maths"), Some(1));
    assert_eq!(page("Algebra basics"), Some(1), "through a chain");
    assert_eq!(page("Cell wall"), Some(10));
    assert_eq!(page("Analysis situs"), Some(3), "matched by title");
    assert_eq!(page("Enzymes"), Some(11));
    assert_eq!(page("Enzyme"), Some(11), "an article keeps its title");
    for absent in [
        "Geometrie",
        "Algebra talk",
        "No longer a redirect",
        "Loop a",
    ] {
        assert_eq!(page(absent), None, "{absent}");
    }

    // A retry publishes the same bytes at the same version.
    let again = run_add_redirects(&old, &tables, &registry_dir, "redirect-again").unwrap();
    for (first, second) in report.packs.iter().zip(&again.packs) {
        assert_eq!(first.version, second.version);
        assert_eq!(
            std::fs::read(&first.path).unwrap(),
            std::fs::read(&second.path).unwrap()
        );
    }
    // Refused: its own output, part of a subject, a table that is not the
    // expected one, and a signer that did not sign the inputs.
    let new: Vec<PathBuf> = report.packs.iter().map(|p| p.path.clone()).collect();
    let error = run_add_redirects(&new, &tables, &registry_dir, "redirect-twice").unwrap_err();
    assert!(error.to_string().contains("already"), "{error}");
    let part: Vec<PathBuf> = old
        .iter()
        .filter(|p| p.to_string_lossy().contains("maths"))
        .take(1)
        .cloned()
        .collect();
    let error = run_add_redirects(&part, &tables, &registry_dir, "redirect-part").unwrap_err();
    assert!(error.to_string().contains("all"), "{error}");
    let wrong = RedirectTables {
        page_sha256: "0".repeat(64),
        ..tables.clone()
    };
    let error = run_add_redirects(&old, &wrong, &registry_dir, "redirect-wrong").unwrap_err();
    assert!(error.to_string().contains("SHA-256"), "{error}");
    assert!(add_redirect_titles(
        &old,
        &tables,
        &temp_dir("redirect-other"),
        &registry_dir,
        &("someone-else".to_owned(), SECRET),
        &keyring(),
        &mut |_, _| {},
    )
    .is_err());
    assert_eq!(Registry::load(&registry_dir).unwrap(), registry);
}

/// A subject whose articles have no redirects keeps its version.
#[test]
fn a_subject_without_redirect_names_is_not_republished() {
    let registry_dir = temp_dir("noredirect-registry");
    let old = packs_without_redirects(&registry_dir);
    let mut tables = redirect_dump();
    let dir = temp_dir("noredirect-dump");
    let (redirect, redirect_sha256) = sql_table(
        &dir,
        &dump_tables::REDIRECT,
        &["(22,0,'Cell','','')".to_owned()],
    );
    tables.redirect = redirect;
    tables.redirect_sha256 = redirect_sha256;
    let report = run_add_redirects(&old, &tables, &registry_dir, "noredirect-out").unwrap();
    assert_eq!(report.unchanged_subjects, ["maths"]);
    assert!(report
        .packs
        .iter()
        .all(|p| p.lineage.starts_with("enwiki/biology/")));
    assert_eq!(Registry::load(&registry_dir).unwrap().versions["maths"], 1);
}

fn record_table(
    pack: &Path,
) -> (
    wiki_pack_format::v2::records::RecordTable,
    wiki_pack_format::v2::manifest::Manifest,
) {
    use wiki_pack_format::v2::container::{read_header, read_objects};
    let mut input = std::io::BufReader::new(std::fs::File::open(pack).unwrap());
    let header = read_header(&mut input, u64::MAX).unwrap();
    let (mut records, mut shard) = (Vec::new(), 0);
    read_objects(&mut input, &header, |object, _, reader| {
        if object.path == "records.bin" {
            std::io::Read::read_to_end(reader, &mut records)?;
        } else if object.path == "articles.shard" {
            shard = object.bytes;
        }
        Ok(())
    })
    .unwrap();
    (
        wiki_pack_format::v2::records::RecordTable::decode(&records, shard).unwrap(),
        header.manifest,
    )
}
