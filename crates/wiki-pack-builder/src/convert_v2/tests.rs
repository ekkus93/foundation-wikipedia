use std::collections::BTreeSet;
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
use wiki_store::library::Library;
use wiki_store::pack_media::{encode_media_index, PackImage, MEDIA_INDEX_OBJECT};
use wiki_store::record_codec::append_record_frame;
use wiki_store::search_index::TermMatch;

use super::{bucket_of, convert, ConvertOptions, Registry, SubjectInput};

const SECRET: [u8; 32] = [7; 32];

fn keyring() -> Vec<TrustedKey> {
    vec![TrustedKey {
        publisher: "test-publisher",
        public_key: wiki_pack_format::signature::public_key(&SECRET),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }]
}

fn temp_dir(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "wiki-convert-{name}-{}-{stamp}",
        std::process::id()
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

/// A v1 pack holding `records` and the images they use.
fn v1_pack(dir: &Path, name: &str, records: Vec<PageRecord>, images: &[Vec<u8>]) -> PathBuf {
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
        snapshot_id: "enwiki-20261101".into(),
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
        snapshot: "20261101".into(),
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
