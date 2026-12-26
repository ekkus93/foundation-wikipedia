use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wiki_model::{
    wikipedia_title_key, Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION,
};
use wiki_pack_format::manifest::{License, Origin, SourceKind, SourceSnapshot};
use wiki_pack_format::signature::TrustedKey;
use wiki_pack_format::v2::container::write_pack;
use wiki_pack_format::v2::manifest::{
    Counts, Manifest, Object, PackKind, ARTICLE_SHARD, IMAGE_INDEX, RECORD_TABLE,
};
use wiki_pack_format::v2::records::{Record, RecordTable, TitleEntry};
use wiki_pack_format::v2::signature::{sign, Trust};

use super::{InstalledTrust, Library, LibraryError, DATABASE, RANKED_SQL, SCHEMA_VERSION};
use crate::pack_media::{encode_media_index, PackImage};
use crate::record_codec::append_record_frame;
use crate::search_index::TermMatch;

mod availability;
mod batch_merge;
mod concurrent_reads;
mod faults;
mod ingest;
mod kill;
#[cfg(windows)]
mod locked;
mod merge;
mod pack_saves;
mod redirect_names;
mod schema;
mod split;
mod sweep;
mod title_ranking;
mod totals;
mod update_cost;

/// Throwaway test key: never pinned in `OFFICIAL_KEYS`.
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

fn temp_root(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "wiki-library-{name}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn article(page_id: u64, title: &str, revision_id: u64, text: &str) -> Article {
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
        media: vec![],
        rendered_html: format!("<p>{text}</p>"),
        is_disambiguation: false,
        omitted_media: Vec::new(),
    }
}

fn custom() -> Origin {
    Origin::Custom {
        definition_id: "science".into(),
    }
}

fn official() -> Origin {
    Origin::Official {
        publisher: "test-publisher".into(),
    }
}

fn manifest(kind: PackKind, origin: Origin, lineage: &str, version: u64) -> Manifest {
    Manifest {
        pack_id: lineage.replace('/', "-"),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin,
        kind,
        lineage: lineage.into(),
        version,
        image_volumes: Vec::new(),
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "a".repeat(64),
        },
        definition_sha256: "b".repeat(64),
        license: License {
            text_spdx: "CC-BY-SA-4.0".into(),
            attribution_object: None,
        },
        counts: Counts::default(),
        objects: Vec::new(),
    }
}

fn write(manifest: &Manifest, contents: &[(String, Vec<u8>)]) -> Vec<u8> {
    let signatures = match manifest.origin {
        Origin::Official { .. } => vec![sign(manifest, &SECRET).unwrap()],
        Origin::Custom { .. } => vec![],
    };
    let mut out = Vec::new();
    write_pack(&mut out, manifest, &signatures, |object, writer| {
        let bytes = &contents.iter().find(|(p, _)| *p == object.path).unwrap().1;
        writer.write_all(bytes)
    })
    .unwrap();
    out
}

fn object(path: &str, bytes: &[u8]) -> Object {
    Object {
        path: path.into(),
        sha256: sha(bytes),
        bytes: bytes.len() as u64,
    }
}

/// An article pack: each article with the extra (redirect) titles that
/// lead to it.
struct ArticlePack {
    lineage: &'static str,
    version: u64,
    origin: Origin,
    articles: Vec<(Article, Vec<&'static str>)>,
    volumes: Vec<&'static str>,
}

impl ArticlePack {
    fn new(lineage: &'static str, articles: Vec<(Article, Vec<&'static str>)>) -> Self {
        Self {
            lineage,
            version: 1,
            origin: custom(),
            articles,
            volumes: vec![],
        }
    }

    fn parts(&self) -> (Manifest, Vec<(String, Vec<u8>)>) {
        let mut articles = self.articles.clone();
        articles.sort_by_key(|(article, _)| article.key.page_id);
        let mut shard = Vec::new();
        let mut table = RecordTable::default();
        for (article, redirects) in &articles {
            let offset = shard.len();
            append_record_frame(
                &mut shard,
                &wiki_model::PageRecord::Article(Box::new(article.clone())),
            )
            .unwrap();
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
            for name in std::iter::once(article.title.as_str()).chain(redirects.iter().copied()) {
                table.titles.push(TitleEntry {
                    normalized: wikipedia_title_key(name),
                    page_id: article.key.page_id,
                });
            }
        }
        table.titles.sort_by(|a, b| a.normalized.cmp(&b.normalized));
        let records = table.encode(shard.len() as u64).unwrap();
        let mut manifest = manifest(
            PackKind::Articles,
            self.origin.clone(),
            self.lineage,
            self.version,
        );
        manifest.counts = Counts {
            articles: table.records.len() as u64,
            titles: table.titles.len() as u64,
            images: 0,
        };
        manifest.image_volumes = self.volumes.iter().map(|v| v.to_string()).collect();
        let contents = vec![
            (ARTICLE_SHARD.to_string(), shard),
            (RECORD_TABLE.to_string(), records),
        ];
        manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
        (manifest, contents)
    }

    fn bytes(&self) -> Vec<u8> {
        let (manifest, contents) = self.parts();
        write(&manifest, &contents)
    }
}

fn png(width: u32, seed: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, seed]);
    bytes
}

fn volume_parts(
    lineage: &str,
    version: u64,
    images: &[(&str, Vec<u8>)],
) -> (Manifest, Vec<(String, Vec<u8>)>) {
    let index = encode_media_index(
        &images
            .iter()
            .map(|(mime, bytes)| PackImage {
                sha256: sha(bytes),
                mime: mime.to_string(),
                bytes: bytes.len() as u64,
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut contents = vec![(IMAGE_INDEX.to_string(), index)];
    for (_, bytes) in images {
        contents.push((format!("images/{}", sha(bytes)), bytes.clone()));
    }
    let mut manifest = manifest(PackKind::Images, custom(), lineage, version);
    manifest.counts.images = images.len() as u64;
    manifest.license.attribution_object = Some(IMAGE_INDEX.into());
    manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    (manifest, contents)
}

fn official_volume(lineage: &str, version: u64, images: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (mut manifest, contents) = volume_parts(lineage, version, images);
    manifest.origin = official();
    write(&manifest, &contents)
}

fn volume(lineage: &str, version: u64, images: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let (manifest, contents) = volume_parts(lineage, version, images);
    write(&manifest, &contents)
}

fn open(root: &Path) -> Library {
    Library::open(root, &keyring()).unwrap()
}

fn install(library: &Library, bytes: &[u8]) -> Result<super::InstalledPack, LibraryError> {
    library.install(bytes, u64::MAX, |_| true)
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn search_titles(library: &Library, query: &str) -> Vec<String> {
    library
        .search(query, 20, TermMatch::Any)
        .unwrap()
        .into_iter()
        .map(|(hit, _)| hit.title)
        .collect()
}

fn biology() -> ArticlePack {
    let mut pack = ArticlePack::new(
        "enwiki/biology/01",
        vec![
            (
                article(12, "Cell", 100, "The cell is the basic unit of life."),
                vec!["Cells"],
            ),
            (
                article(
                    40,
                    "Mitochondrion",
                    200,
                    "The mitochondrion makes energy for the cell.",
                ),
                vec!["Mitochondria", "Powerhouse of the cell"],
            ),
        ],
    );
    pack.volumes = vec!["enwiki/images/biology/01"];
    pack
}

#[test]
fn an_article_pack_and_its_volume_install_whole_and_read_back() {
    let root = temp_root("basic");
    let library = open(&root);
    let images = [("image/png", png(10, 1)), ("image/png", png(20, 2))];
    let installed = install(&library, &biology().bytes()).unwrap();
    assert_eq!(installed.kind, PackKind::Articles);
    assert_eq!(installed.articles, 2);
    assert_eq!(installed.publisher, None);
    let vol = install(&library, &volume("enwiki/images/biology/01", 1, &images)).unwrap();

    // Each pack is one file, kept as it arrived.
    assert_eq!(
        files_in(&root.join("packs")),
        vec![format!("{}.wpack", installed.digest)]
    );
    assert_eq!(
        files_in(&root.join("images")),
        vec![format!("{}.wpack", vol.digest)]
    );
    assert!(files_in(&root.join("incoming")).is_empty());
    assert_eq!(
        std::fs::read(
            root.join("packs")
                .join(format!("{}.wpack", installed.digest))
        )
        .unwrap(),
        biology().bytes()
    );

    let cell = library.article("enwiki", 12).unwrap().unwrap();
    assert_eq!(cell.title, "Cell");
    assert_eq!(library.article("enwiki", 99).unwrap(), None);
    for (title, page) in [
        ("Cell", 12),
        ("cells", 12),
        ("Mitochondria", 40),
        ("Powerhouse_of_the_cell", 40),
    ] {
        assert_eq!(
            library
                .lookup_title("enwiki", title)
                .unwrap()
                .map(|k| k.page_id),
            Some(page),
            "{title}"
        );
    }
    assert_eq!(library.lookup_title("enwiki", "Nucleus").unwrap(), None);

    assert_eq!(search_titles(&library, "energy"), vec!["Mitochondrion"]);
    // Redirect titles are searchable and lead to their article.
    assert_eq!(search_titles(&library, "powerhouse"), vec!["Mitochondrion"]);

    for (mime, bytes) in &images {
        assert_eq!(
            library.image(&sha(bytes)).unwrap(),
            Some((mime.to_string(), bytes.clone()))
        );
    }
    assert_eq!(library.image(&"c".repeat(64)).unwrap(), None);
    assert_eq!(library.image("not a digest").unwrap(), None);
}

#[test]
fn the_library_survives_being_reopened() {
    let root = temp_root("reopen");
    {
        let library = open(&root);
        install(&library, &biology().bytes()).unwrap();
    }
    let library = open(&root);
    assert_eq!(library.packs().unwrap().len(), 1);
    assert_eq!(search_titles(&library, "unit"), vec!["Cell"]);
}

/// REM-019.1: an app update meets a library in the previous format (5,
/// before the image-volume map): it is upgraded in place and every
/// installed pack stays installed, readable and searchable.
#[test]
fn a_library_in_the_previous_format_upgrades_keeping_its_packs() {
    let root = temp_root("previous-format");
    {
        let library = open(&root);
        install(&library, &biology().bytes()).unwrap();
    }
    schema::as_version_6(&root, 0);
    {
        let conn = rusqlite::Connection::open(root.join(DATABASE)).unwrap();
        conn.execute_batch(
            "DROP TABLE image_volume_of; DELETE FROM search_meta WHERE key='verified';",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 5).unwrap();
    }
    let library = open(&root);
    assert_eq!(library.packs().unwrap().len(), 1);
    assert_eq!(search_titles(&library, "unit"), vec!["Cell"]);
    drop(library);
    let conn = rusqlite::Connection::open(root.join(DATABASE)).unwrap();
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    let has_map: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='image_volume_of')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(has_map, "the upgrade adds the image-volume map");
}

/// REM-009.5: a committed change must be on the disk, not only handed to
/// it. `fullfsync` matters on macOS, where a plain fsync leaves writes in
/// the drive's cache; other platforms ignore it.
#[test]
fn commits_are_flushed_through_to_the_disk() {
    let root = temp_root("durability");
    let library = open(&root);
    let conn = super::lock(&library.conn);
    let pragma = |name: &str| -> String {
        conn.query_row(&format!("PRAGMA {name}"), [], |row| {
            row.get::<_, rusqlite::types::Value>(0)
        })
        .map(|value| match value {
            rusqlite::types::Value::Text(text) => text,
            rusqlite::types::Value::Integer(number) => number.to_string(),
            other => panic!("{name}: {other:?}"),
        })
        .unwrap()
    };
    assert_eq!(pragma("journal_mode"), "wal");
    assert_eq!(pragma("synchronous"), "2", "FULL");
    assert_eq!(pragma("fullfsync"), "1");
    drop(conn);
    drop(library);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_same_pack_is_not_installed_twice() {
    let root = temp_root("twice");
    let library = open(&root);
    let bytes = biology().bytes();
    install(&library, &bytes).unwrap();
    assert!(library.is_installed(bytes.as_slice(), u64::MAX).unwrap());
    assert!(matches!(
        install(&library, &bytes),
        Err(LibraryError::AlreadyInstalled)
    ));
    assert!(files_in(&root.join("incoming")).is_empty());
}

#[test]
fn a_rebuilt_pack_with_the_same_name_is_a_different_pack() {
    let root = temp_root("rebuilt");
    let library = open(&root);
    let biology = || {
        let mut pack = biology();
        pack.origin = official();
        pack
    };
    install(&library, &biology().bytes()).unwrap();
    let mut rebuilt = biology();
    rebuilt.version = 2;
    rebuilt.articles[0].0 = article(12, "Cell", 101, "The cell, revised.");
    assert!(!library
        .is_installed(rebuilt.bytes().as_slice(), u64::MAX)
        .unwrap());
    install(&library, &rebuilt.bytes()).unwrap();
    // The publisher's new version replaced the old one.
    let packs = library.packs().unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].version, 2);
    assert_eq!(files_in(&root.join("packs")).len(), 1);
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        101
    );
    assert_eq!(search_titles(&library, "revised"), vec!["Cell"]);
    assert!(search_titles(&library, "basic").is_empty());
    // The old version cannot come back over the new one.
    assert!(library
        .is_installed(biology().bytes().as_slice(), u64::MAX)
        .unwrap());
    assert!(matches!(
        install(&library, &biology().bytes()),
        Err(LibraryError::Superseded { installed: 2 })
    ));
}

#[test]
fn a_damaged_or_declined_pack_leaves_nothing_behind() {
    let root = temp_root("damaged");
    let library = open(&root);
    let bytes = biology().bytes();
    for at in [bytes.len() / 2, bytes.len() - 1] {
        let mut damaged = bytes.clone();
        damaged[at] ^= 1;
        assert!(install(&library, &damaged).is_err(), "damage at {at}");
    }
    assert!(install(&library, &bytes[..bytes.len() - 3]).is_err());
    assert!(matches!(
        library.install(bytes.as_slice(), u64::MAX, |_| false),
        Err(LibraryError::Declined)
    ));
    assert!(library.packs().unwrap().is_empty());
    for dir in ["packs", "images", "incoming"] {
        assert!(files_in(&root.join(dir)).is_empty(), "{dir}");
    }
    assert!(search_titles(&library, "cell").is_empty());
    install(&library, &bytes).unwrap();
}

#[test]
fn an_article_that_disagrees_with_its_record_is_refused() {
    let root = temp_root("mismatch");
    let library = open(&root);
    let pack = biology();
    let (mut manifest, mut contents) = pack.parts();
    // Rename an article in the record table only.
    let shard_len = contents[0].1.len() as u64;
    let mut table = RecordTable::decode(&contents[1].1, shard_len).unwrap();
    table.records[0].title = "Cellule".into();
    contents[1].1 = table.encode(shard_len).unwrap();
    manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    let error = install(&library, &write(&manifest, &contents)).unwrap_err();
    assert!(
        matches!(error, LibraryError::ArticleMismatch(_)),
        "{error:?}"
    );
    assert!(library.packs().unwrap().is_empty());
    assert!(files_in(&root.join("packs")).is_empty());
}

#[test]
fn an_image_that_is_not_its_declared_type_is_refused() {
    let root = temp_root("spoofed");
    let library = open(&root);
    let fake = b"\xff\xd8\xff\xe0 not really a png".to_vec();
    let error = install(
        &library,
        &volume("enwiki/images/biology/01", 1, &[("image/png", fake)]),
    )
    .unwrap_err();
    assert!(matches!(error, LibraryError::BadImage(_)), "{error:?}");
    assert!(library.packs().unwrap().is_empty());
    assert!(files_in(&root.join("images")).is_empty());
}

#[test]
fn leftovers_of_an_interrupted_install_or_removal_are_cleared_on_open() {
    let root = temp_root("leftovers");
    let digest = {
        let library = open(&root);
        install(&library, &biology().bytes()).unwrap().digest
    };
    // A copy cut off mid-install, and a file renamed into place whose
    // commit never happened.
    std::fs::write(root.join("incoming").join("123-456.part"), b"partial").unwrap();
    let orphan = format!("{}.wpack", "d".repeat(64));
    std::fs::write(root.join("packs").join(&orphan), b"orphan").unwrap();
    let library = open(&root);
    assert!(files_in(&root.join("incoming")).is_empty());
    assert_eq!(
        files_in(&root.join("packs")),
        vec![format!("{digest}.wpack")]
    );
    assert_eq!(library.packs().unwrap().len(), 1);
}

#[test]
fn a_pack_whose_file_went_missing_is_marked_unavailable_not_forgotten() {
    let root = temp_root("missing");
    let digest = {
        let library = open(&root);
        install(&library, &biology().bytes()).unwrap().digest
    };
    std::fs::remove_file(root.join("packs").join(format!("{digest}.wpack"))).unwrap();
    let library = open(&root);
    let packs = library.packs().unwrap();
    assert_eq!(packs.len(), 1);
    assert!(!packs[0].available);
    // A missing file cannot be checked; it is not reported as verified.
    assert_eq!(packs[0].trust, super::InstalledTrust::Unchecked);
    assert_eq!(library.article("enwiki", 12).unwrap(), None);
}

#[test]
fn damage_to_a_stored_pack_is_caught_when_read() {
    let root = temp_root("stored-damage");
    let library = open(&root);
    let image = png(30, 3);
    let vol = install(
        &library,
        &volume(
            "enwiki/images/biology/01",
            1,
            &[("image/png", image.clone())],
        ),
    )
    .unwrap();
    let articles = install(&library, &biology().bytes()).unwrap();
    // The last byte of the volume is the image; in the article pack the
    // shard's last byte comes just before the record table.
    let records = biology().parts().1[1].1.len();
    for (dir, digest, from_end) in [
        ("images", &vol.digest, 1),
        ("packs", &articles.digest, records + 1),
    ] {
        let path = root.join(dir).join(format!("{digest}.wpack"));
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.len() - from_end;
        bytes[at] ^= 1;
        std::fs::write(&path, bytes).unwrap();
    }
    assert!(matches!(
        library.image(&sha(&image)),
        Err(LibraryError::Corrupt(_))
    ));
    // The last article frame (page 40) holds the shard's last byte.
    assert!(library.article("enwiki", 40).is_err());
    let failed = library
        .verify_files()
        .unwrap()
        .into_iter()
        .filter(|(_, outcome)| outcome.is_err())
        .count();
    assert_eq!(failed, 2);
}

#[test]
fn one_copy_of_an_article_is_searchable_and_the_next_takes_over_when_it_goes() {
    let root = temp_root("copies");
    let library = open(&root);
    let older = ArticlePack::new(
        "enwiki/biology/01",
        vec![(article(12, "Cell", 100, "An older cell text."), vec![])],
    );
    let newer = ArticlePack::new(
        "enwiki/cells/01",
        vec![(article(12, "Cell", 150, "A newer cell text."), vec![])],
    );
    install(&library, &newer.bytes()).unwrap();
    let old = install(&library, &older.bytes()).unwrap();
    // The higher revision wins, whichever was installed first.
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        150
    );
    assert_eq!(search_titles(&library, "cell"), vec!["Cell"]);
    assert!(search_titles(&library, "older").is_empty());

    let newest = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|p| p.lineage == "enwiki/cells/01")
        .unwrap();
    library.remove(&newest.digest).unwrap();
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        100
    );
    assert_eq!(search_titles(&library, "older"), vec!["Cell"]);
    library.remove(&old.digest).unwrap();
    assert!(search_titles(&library, "cell").is_empty());
    assert!(files_in(&root.join("packs")).is_empty());
}

/// REM-008.4: two article packs holding the same article, each with its own
/// image volume, the volumes holding one image in common, and a save of the
/// shared article with that image. The packs are removed in either order:
/// whatever the other pack or the save still holds reads, a volume goes only
/// once its pack has, and the last owner's removal leaves no file.
#[test]
fn removing_overlapping_packs_in_either_order_keeps_what_another_owner_holds() {
    let (shared, one_only, two_only) = (png(4, 1), png(5, 2), png(6, 3));
    let cell = article(12, "Cell", 100, "A cell is the basic unit of life.");
    for first in [0, 1] {
        let root = temp_root("overlap");
        let library = open(&root);
        let volumes = [
            ("enwiki/images/one/01", &one_only),
            ("enwiki/images/two/01", &two_only),
        ]
        .map(|(lineage, own)| {
            let images = [("image/png", shared.clone()), ("image/png", own.clone())];
            install(&library, &volume(lineage, 1, &images)).unwrap()
        });
        let packs = [
            (
                "enwiki/one/01",
                0,
                article(13, "Amoeba", 1, "An amoeba crawls."),
            ),
            (
                "enwiki/two/01",
                1,
                article(14, "Bacterium", 1, "A bacterium divides."),
            ),
        ]
        .map(|(lineage, n, own)| {
            let mut pack = ArticlePack::new(lineage, vec![(cell.clone(), vec![]), (own, vec![])]);
            pack.volumes = vec![["enwiki/images/one/01", "enwiki/images/two/01"][n]];
            install(&library, &pack.bytes()).unwrap()
        });
        let saved = saved_with(12, "Cell", 100, &[&shared]);
        save(&library, &root, &saved, &[&shared], 1);
        let titles = ["Amoeba", "Bacterium"];
        let second = 1 - first;

        assert!(matches!(
            library.remove(&volumes[first].digest),
            Err(LibraryError::VolumeInUse(_))
        ));
        library.remove(&packs[first].digest).unwrap();
        library.remove(&volumes[first].digest).unwrap();
        drop(library);
        let library = open(&root);
        assert_eq!(library.article("enwiki", 12).unwrap().unwrap(), cell);
        assert_eq!(search_titles(&library, "basic unit"), vec!["Cell"]);
        assert!(search_titles(&library, titles[first]).is_empty());
        assert_eq!(
            search_titles(&library, titles[second]),
            vec![titles[second]]
        );
        assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
        let own = [&one_only, &two_only];
        assert_eq!(library.image(&sha(own[first])).unwrap(), None);
        assert_eq!(
            library.image(&sha(own[second])).unwrap().unwrap().1,
            *own[second]
        );

        library.remove(&packs[second].digest).unwrap();
        library.remove(&volumes[second].digest).unwrap();
        // Only the save is left, with the article and the shared image.
        assert!(library.article("enwiki", 12).unwrap().is_none());
        assert_eq!(
            library.open_saved_article(&key(12)).unwrap().unwrap(),
            saved
        );
        assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
        assert!(library.remove_saved_article(&key(12)).unwrap());
        assert_eq!(library.image(&sha(&shared)).unwrap(), None);
        assert!(files_in(&root.join("packs")).is_empty());
        assert!(files_in(&root.join("images")).is_empty());
        assert!(saved_files(&root).is_empty());
        drop(library);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn search_ranks_the_whole_library_with_one_set_of_statistics() {
    let root = temp_root("ranking");
    let library = open(&root);
    // "enzyme" is common in one pack and rare in the other. Per-pack BM25
    // would favour the pack where it is rare; one index ranks the article
    // that is mostly about enzymes first.
    let mut filler = Vec::new();
    for page in 100..140 {
        filler.push((
            article(
                page,
                &format!("Protein {page}"),
                1,
                "An enzyme protein with an enzyme site.",
            ),
            vec![],
        ));
    }
    filler.push((
        article(10, "Enzyme", 1, "Enzyme enzyme enzyme catalysis enzyme."),
        vec![],
    ));
    install(
        &library,
        &ArticlePack::new("enwiki/biology/01", filler).bytes(),
    )
    .unwrap();
    install(
        &library,
        &ArticlePack::new(
            "enwiki/chemistry/01",
            vec![(
                article(
                    500,
                    "Kinetics",
                    1,
                    "Rates of reaction, once with an enzyme.",
                ),
                vec![],
            )],
        )
        .bytes(),
    )
    .unwrap();
    let titles = search_titles(&library, "enzyme");
    assert_eq!(titles.first().map(String::as_str), Some("Enzyme"));
    assert_eq!(titles.len(), 20);
}

#[test]
fn a_volume_in_use_is_kept_until_its_articles_go() {
    let root = temp_root("in-use");
    let library = open(&root);
    let vol = install(
        &library,
        &volume("enwiki/images/biology/01", 1, &[("image/png", png(4, 4))]),
    )
    .unwrap();
    let articles = install(&library, &biology().bytes()).unwrap();
    assert!(matches!(
        library.remove(&vol.digest),
        Err(LibraryError::VolumeInUse(_))
    ));
    library.remove(&articles.digest).unwrap();
    library.remove(&vol.digest).unwrap();
    assert!(library.packs().unwrap().is_empty());
    assert!(files_in(&root.join("images")).is_empty());
}

#[test]
fn a_newer_volume_replaces_the_older_one() {
    let root = temp_root("volume-update");
    let library = open(&root);
    let first = png(5, 5);
    let second = png(6, 6);
    let mut articles = biology();
    articles.origin = official();
    install(&library, &articles.bytes()).unwrap();
    install(
        &library,
        &official_volume(
            "enwiki/images/biology/01",
            1,
            &[("image/png", first.clone())],
        ),
    )
    .unwrap();
    install(
        &library,
        &official_volume(
            "enwiki/images/biology/01",
            2,
            &[("image/png", first.clone()), ("image/png", second.clone())],
        ),
    )
    .unwrap();
    assert_eq!(files_in(&root.join("images")).len(), 1);
    assert!(library.image(&sha(&first)).unwrap().is_some());
    assert!(library.image(&sha(&second)).unwrap().is_some());
}

#[test]
fn an_official_pack_is_trusted_and_an_unsigned_one_refused() {
    let root = temp_root("official");
    let library = open(&root);
    let mut pack = biology();
    pack.origin = official();
    let mut seen = None;
    let installed = library
        .install(pack.bytes().as_slice(), u64::MAX, |summary| {
            seen = Some(summary.trust.clone());
            true
        })
        .unwrap();
    assert!(matches!(
        seen,
        Some(Trust::Official {
            publisher: "test-publisher",
            ..
        })
    ));
    assert_eq!(installed.publisher.as_deref(), Some("test-publisher"));

    // The same pack with its signature block emptied.
    let root = temp_root("unsigned");
    let library = open(&root);
    let (manifest, contents) = pack.parts();
    let mut unsigned = Vec::new();
    write_pack(&mut unsigned, &manifest, &[], |object, writer| {
        writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
    })
    .unwrap();
    assert!(matches!(
        install(&library, &unsigned),
        Err(LibraryError::Signature(_))
    ));
    assert!(library.packs().unwrap().is_empty());
}

#[test]
fn a_superseded_version_left_by_an_interrupted_install_is_removed_on_open() {
    let root = temp_root("superseded-left");
    let biology = || {
        let mut pack = biology();
        pack.origin = official();
        pack
    };
    let mut newer = biology();
    newer.version = 2;
    newer.articles[0].0 = article(12, "Cell", 101, "The cell, revised.");
    {
        let library = open(&root);
        install(&library, &newer.bytes()).unwrap();
    }
    // Recreate what an install of version 2 leaves if the app dies after
    // its commit but before version 1 is removed: version 1's file and its
    // pack row are still there.
    {
        let scratch = temp_root("superseded-scratch");
        let other = open(&scratch);
        let old = install(&other, &biology().bytes()).unwrap();
        drop(other);
        std::fs::copy(
            scratch.join("packs").join(format!("{}.wpack", old.digest)),
            root.join("packs").join(format!("{}.wpack", old.digest)),
        )
        .unwrap();
        let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
        conn.execute(
            "INSERT INTO packs (digest,kind,pack_id,project,snapshot,lineage,version,
                                publisher,articles,images,bytes,image_volumes,text_license,
                                state,authority)
             VALUES (?1,'articles','enwiki-biology-01','enwiki','20261101',
                     'enwiki/biology/01',1,'test-publisher',2,0,1,'','CC-BY-SA-4.0','ready',
                     'official:test-publisher')",
            [&old.digest],
        )
        .unwrap();
    }
    let library = open(&root);
    let packs = library.packs().unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].version, 2);
    assert_eq!(files_in(&root.join("packs")).len(), 1);
}

/// REM-021.6: a replacement is published before the version it replaces is
/// removed (two transactions), so a listing in between must not count the
/// pack twice. On the A54 the pack screen said 50 packs during a 49-pack
/// update.
#[test]
fn a_pack_being_replaced_is_listed_once() {
    let root = temp_root("listed-once");
    let library = open(&root);
    let mut pack = biology();
    pack.origin = official();
    let old = install(&library, &pack.bytes()).unwrap();
    // The library as it stands between the two transactions: both ready.
    super::lock(&library.conn)
        .execute(
            "INSERT INTO packs (digest,kind,pack_id,project,snapshot,lineage,version,
                                publisher,articles,images,bytes,image_volumes,text_license,
                                state,authority)
             SELECT ?1,kind,pack_id,project,snapshot,lineage,version+1,publisher,articles,
                    images,bytes,image_volumes,text_license,state,authority
             FROM packs WHERE digest=?2",
            [&"f".repeat(64), &old.digest],
        )
        .unwrap();
    let packs = library.packs().unwrap();
    assert_eq!(packs.len(), 1, "{packs:?}");
    assert_eq!(packs[0].digest, "f".repeat(64));
}

#[test]
fn an_article_names_its_pack_and_licence_and_a_pack_lists_its_credits() {
    let root = temp_root("credits");
    let library = open(&root);
    let mut cell = article(12, "Cell", 100, "The cell.");
    let asset = |url: &str, creator: &str| wiki_model::MediaAsset {
        source_url: url.into(),
        mime_type: "image/png".into(),
        sha256: Some("a".repeat(64)),
        license: "CC BY 4.0".into(),
        creator: creator.into(),
        attribution: format!("{creator}, CC BY 4.0"),
        is_av_preview: false,
        derivation: None,
    };
    cell.media = vec![
        asset("https://commons.wikimedia.org/wiki/File:Cell.png", "Ann"),
        asset("https://commons.wikimedia.org/wiki/File:Cell.png", "Ann"),
        asset(
            "https://commons.wikimedia.org/wiki/File:Nucleus.png",
            "Bo\u{7}b",
        ),
    ];
    let installed = install(
        &library,
        &ArticlePack::new("enwiki/biology/01", vec![(cell, vec![])]).bytes(),
    )
    .unwrap();
    assert_eq!(installed.text_license, "CC-BY-SA-4.0");
    let found = library.article_with_source("enwiki", 12).unwrap().unwrap();
    assert_eq!(found.pack, installed.digest);
    assert_eq!(found.text_license, "CC-BY-SA-4.0");

    let credits = library.media_credits(&installed.digest, 10).unwrap();
    assert!(!credits.truncated);
    let creators: Vec<_> = credits.credits.iter().map(|c| c.creator.as_str()).collect();
    assert_eq!(creators, vec!["Ann", "Bob"]);
    let one = library.media_credits(&installed.digest, 1).unwrap();
    assert!(one.truncated);
    assert_eq!(one.credits.len(), 1);

    let mut titles = Vec::new();
    library
        .visit_articles(&installed.digest, |article| {
            titles.push(article.title);
            Ok::<(), LibraryError>(())
        })
        .unwrap();
    assert_eq!(titles, vec!["Cell"]);
}

/// Hands out `open` bytes, then waits for the test before the rest.
struct GatedReader {
    bytes: Vec<u8>,
    at: usize,
    open: usize,
    reached: Option<std::sync::mpsc::Sender<()>>,
    release: std::sync::mpsc::Receiver<()>,
}

impl std::io::Read for GatedReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.open {
            if let Some(reached) = self.reached.take() {
                reached.send(()).unwrap();
                self.release.recv().unwrap();
            }
        }
        let end = if self.at < self.open {
            self.open
        } else {
            self.bytes.len()
        };
        let count = buffer.len().min(end - self.at);
        buffer[..count].copy_from_slice(&self.bytes[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

#[test]
fn the_library_can_be_read_while_a_pack_installs() {
    fn shares<T: Send + Sync>(_: &T) {}
    let root = temp_root("concurrent");
    let library = open(&root);
    shares(&library);
    install(&library, &biology().bytes()).unwrap();
    let physics = ArticlePack::new(
        "enwiki/physics/01",
        vec![(
            article(77, "Force", 300, "A force is a push or a pull."),
            vec![],
        )],
    )
    .bytes();
    let (reached_tx, reached) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let gated = GatedReader {
        open: physics.len() / 2,
        bytes: physics,
        at: 0,
        reached: Some(reached_tx),
        release: release_rx,
    };
    std::thread::scope(|scope| {
        // Owned here, so a failed assertion still lets the install finish.
        let release = release;
        let installing = scope.spawn(|| library.install(gated, u64::MAX, |_| true));
        reached.recv().unwrap();
        // Mid-install: everything installed reads, the new pack is unseen.
        assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
        assert!(search_titles(&library, "force").is_empty());
        assert_eq!(library.packs().unwrap().len(), 1);
        assert!(library.article("enwiki", 77).unwrap().is_none());
        release.send(()).unwrap();
        installing.join().unwrap().unwrap();
    });
    assert_eq!(search_titles(&library, "force"), vec!["Force"]);
    assert_eq!(library.packs().unwrap().len(), 2);
}

#[test]
fn an_install_a_crash_interrupted_is_discarded_on_open() {
    let root = temp_root("crash");
    let library = open(&root);
    let installed = install(&library, &biology().bytes()).unwrap();
    drop(library);
    // As if the process died after the file was put in place but before
    // the pack was published.
    let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
    conn.execute(
        "UPDATE packs SET state='staging' WHERE digest=?1",
        [&installed.digest],
    )
    .unwrap();
    drop(conn);
    let library = open(&root);
    assert!(library.packs().unwrap().is_empty());
    assert!(search_titles(&library, "cell").is_empty());
    assert!(files_in(&root.join("packs")).is_empty());
    let rows: (i64, i64) = super::lock(&library.conn)
        .query_row(
            "SELECT (SELECT count(*) FROM articles), (SELECT count(*) FROM article_fts)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(rows, (0, 0));
    // And it installs again cleanly.
    install(&library, &biology().bytes()).unwrap();
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
}

#[test]
fn a_pack_whose_file_goes_missing_gives_way_to_another_copy() {
    let root = temp_root("missing");
    let library = open(&root);
    let old = install(&library, &biology().bytes()).unwrap();
    let newer = ArticlePack::new(
        "enwiki/cells/01",
        vec![(article(12, "Cell", 150, "The cell, newer copy."), vec![])],
    );
    let new = install(&library, &newer.bytes()).unwrap();
    assert_eq!(search_titles(&library, "newer"), vec!["Cell"]);
    assert!(search_titles(&library, "basic").is_empty());
    drop(library);

    let path = root.join("packs").join(format!("{}.wpack", new.digest));
    let moved = root.join("aside.wpack");
    std::fs::rename(&path, &moved).unwrap();
    let library = open(&root);
    let listed = library.pack(&new.digest).unwrap().unwrap();
    assert!(!listed.available);
    // The other copy is found and read instead.
    assert!(search_titles(&library, "newer").is_empty());
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
    let found = library.article_with_source("enwiki", 12).unwrap().unwrap();
    assert_eq!(found.pack, old.digest);
    drop(library);

    std::fs::rename(&moved, &path).unwrap();
    let library = open(&root);
    assert!(library.pack(&new.digest).unwrap().unwrap().available);
    assert_eq!(search_titles(&library, "newer"), vec!["Cell"]);
    assert!(search_titles(&library, "basic").is_empty());
}

#[test]
fn a_pack_file_is_moved_into_the_library_and_left_alone_if_refused() {
    let root = temp_root("adopt");
    let library = open(&root);
    let downloads = root.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();

    let bytes = biology().bytes();
    let damaged = downloads.join("damaged.wpack");
    let mut broken = bytes.clone();
    let last = broken.len() - 1;
    broken[last] ^= 1;
    std::fs::write(&damaged, &broken).unwrap();
    assert!(library.install_file(&damaged, u64::MAX, |_| true).is_err());
    assert_eq!(std::fs::read(&damaged).unwrap(), broken);

    let declined = downloads.join("declined.wpack");
    std::fs::write(&declined, &bytes).unwrap();
    assert!(matches!(
        library.install_file(&declined, u64::MAX, |_| false),
        Err(LibraryError::Declined)
    ));
    assert!(declined.exists());

    let installed = library.install_file(&declined, u64::MAX, |_| true).unwrap();
    // Moved where the library can tell it shares the file system (Unix);
    // elsewhere it is copied and the caller removes its own file.
    assert_eq!(declined.exists(), !cfg!(unix));
    assert_eq!(
        std::fs::read(
            root.join("packs")
                .join(format!("{}.wpack", installed.digest))
        )
        .unwrap(),
        bytes
    );
    assert!(files_in(&root.join("incoming")).is_empty());
    assert_eq!(search_titles(&library, "basic"), vec!["Cell"]);
}

#[test]
fn a_pack_with_an_article_too_complex_to_display_is_refused() {
    let root = temp_root("complex");
    let library = open(&root);
    let mut deep = article(5, "Deep", 1, "Nested.");
    deep.rendered_html = "<div>".repeat(10_000);
    let pack = ArticlePack::new("enwiki/deep/01", vec![(deep, vec![])]);
    assert!(matches!(
        install(&library, &pack.bytes()),
        Err(LibraryError::ArticleTooComplex(title)) if title == "Deep"
    ));
    assert!(library.packs().unwrap().is_empty());
    assert!(files_in(&root.join("packs")).is_empty());
}

/// UPD-004 / REM-019.1: a library a later app version wrote is named as
/// such, never called damaged, and is left exactly as it was.
#[test]
fn a_library_from_a_newer_app_is_named_and_left_untouched() {
    let root = temp_root("newer-library");
    drop(Library::open(&root, &keyring()).unwrap());
    let newer = SCHEMA_VERSION + 1;
    let database = root.join(DATABASE);
    rusqlite::Connection::open(&database)
        .unwrap()
        .pragma_update(None, "user_version", newer)
        .unwrap();
    let before = std::fs::read(&database).unwrap();
    match Library::open(&root, &keyring()) {
        Err(LibraryError::NewerLibrary { version }) => assert_eq!(version, newer),
        Err(other) => panic!("expected NewerLibrary, got {other}"),
        Ok(_) => panic!("a newer library opened"),
    }
    assert_eq!(
        std::fs::read(&database).unwrap(),
        before,
        "nothing was changed"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_library_directory_or_database_is_refused_and_never_followed() {
    use std::os::unix::fs::symlink;
    for name in ["packs", "images", "incoming", "library.sqlite"] {
        let root = temp_root("symlinked");
        let elsewhere = temp_root("elsewhere");
        symlink(&elsewhere, root.join(name)).unwrap();
        assert!(
            matches!(
                Library::open(&root, &keyring()),
                Err(LibraryError::UnsafeDirectory(path)) if path == root.join(name)
            ),
            "{name}"
        );
        assert!(
            files_in(&elsewhere).is_empty(),
            "{name}: nothing written through"
        );
    }
    let real = temp_root("real-root");
    let link = real.with_extension("link");
    symlink(&real, &link).unwrap();
    assert!(matches!(
        Library::open(&link, &keyring()),
        Err(LibraryError::UnsafeDirectory(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_symlink_planted_where_a_pack_will_go_is_replaced_not_written_through() {
    use std::os::unix::fs::symlink;
    let root = temp_root("planted");
    let library = open(&root);
    let bytes = biology().bytes();
    let digest = {
        let header =
            wiki_pack_format::v2::container::read_header(&mut bytes.as_slice(), u64::MAX).unwrap();
        header.digest_hex()
    };
    let target = temp_root("planted-target").join("victim");
    std::fs::write(&target, b"keep me").unwrap();
    symlink(&target, root.join("packs").join(format!("{digest}.wpack"))).unwrap();
    install(&library, &bytes).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"keep me");
    let placed = root.join("packs").join(format!("{digest}.wpack"));
    assert!(!std::fs::symlink_metadata(&placed).unwrap().is_symlink());
    assert_eq!(std::fs::read(&placed).unwrap(), bytes);
}

/// An official article pack (signed by `signers`, in order) and a custom
/// image volume it uses.
fn official_biology(signers: &[[u8; 32]]) -> (Vec<u8>, Vec<u8>) {
    let mut pack = biology();
    pack.origin = official();
    let (manifest, contents) = pack.parts();
    let signatures: Vec<_> = signers
        .iter()
        .map(|key| sign(&manifest, key).unwrap())
        .collect();
    let mut bytes = Vec::new();
    write_pack(&mut bytes, &manifest, &signatures, |object, writer| {
        writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
    })
    .unwrap();
    let images = volume("enwiki/images/biology/01", 1, &[("image/png", png(30, 3))]);
    (bytes, images)
}

fn trust_of(library: &Library, lineage: &str) -> (InstalledTrust, bool, Option<String>) {
    let pack = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.lineage == lineage)
        .unwrap();
    (pack.trust, pack.available, pack.key_id)
}

fn key_hex(secret: &[u8; 32]) -> String {
    let key = wiki_pack_format::signature::public_key(secret);
    wiki_pack_format::signature::hex(&wiki_pack_format::signature::key_id(&key))
}

/// REM-003: trust is decided again from every header when the library
/// opens. An official pack whose key was revoked, unpinned, retired before
/// its snapshot or given to another publisher fails: its file and rows are
/// kept, but nothing of it is read or searched, and full validation fails
/// it. The custom volume is unaffected. Trusted again, it reads again.
#[test]
fn installed_trust_is_decided_again_under_each_keyring() {
    let root = temp_root("reverify");
    let (articles, images) = official_biology(&[SECRET]);
    let digest = {
        let library = open(&root);
        install(&library, &images).unwrap();
        install(&library, &articles).unwrap().digest
    };
    let pinned = keyring()[0].clone();
    let cases = [
        (
            "revoked",
            vec![TrustedKey {
                revoked: true,
                ..pinned.clone()
            }],
        ),
        ("unpinned", vec![]),
        (
            "retired before the snapshot",
            vec![TrustedKey {
                valid_until: Some("20261031"),
                ..pinned.clone()
            }],
        ),
        (
            "not valid yet",
            vec![TrustedKey {
                valid_from: "20261201",
                ..pinned.clone()
            }],
        ),
        (
            "another publisher's key",
            vec![TrustedKey {
                publisher: "other-publisher",
                ..pinned.clone()
            }],
        ),
    ];
    for (case, keys) in &cases {
        let library = Library::open(&root, keys).unwrap();
        let (trust, available, _) = trust_of(&library, "enwiki/biology/01");
        assert_eq!(trust, InstalledTrust::Failed, "{case}");
        assert!(!available, "{case}");
        assert_eq!(library.article("enwiki", 12).unwrap(), None, "{case}");
        assert!(
            library.lookup_title("enwiki", "Cells").unwrap().is_none(),
            "{case}"
        );
        assert!(search_titles(&library, "cell").is_empty(), "{case}");
        let (volume_trust, volume_available, _) = trust_of(&library, "enwiki/images/biology/01");
        assert_eq!(volume_trust, InstalledTrust::Custom, "{case}");
        assert!(volume_available, "{case}");
        let checks = library.verify_files().unwrap();
        for (pack, outcome) in &checks {
            if *pack == digest {
                assert!(matches!(outcome, Err(LibraryError::Signature(_))), "{case}");
            } else {
                assert!(outcome.is_ok(), "{case}");
            }
        }
        assert!(root.join("packs").join(format!("{digest}.wpack")).is_file());
    }
    let library = open(&root);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01"),
        (
            InstalledTrust::VerifiedPublisher,
            true,
            Some(key_hex(&SECRET))
        )
    );
    assert!(library.article("enwiki", 12).unwrap().is_some());
    assert_eq!(search_titles(&library, "cell")[0], "Cell");
    assert!(library
        .verify_files()
        .unwrap()
        .iter()
        .all(|(_, outcome)| outcome.is_ok()));
}

/// Signatures are outside the pack digest. Replacing a stored pack's
/// signature with one by an unpinned key keeps its digest, so only
/// verifying again catches it; a changed manifest is a different digest.
#[test]
fn changed_signature_or_header_bytes_cannot_keep_a_verified_decision() {
    let root = temp_root("resigned");
    let (articles, images) = official_biology(&[SECRET]);
    let digest = {
        let library = open(&root);
        install(&library, &images).unwrap();
        install(&library, &articles).unwrap().digest
    };
    let path = root.join("packs").join(format!("{digest}.wpack"));
    let (forged, _) = official_biology(&[[9; 32]]);
    assert_eq!(forged.len(), articles.len());
    std::fs::write(&path, &forged).unwrap();
    let library = open(&root);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01").0,
        InstalledTrust::Failed
    );
    assert_eq!(library.article("enwiki", 12).unwrap(), None);
    drop(library);

    // A different manifest in the same file name.
    let mut other = biology();
    other.origin = official();
    other.version = 2;
    std::fs::write(&path, other.bytes()).unwrap();
    let library = open(&root);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01").0,
        InstalledTrust::Failed
    );
    drop(library);

    // The original bytes back: verified again.
    std::fs::write(&path, &articles).unwrap();
    let library = open(&root);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01").0,
        InstalledTrust::VerifiedPublisher
    );
}

/// A pack may carry several signatures; any valid one by a pinned key
/// verifies it. When the publisher rotates keys, packs signed by both keep
/// verifying after the old key is unpinned, through the new key.
#[test]
fn several_signatures_and_a_key_rotation_keep_a_pack_verified() {
    const NEW: [u8; 32] = [11; 32];
    let root = temp_root("rotation");
    let (articles, images) = official_biology(&[[9; 32], SECRET, NEW]);
    {
        let library = open(&root);
        install(&library, &images).unwrap();
        let installed = install(&library, &articles).unwrap();
        assert_eq!(installed.trust, InstalledTrust::VerifiedPublisher);
        assert_eq!(installed.key_id, Some(key_hex(&SECRET)));
    }
    let new_key = TrustedKey {
        public_key: wiki_pack_format::signature::public_key(&NEW),
        ..keyring()[0].clone()
    };
    let retired = TrustedKey {
        revoked: true,
        ..keyring()[0].clone()
    };
    for keys in [vec![new_key.clone()], vec![retired, new_key]] {
        let library = Library::open(&root, &keys).unwrap();
        assert_eq!(
            trust_of(&library, "enwiki/biology/01"),
            (InstalledTrust::VerifiedPublisher, true, Some(key_hex(&NEW)))
        );
        assert!(library.article("enwiki", 12).unwrap().is_some());
    }
}

/// A library made before trust was re-checked (schema 1, whose packs
/// table did not allow the `untrusted` state) keeps every pack and row,
/// and can then record a failed pack.
#[test]
fn a_schema_1_library_is_migrated_keeping_its_packs() {
    let root = temp_root("schema-1");
    let (articles, images) = official_biology(&[SECRET]);
    {
        let library = open(&root);
        install(&library, &images).unwrap();
        install(&library, &articles).unwrap();
    }
    schema::as_version_6(&root, 0);
    {
        let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys=OFF;
             BEGIN;
             CREATE TABLE packs_v1 (
               digest TEXT PRIMARY KEY,
               kind TEXT NOT NULL CHECK (kind IN ('articles','images')),
               pack_id TEXT NOT NULL, project TEXT NOT NULL, snapshot TEXT NOT NULL,
               lineage TEXT NOT NULL, version INTEGER NOT NULL, publisher TEXT, key_id TEXT,
               articles INTEGER NOT NULL, images INTEGER NOT NULL, bytes INTEGER NOT NULL,
               image_volumes TEXT NOT NULL, text_license TEXT NOT NULL,
               state TEXT NOT NULL CHECK (state IN ('staging','ready','missing')),
               UNIQUE (lineage, version)
             );
             INSERT INTO packs_v1 SELECT digest,kind,pack_id,project,snapshot,lineage,version,
               publisher,key_id,articles,images,bytes,image_volumes,text_license,state
               FROM packs;
             DROP TABLE packs;
             ALTER TABLE packs_v1 RENAME TO packs;
             PRAGMA user_version=1;
             COMMIT;",
        )
        .unwrap();
        let refused = conn.execute("UPDATE packs SET state='untrusted'", []);
        assert!(refused.is_err(), "the schema 1 table refuses the new state");
    }
    let library = Library::open(&root, &[]).unwrap();
    assert_eq!(library.packs().unwrap().len(), 2);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01").0,
        InstalledTrust::Failed
    );
    drop(library);
    let library = open(&root);
    assert_eq!(
        trust_of(&library, "enwiki/biology/01").0,
        InstalledTrust::VerifiedPublisher
    );
    assert!(library.article("enwiki", 12).unwrap().is_some());
    assert_eq!(search_titles(&library, "mitochondria")[0], "Mitochondrion");
    drop(library);
    let version: i64 = rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    // Schema 5 added the saved store (REM-008), 6 the image-volume map
    // (REM-014), 8 the integer pack keys (REM-021.4).
    assert_eq!(version, SCHEMA_VERSION);
}

/// REM-004 (F04): an unsigned custom pack claiming an official family's
/// lineage with a higher version must not delete the official pack.
#[test]
fn a_custom_pack_cannot_replace_an_official_family() {
    let root = temp_root("custom-over-official");
    let library = open(&root);
    let (official_bytes, images) = official_biology(&[SECRET]);
    install(&library, &images).unwrap();
    let official = install(&library, &official_bytes).unwrap();
    let mut claim = biology();
    claim.version = 2;
    let custom = install(&library, &claim.bytes()).unwrap();
    let digests: Vec<String> = library
        .packs()
        .unwrap()
        .into_iter()
        .map(|p| p.digest)
        .collect();
    assert!(
        digests.contains(&official.digest),
        "the official pack was deleted"
    );
    assert!(digests.contains(&custom.digest));
}

/// REM-004 (F04): a custom pack claiming an enormous version of an official
/// lineage must not block the official pack from installing.
#[test]
fn a_custom_pack_cannot_version_block_an_official_family() {
    let root = temp_root("custom-blocks-official");
    let library = open(&root);
    let mut claim = biology();
    claim.version = u64::MAX >> 1;
    install(&library, &claim.bytes()).unwrap();
    let (official_bytes, _) = official_biology(&[SECRET]);
    let official = install(&library, &official_bytes);
    assert!(
        official.is_ok(),
        "the official pack was refused: {official:?}"
    );
}

/// A second publisher, with its own key.
const OTHER: [u8; 32] = [21; 32];

fn two_publishers() -> Vec<TrustedKey> {
    let mut keys = keyring();
    keys.push(TrustedKey {
        publisher: "other-publisher",
        public_key: wiki_pack_format::signature::public_key(&OTHER),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    });
    keys
}

/// `pack` with its manifest changed by `change`, signed by `secret` when
/// official.
fn variant(pack: &ArticlePack, secret: &[u8; 32], change: impl FnOnce(&mut Manifest)) -> Vec<u8> {
    let (mut manifest, contents) = pack.parts();
    change(&mut manifest);
    let signatures = match manifest.origin {
        Origin::Official { .. } => vec![sign(&manifest, secret).unwrap()],
        Origin::Custom { .. } => vec![],
    };
    let mut bytes = Vec::new();
    write_pack(&mut bytes, &manifest, &signatures, |object, writer| {
        writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
    })
    .unwrap();
    bytes
}

fn digests(library: &Library) -> Vec<String> {
    library
        .packs()
        .unwrap()
        .into_iter()
        .map(|p| p.digest)
        .collect()
}

/// Custom first, official after: the custom claim blocks nothing, and the
/// publisher's own newer version then retires only its older version.
#[test]
fn official_and_custom_families_never_cross_in_either_direction() {
    let root = temp_root("families");
    let library = open(&root);
    let mut claim = biology();
    claim.version = 7;
    let custom = install(&library, &claim.bytes()).unwrap();
    let mut signed = biology();
    signed.origin = official();
    let v1 = install(&library, &signed.bytes()).unwrap();
    assert!(v1.publisher.is_some());
    signed.version = 2;
    signed.articles[0].0 = article(12, "Cell", 101, "The cell, revised.");
    let v2 = install(&library, &signed.bytes()).unwrap();
    let now = digests(&library);
    assert!(now.contains(&custom.digest), "the custom pack was removed");
    assert!(now.contains(&v2.digest));
    assert!(!now.contains(&v1.digest), "the official v1 was not retired");
    // An unsigned pack claiming a newer version of the official family
    // installs beside it and removes nothing.
    claim.version = 3;
    claim.articles[0].0 = article(12, "Cell", 102, "A custom cell.");
    install(&library, &claim.bytes()).unwrap();
    assert!(digests(&library).contains(&v2.digest));
    assert_eq!(library.packs().unwrap().len(), 3);
}

/// Two publishers sharing a lineage string are two families: neither
/// replaces or version-blocks the other. Within one publisher, a key
/// rotation keeps the family: a version signed by the new key replaces the
/// one signed by the old key.
#[test]
fn publishers_do_not_replace_each_other_and_a_rotated_key_keeps_the_family() {
    let root = temp_root("publishers");
    let library = Library::open(&root, &two_publishers()).unwrap();
    let pack = biology();
    let ours = install(
        &library,
        &variant(&pack, &SECRET, |m| {
            m.origin = official();
            m.version = 5;
        }),
    )
    .unwrap();
    let theirs = install(
        &library,
        &variant(&pack, &OTHER, |m| {
            m.origin = Origin::Official {
                publisher: "other-publisher".into(),
            };
            m.version = 9;
        }),
    )
    .unwrap();
    assert_eq!(digests(&library).len(), 2);
    assert_eq!(theirs.publisher.as_deref(), Some("other-publisher"));
    drop(library);

    // test-publisher rotates to a new key.
    const ROTATED: [u8; 32] = [31; 32];
    let mut keys = two_publishers();
    keys[0].valid_until = Some("20261130");
    keys.push(TrustedKey {
        public_key: wiki_pack_format::signature::public_key(&ROTATED),
        valid_from: "20261201",
        ..keyring()[0].clone()
    });
    let library = Library::open(&root, &keys).unwrap();
    let rotated = install(
        &library,
        &variant(&pack, &ROTATED, |m| {
            m.origin = official();
            m.version = 6;
            m.snapshot = "20261201".into();
        }),
    )
    .unwrap();
    let now = digests(&library);
    assert!(now.contains(&rotated.digest));
    assert!(
        now.contains(&theirs.digest),
        "another publisher's pack was removed"
    );
    assert!(
        !now.contains(&ours.digest),
        "the rotated family kept its old version"
    );
}

/// The same lineage in another project, or for the other kind, is another
/// family.
#[test]
fn another_project_or_kind_is_another_family() {
    let root = temp_root("project-kind");
    let library = open(&root);
    let mut pack = biology();
    pack.origin = official();
    let articles = install(&library, &pack.bytes()).unwrap();
    let other_project = install(
        &library,
        &variant(&pack, &SECRET, |m| {
            m.project = "dewiki".into();
            m.version = 2;
        }),
    );
    // dewiki articles under an enwiki record table are refused or kept
    // apart; either way enwiki's pack stays.
    let _ = other_project;
    let (mut manifest, contents) =
        volume_parts("enwiki/biology/01", 3, &[("image/png", png(30, 3))]);
    manifest.origin = official();
    install(&library, &write(&manifest, &contents)).unwrap();
    let now = digests(&library);
    assert!(
        now.contains(&articles.digest),
        "another kind replaced the article pack"
    );
}

/// Two custom packs claiming one definition ID, lineage and version both
/// install; neither replaces the other.
#[test]
fn two_custom_packs_claiming_one_identity_install_side_by_side() {
    let root = temp_root("custom-claims");
    let library = open(&root);
    let mut claim = biology();
    claim.version = 3;
    let first = install(&library, &claim.bytes()).unwrap();
    let mut other = biology();
    other.version = 3;
    other.articles[0].0 = article(12, "Cell", 150, "Another builder's cell.");
    let second = install(&library, &other.bytes()).unwrap();
    assert_ne!(first.digest, second.digest);
    assert_eq!(digests(&library).len(), 2);
    // The newer revision is the one read and searched.
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        150
    );
    assert_eq!(search_titles(&library, "builder"), vec!["Cell"]);
    // An older claimed version is not refused either.
    let mut older = biology();
    older.version = 1;
    older.articles[0].0 = article(12, "Cell", 90, "An old cell.");
    install(&library, &older.bytes()).unwrap();
    assert_eq!(digests(&library).len(), 3);
}

/// A custom replacement names exactly the installed packs it retires; they
/// must be custom packs of its family. Anything else installs nothing.
#[test]
fn a_custom_replacement_retires_only_the_custom_packs_it_names() {
    let root = temp_root("custom-replace");
    let library = open(&root);
    let mut theirs = biology();
    theirs.origin = official();
    theirs.lineage = "enwiki/official/01";
    let official_pack = install(&library, &theirs.bytes()).unwrap();
    let old = install(&library, &biology().bytes()).unwrap();
    let mut sibling = biology();
    sibling.articles[0].0 = article(12, "Cell", 120, "A sibling cell.");
    let sibling = install(&library, &sibling.bytes()).unwrap();
    let mut elsewhere = biology();
    elsewhere.lineage = "enwiki/elsewhere/01";
    let elsewhere = install(&library, &elsewhere.bytes()).unwrap();
    let mut new = biology();
    new.version = 2;
    new.articles[0].0 = article(12, "Cell", 130, "The replacement cell.");
    let bytes = new.bytes();
    for bad in [&official_pack.digest, &elsewhere.digest, &"f".repeat(64)] {
        let refused =
            library.install_replacing(bytes.as_slice(), u64::MAX, &[bad.clone()], |_| true);
        assert!(
            matches!(refused, Err(LibraryError::InvalidReplacement(_))),
            "{bad}"
        );
        assert_eq!(digests(&library).len(), 4);
    }
    let mut seen = Vec::new();
    let installed = library
        .install_replacing(
            bytes.as_slice(),
            u64::MAX,
            &[old.digest.clone()],
            |summary| {
                seen = summary.replaces.clone();
                true
            },
        )
        .unwrap();
    assert_eq!(seen, vec![old.digest.clone()]);
    let now = digests(&library);
    assert!(!now.contains(&old.digest));
    for kept in [
        &official_pack.digest,
        &sibling.digest,
        &elsewhere.digest,
        &installed.digest,
    ] {
        assert!(now.contains(kept));
    }
    // An official pack takes no named replacement.
    let mut signed = biology();
    signed.origin = official();
    signed.lineage = "enwiki/signed/01";
    let refused = library.install_replacing(
        signed.bytes().as_slice(),
        u64::MAX,
        &[sibling.digest.clone()],
        |_| true,
    );
    assert!(matches!(refused, Err(LibraryError::InvalidReplacement(_))));
    // Declining a replacement removes nothing.
    let mut later = biology();
    later.version = 3;
    let declined = library.install_replacing(
        later.bytes().as_slice(),
        u64::MAX,
        &[sibling.digest.clone()],
        |_| false,
    );
    assert!(matches!(declined, Err(LibraryError::Declined)));
    assert!(digests(&library).contains(&sibling.digest));
}

/// A recorded replacement a crash interrupted is finished on open; packs
/// no replacement names are kept.
#[test]
fn an_interrupted_custom_replacement_is_finished_on_open() {
    let root = temp_root("replace-recovery");
    let (old, new, bystander) = {
        let library = open(&root);
        let old = install(&library, &biology().bytes()).unwrap();
        let mut newer = biology();
        newer.version = 2;
        newer.articles[0].0 = article(12, "Cell", 101, "The cell, revised.");
        let new = install(&library, &newer.bytes()).unwrap();
        let mut other = biology();
        other.articles[0].0 = article(12, "Cell", 99, "A bystander.");
        let bystander = install(&library, &other.bytes()).unwrap();
        (old.digest, new.digest, bystander.digest)
    };
    // What an explicit replacement leaves if the app dies after publishing
    // the new pack but before removing the old one.
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute(
            "INSERT INTO replacements (new, old)
             SELECT n.id, o.id FROM packs n, packs o WHERE n.digest=?1 AND o.digest=?2",
            [&new, &old],
        )
        .unwrap();
    let library = open(&root);
    let now = digests(&library);
    assert!(!now.contains(&old));
    assert!(now.contains(&new));
    assert!(now.contains(&bystander));
    assert_eq!(files_in(&root.join("packs")).len(), 2);
}

/// Only article packs of the volume's own authority and project keep an
/// image volume from being removed.
#[test]
fn a_volume_is_protected_only_by_its_own_authoritys_article_packs() {
    let root = temp_root("volume-protection");
    let library = open(&root);
    let official_images = install(
        &library,
        &official_volume("enwiki/images/biology/01", 1, &[("image/png", png(30, 3))]),
    )
    .unwrap();
    // A custom pack naming the official volume's lineage.
    install(&library, &biology().bytes()).unwrap();
    library.remove(&official_images.digest).unwrap();

    let official_images = install(
        &library,
        &official_volume("enwiki/images/biology/01", 1, &[("image/png", png(30, 3))]),
    )
    .unwrap();
    let mut articles = biology();
    articles.origin = official();
    articles.lineage = "enwiki/biology/02";
    install(&library, &articles.bytes()).unwrap();
    assert!(matches!(
        library.remove(&official_images.digest),
        Err(LibraryError::VolumeInUse(_))
    ));
}

/// REM-005 (F05): a pack whose file went missing is restored by importing
/// the same pack again: the header-only preflight does not skip it, the
/// install verifies every byte, and its articles read and search again
/// after a restart.
#[test]
fn a_missing_article_pack_is_restored_from_its_own_file() {
    let root = temp_root("restore-articles");
    let bytes = biology().bytes();
    let digest = {
        let library = open(&root);
        install(
            &library,
            &volume("enwiki/images/biology/01", 1, &[("image/png", png(30, 3))]),
        )
        .unwrap();
        install(&library, &bytes).unwrap().digest
    };
    std::fs::remove_file(root.join("packs").join(format!("{digest}.wpack"))).unwrap();
    let library = open(&root);
    assert!(
        !library
            .packs()
            .unwrap()
            .iter()
            .find(|p| p.digest == digest)
            .unwrap()
            .available
    );
    assert!(
        !library.is_installed(bytes.as_slice(), u64::MAX).unwrap(),
        "the preflight skips a pack that needs restoring"
    );
    let restored = install(&library, &bytes);
    assert!(restored.is_ok(), "restoring was refused: {restored:?}");
    assert!(restored.unwrap().available);
    assert!(library.is_installed(bytes.as_slice(), u64::MAX).unwrap());
    drop(library);
    let library = open(&root);
    assert!(library.article("enwiki", 12).unwrap().is_some());
    assert_eq!(search_titles(&library, "mitochondria")[0], "Mitochondrion");
    assert_eq!(library.packs().unwrap().len(), 2);
}

/// REM-005 (F05): an image volume its article packs still use is restored
/// the same way, without removing the article packs.
#[test]
fn a_missing_image_volume_in_use_is_restored_from_its_own_file() {
    let root = temp_root("restore-volume");
    let image = png(30, 3);
    let images = volume(
        "enwiki/images/biology/01",
        1,
        &[("image/png", image.clone())],
    );
    let (volume_digest, articles) = {
        let library = open(&root);
        let vol = install(&library, &images).unwrap();
        let articles = install(&library, &biology().bytes()).unwrap();
        (vol.digest, articles.digest)
    };
    std::fs::remove_file(root.join("images").join(format!("{volume_digest}.wpack"))).unwrap();
    let library = open(&root);
    assert_eq!(library.image(&sha(&image)).unwrap(), None);
    assert!(!library.is_installed(images.as_slice(), u64::MAX).unwrap());
    let restored = install(&library, &images);
    assert!(restored.is_ok(), "restoring was refused: {restored:?}");
    assert!(library.image(&sha(&image)).unwrap().is_some());
    assert!(digests(&library).contains(&articles));
}

/// A reader that fails after `left` bytes, as a cancelled or broken copy.
struct Broken<'a> {
    bytes: &'a [u8],
    left: usize,
}

impl std::io::Read for Broken<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("cancelled"));
        }
        let count = buffer.len().min(self.left).min(self.bytes.len());
        buffer[..count].copy_from_slice(&self.bytes[..count]);
        self.bytes = &self.bytes[count..];
        self.left -= count;
        Ok(count)
    }
}

/// A failed restoration changes nothing: corrupt, truncated, wrongly signed,
/// too large for the limit or cancelled copies leave the pack recorded as
/// missing, with no partial file, across a restart; the good copy then
/// restores it, and importing it again is "already installed".
#[test]
fn a_failed_restoration_keeps_the_missing_pack_and_a_good_copy_then_restores_it() {
    let root = temp_root("restore-failures");
    let (good, images) = official_biology(&[SECRET]);
    let digest = {
        let library = open(&root);
        install(&library, &images).unwrap();
        install(&library, &good).unwrap().digest
    };
    let path = root.join("packs").join(format!("{digest}.wpack"));
    std::fs::remove_file(&path).unwrap();
    let mut corrupt = good.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 1;
    let truncated = good[..good.len() - 10].to_vec();
    let (wrongly_signed, _) = official_biology(&[[9; 32]]);
    let missing = |library: &Library| {
        let pack = library.pack(&digest).unwrap().unwrap();
        assert_eq!(pack.state, super::PackState::Missing);
        assert!(!path.exists());
        assert!(files_in(&root.join("incoming")).is_empty());
    };
    {
        let library = open(&root);
        for bad in [&corrupt, &truncated, &wrongly_signed] {
            assert!(install(&library, bad).is_err());
            missing(&library);
        }
        let limited = library.install(good.as_slice(), good.len() as u64 - 1, |_| true);
        assert!(limited.is_err());
        missing(&library);
        let cancelled = library.install(
            Broken {
                bytes: &good,
                left: good.len() / 2,
            },
            u64::MAX,
            |_| true,
        );
        assert!(cancelled.is_err());
        missing(&library);
        let declined = library.install(good.as_slice(), u64::MAX, |_| false);
        assert!(matches!(declined, Err(LibraryError::Declined)));
        missing(&library);
        assert_eq!(library.article("enwiki", 12).unwrap(), None);
    }
    let library = open(&root);
    missing(&library);
    let mut restores = false;
    let restored = library
        .install(good.as_slice(), u64::MAX, |summary| {
            restores = summary.restores;
            true
        })
        .unwrap();
    assert!(restores, "the review says it restores the installed pack");
    assert_eq!(restored.state, super::PackState::Ready);
    assert_eq!(restored.trust, InstalledTrust::VerifiedPublisher);
    assert!(matches!(
        install(&library, &good),
        Err(LibraryError::AlreadyInstalled)
    ));
    assert!(library.article("enwiki", 12).unwrap().is_some());
    assert_eq!(library.packs().unwrap().len(), 2);
}

/// Full validation records a damaged pack: it is no longer read (another
/// copy of its article takes over), it stays damaged across a restart, and
/// importing a good copy restores it. A pack whose stored signature was
/// replaced (untrusted) is restored from the original the same way.
#[test]
fn a_damaged_or_untrusted_pack_is_restored_from_a_good_copy() {
    let root = temp_root("restore-damaged");
    let library = open(&root);
    let bytes = biology().bytes();
    let pack = install(&library, &bytes).unwrap();
    let mut other = biology();
    other.lineage = "enwiki/other/01";
    other.articles[0].0 = article(12, "Cell", 90, "An older cell.");
    install(&library, &other.bytes()).unwrap();
    let path = root.join("packs").join(format!("{}.wpack", pack.digest));
    let mut damaged = std::fs::read(&path).unwrap();
    let records = biology().parts().1[1].1.len();
    let at = damaged.len() - records - 1;
    damaged[at] ^= 1;
    std::fs::write(&path, &damaged).unwrap();
    assert!(library
        .verify_files()
        .unwrap()
        .iter()
        .any(|(digest, outcome)| *digest == pack.digest && outcome.is_err()));
    let state = |library: &Library| library.pack(&pack.digest).unwrap().unwrap().state;
    assert_eq!(state(&library), super::PackState::Damaged);
    // The other copy of page 12 is read and searched now.
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        90
    );
    assert_eq!(search_titles(&library, "older"), vec!["Cell"]);
    drop(library);
    let library = open(&root);
    assert_eq!(state(&library), super::PackState::Damaged);
    assert!(!library.is_installed(bytes.as_slice(), u64::MAX).unwrap());
    install(&library, &bytes).unwrap();
    assert_eq!(state(&library), super::PackState::Ready);
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        100
    );
    assert!(library
        .verify_files()
        .unwrap()
        .iter()
        .all(|(_, outcome)| outcome.is_ok()));
    drop(library);

    // Untrusted: the stored official pack's signature replaced.
    let root = temp_root("restore-untrusted");
    let (good, images) = official_biology(&[SECRET]);
    let digest = {
        let library = open(&root);
        install(&library, &images).unwrap();
        install(&library, &good).unwrap().digest
    };
    let (forged, _) = official_biology(&[[9; 32]]);
    std::fs::write(root.join("packs").join(format!("{digest}.wpack")), forged).unwrap();
    let library = open(&root);
    assert_eq!(
        library.pack(&digest).unwrap().unwrap().state,
        super::PackState::Untrusted
    );
    install(&library, &good).unwrap();
    assert_eq!(
        library.pack(&digest).unwrap().unwrap().trust,
        InstalledTrust::VerifiedPublisher
    );
}

/// Restoring an official version keeps the newer-usable-version policy: a
/// newer usable version of the family refuses it; a newer version that is
/// itself missing does not, and restoring that newer one later retires the
/// older version again.
#[test]
fn restoring_keeps_the_newer_usable_version_policy() {
    let root = temp_root("restore-versions");
    let mut v1 = biology();
    v1.origin = official();
    let mut v2 = biology();
    v2.origin = official();
    v2.version = 2;
    v2.articles[0].0 = article(12, "Cell", 101, "The cell, revised.");
    let (v1_bytes, v2_bytes) = (v1.bytes(), v2.bytes());
    let library = open(&root);
    let first = install(&library, &v1_bytes).unwrap();
    let second = install(&library, &v2_bytes).unwrap();
    assert!(!digests(&library).contains(&first.digest));
    // v1 again: refused while v2 is usable.
    assert!(matches!(
        install(&library, &v1_bytes),
        Err(LibraryError::Superseded { installed: 2 })
    ));
    drop(library);
    std::fs::remove_file(root.join("packs").join(format!("{}.wpack", second.digest))).unwrap();
    let library = open(&root);
    // v2 is missing: v1 installs.
    install(&library, &v1_bytes).unwrap();
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        100
    );
    // Restoring v2 retires v1 again.
    let restored = install(&library, &v2_bytes).unwrap();
    assert_eq!(restored.state, super::PackState::Ready);
    assert_eq!(digests(&library), vec![second.digest.clone()]);
    assert_eq!(
        library
            .article("enwiki", 12)
            .unwrap()
            .unwrap()
            .revision
            .revision_id,
        101
    );
}

/// A restoration from a file on the library's file system moves it into
/// place, as a folder import or download does.
#[test]
fn a_missing_pack_is_restored_from_a_file_moved_into_the_library() {
    let root = temp_root("restore-file");
    let bytes = biology().bytes();
    let digest = {
        let library = open(&root);
        install(&library, &bytes).unwrap().digest
    };
    std::fs::remove_file(root.join("packs").join(format!("{digest}.wpack"))).unwrap();
    let library = open(&root);
    let copy = root.join("copy.wpack");
    std::fs::write(&copy, &bytes).unwrap();
    let restored = library
        .install_file(&copy, u64::MAX, |summary| summary.restores)
        .unwrap();
    assert!(restored.available);
    // Moved where the library can tell it is on the same file system (Unix);
    // copied elsewhere.
    assert_eq!(copy.exists(), cfg!(not(unix)), "moved into the library");
    assert!(library.article("enwiki", 12).unwrap().is_some());
}

/// REM-006 (F06): losing the search index must not leave search silently
/// empty while articles still read: the library reports the index needs
/// rebuilding.
#[test]
fn a_lost_search_index_is_reported_not_silently_empty() {
    let root = temp_root("lost-fts");
    {
        let library = open(&root);
        install(&library, &biology().bytes()).unwrap();
        assert_eq!(search_titles(&library, "mitochondria")[0], "Mitochondrion");
    }
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute_batch("DROP TABLE article_fts;")
        .unwrap();
    let library = open(&root);
    assert!(
        library.article("enwiki", 40).unwrap().is_some(),
        "articles still read"
    );
    let found = library.search("mitochondria", 20, TermMatch::Any);
    assert!(
        !matches!(&found, Ok(hits) if hits.is_empty()),
        "search is silently empty after the index was lost"
    );
}

fn health(library: &Library) -> super::SearchHealth {
    library.search_health()
}

fn quiet_rebuild(library: &Library) -> super::SearchRebuild {
    library.rebuild_search(&|| false, &|_, _| {}).unwrap()
}

/// A pack with a CJK article and the biology pack, plus an older copy of
/// "Cell" in another pack.
fn mixed_library(root: &Path) -> Library {
    let library = open(root);
    install(&library, &biology().bytes()).unwrap();
    let mut older = biology();
    older.lineage = "enwiki/older/01";
    older.articles[0].0 = article(12, "Cell", 90, "An older cell about membranes.");
    install(&library, &older.bytes()).unwrap();
    let cjk = ArticlePack::new(
        "enwiki/cjk/01",
        vec![(
            article(77, "潮汐", 300, "潮汐は月と太陽の引力によって起こる。"),
            vec!["潮の満ち引き"],
        )],
    );
    install(&library, &cjk.bytes()).unwrap();
    library
}

/// The search a library answers, by title, for each query.
fn answers(library: &Library) -> Vec<Vec<String>> {
    [
        "basic unit",
        "membranes",
        "powerhouse",
        "引力",
        "満ち引き",
        "mitochondria",
    ]
    .iter()
    .map(|query| search_titles(library, query))
    .collect()
}

/// A lost index is rebuilt with no network, offline from the packs: the
/// rebuilt search answers exactly as the original did (winning copies,
/// redirects, CJK), and survives a restart.
#[test]
fn a_lost_search_index_is_rebuilt_from_the_packs_to_the_same_answers() {
    let root = temp_root("rebuild-lost");
    let before = {
        let library = mixed_library(&root);
        assert_eq!(health(&library), super::SearchHealth::Ready);
        answers(&library)
    };
    assert!(before[1].is_empty(), "the older copy is not searched");
    assert_eq!(before[2], vec!["Mitochondrion"], "redirects are searched");
    assert_eq!(before[3], vec!["潮汐"]);
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute_batch("DROP TABLE article_fts;")
        .unwrap();
    let library = open(&root);
    assert_eq!(
        health(&library),
        super::SearchHealth::NeedsRebuild(super::SearchProblem::Missing)
    );
    assert!(matches!(
        library.search("cell", 10, TermMatch::Any),
        Err(LibraryError::SearchNeedsRebuild(
            super::SearchProblem::Missing
        ))
    ));
    let seen = std::cell::RefCell::new(Vec::new());
    let report = library
        .rebuild_search(&|| false, &|done, total| {
            seen.borrow_mut().push((done, total))
        })
        .unwrap();
    assert_eq!(report.articles, 3);
    assert!(report.damaged_packs.is_empty());
    assert_eq!(seen.borrow().last(), Some(&(3, 3)));
    assert_eq!(health(&library), super::SearchHealth::Ready);
    assert_eq!(answers(&library), before);
    drop(library);
    let library = open(&root);
    assert_eq!(health(&library), super::SearchHealth::Ready);
    assert_eq!(answers(&library), before);
    assert!(library.check_search(true) == super::SearchHealth::Ready);
}

/// An index of another shape, from another search format, missing some
/// entries, with entries pointing nowhere, or damaged inside, is each
/// reported for what it is, and rebuilt.
#[test]
fn incompatible_stale_incomplete_and_corrupt_indexes_are_told_apart_and_rebuilt() {
    use super::SearchProblem as P;
    let cases: [(&str, &str, bool, P); 5] = [
        (
            "incompatible",
            "DROP TABLE article_fts;
             CREATE VIRTUAL TABLE article_fts USING fts5(title, body, tokenize='porter');",
            false,
            P::Incompatible,
        ),
        (
            "stale",
            "UPDATE search_meta SET value=0 WHERE key='format';",
            false,
            P::Stale,
        ),
        (
            "incomplete",
            "UPDATE articles SET fts_rowid=NULL WHERE page_id=40;",
            false,
            P::Incomplete,
        ),
        (
            "dangling",
            "DELETE FROM article_fts WHERE rowid IN
               (SELECT fts_rowid FROM articles WHERE page_id=40);
             INSERT INTO article_fts (title, body) VALUES ('stray', 'stray');",
            true,
            P::Incomplete,
        ),
        (
            "corrupt",
            "UPDATE article_fts_data SET block=zeroblob(length(block)) WHERE id > 10;",
            true,
            P::Corrupt,
        ),
    ];
    for (case, damage, deep, problem) in cases {
        let root = temp_root(&format!("rebuild-{case}"));
        let before = answers(&mixed_library(&root));
        rusqlite::Connection::open(root.join("library.sqlite"))
            .unwrap()
            .execute_batch(damage)
            .unwrap();
        let library = open(&root);
        let found = if deep {
            library.check_search(true)
        } else {
            health(&library)
        };
        assert_eq!(found, super::SearchHealth::NeedsRebuild(problem), "{case}");
        assert!(
            matches!(
                library.search("cell", 10, TermMatch::Any),
                Err(LibraryError::SearchNeedsRebuild(_))
            ),
            "{case}"
        );
        quiet_rebuild(&library);
        assert_eq!(
            library.check_search(true),
            super::SearchHealth::Ready,
            "{case}"
        );
        assert_eq!(answers(&library), before, "{case}");
    }
}

/// An empty library's search is ready (and empty), not "needs rebuilding".
#[test]
fn an_empty_librarys_search_is_ready() {
    let root = temp_root("search-empty");
    let library = open(&root);
    assert_eq!(health(&library), super::SearchHealth::Ready);
    assert!(search_titles(&library, "anything").is_empty());
    assert_eq!(quiet_rebuild(&library).articles, 0);
    drop(library);
    let library = open(&root);
    assert_eq!(library.check_search(true), super::SearchHealth::Ready);
}

/// A stopped rebuild, or one a crash interrupted, leaves the index as it
/// was (here: still missing) and nothing of its own behind.
#[test]
fn a_stopped_or_interrupted_rebuild_changes_nothing() {
    let root = temp_root("rebuild-stop");
    drop(mixed_library(&root));
    let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
    conn.execute_batch("DROP TABLE article_fts;").unwrap();
    drop(conn);
    let library = open(&root);
    let calls = std::cell::Cell::new(0);
    let stopped = library.rebuild_search(
        &|| {
            calls.set(calls.get() + 1);
            calls.get() > 1
        },
        &|_, _| {},
    );
    assert!(matches!(stopped, Err(LibraryError::Cancelled)));
    assert_eq!(
        health(&library),
        super::SearchHealth::NeedsRebuild(super::SearchProblem::Missing)
    );
    drop(library);
    let tables = |root: &Path| -> Vec<String> {
        let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE name LIKE '%rebuild%' ORDER BY name")
            .unwrap();
        let names = stmt.query_map([], |row| row.get(0)).unwrap();
        names.collect::<Result<_, _>>().unwrap()
    };
    assert!(tables(&root).is_empty());
    // A crash during a rebuild leaves its tables; opening removes them and
    // the published index is untouched.
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE VIRTUAL TABLE article_fts_rebuild USING fts5(title, body);
             INSERT INTO article_fts_rebuild (title, body) VALUES ('half', 'built');
             CREATE TABLE search_rebuild (project TEXT, page_id INTEGER, pack TEXT, fts_rowid INTEGER);",
        )
        .unwrap();
    drop(open(&root));
    assert!(
        tables(&root).is_empty(),
        "opening removed the half-built index"
    );
    let library = open(&root);
    assert_eq!(
        health(&library),
        super::SearchHealth::NeedsRebuild(super::SearchProblem::Missing)
    );
    quiet_rebuild(&library);
    assert_eq!(search_titles(&library, "powerhouse"), vec!["Mitochondrion"]);
}

/// A rebuild that runs out of SQLite pages cannot publish a partial index.
#[test]
fn a_disk_full_rebuild_preserves_the_published_search_and_articles() {
    let root = temp_root("rebuild-disk-full");
    let library = mixed_library(&root);
    let text = (0..10_000)
        .map(|number| format!("word{number:05}"))
        .collect::<Vec<_>>()
        .join(" ");
    let large = ArticlePack::new(
        "enwiki/disk-full/01",
        vec![(article(78, "Large article", 301, &text), vec![])],
    );
    install(&library, &large.bytes()).unwrap();
    super::lock(&library.conn).execute_batch("VACUUM").unwrap();
    let expected = search_titles(&library, "powerhouse");
    assert_eq!(expected, vec!["Mitochondrion"]);
    let stored = library.article("enwiki", 78).unwrap().unwrap();

    // Apply the page quota after the rebuild creates its scratch tables.
    // SQLite returns SQLITE_FULL without filling the host filesystem.
    let started = std::cell::Cell::new(false);
    let result = library.rebuild_search(&|| false, &|done, total| {
        assert_eq!(done, 0);
        assert!(total > 0);
        started.set(true);
        let conn = super::lock(&library.conn);
        let pages: u32 = conn
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        conn.pragma_update(None, "max_page_count", pages).unwrap();
    });
    assert!(started.get());
    assert!(matches!(
        result,
        Err(LibraryError::Sql(rusqlite::Error::SqliteFailure(error, _)))
            if error.code == rusqlite::ErrorCode::DiskFull
    ));
    assert_eq!(search_titles(&library, "powerhouse"), expected);
    drop(library);

    let library = open(&root);
    assert_eq!(health(&library), super::SearchHealth::Ready);
    assert_eq!(search_titles(&library, "powerhouse"), expected);
    assert_eq!(library.article("enwiki", 78).unwrap().unwrap(), stored);
    assert!(quiet_rebuild(&library).articles > 0);
    assert_eq!(search_titles(&library, "powerhouse"), expected);
}

/// A stored article that no longer reads is explicit: its pack is recorded
/// as damaged and reported, the older copy of that article is indexed
/// instead, and the damaged pack's other articles are not searched.
#[test]
fn a_rebuild_reports_a_pack_whose_articles_no_longer_read() {
    let root = temp_root("rebuild-damaged");
    let digest = {
        let library = mixed_library(&root);
        library
            .packs()
            .unwrap()
            .into_iter()
            .find(|pack| pack.lineage == "enwiki/biology/01")
            .unwrap()
            .digest
    };
    // Damage the frame of page 12 ("Cell", the first frame).
    let path = root.join("packs").join(format!("{digest}.wpack"));
    let mut bytes = std::fs::read(&path).unwrap();
    let header =
        wiki_pack_format::v2::container::read_header(&mut bytes.as_slice(), u64::MAX).unwrap();
    let at = header.length as usize + 4;
    bytes[at] ^= 0x55;
    std::fs::write(&path, bytes).unwrap();
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute_batch("DROP TABLE article_fts;")
        .unwrap();
    let library = open(&root);
    let report = quiet_rebuild(&library);
    assert_eq!(report.damaged_packs, vec![digest.clone()]);
    assert_eq!(
        library.pack(&digest).unwrap().unwrap().state,
        super::PackState::Damaged
    );
    assert_eq!(health(&library), super::SearchHealth::Ready);
    assert_eq!(search_titles(&library, "membranes"), vec!["Cell"]);
    // The older pack also holds Mitochondrion: that copy is indexed and read,
    // never the damaged pack's.
    assert_eq!(search_titles(&library, "powerhouse"), vec!["Mitochondrion"]);
    let older = library
        .packs()
        .unwrap()
        .into_iter()
        .find(|pack| pack.lineage == "enwiki/older/01")
        .unwrap()
        .digest;
    assert_eq!(
        library
            .article_with_source("enwiki", 40)
            .unwrap()
            .unwrap()
            .pack,
        older
    );
    assert_eq!(search_titles(&library, "引力"), vec!["潮汐"]);
}

// ---------------------------------------------------------------------------
// REM-008: saved articles in the library.

fn saved_with(page_id: u64, title: &str, revision_id: u64, images: &[&[u8]]) -> Article {
    let mut article = article(page_id, title, revision_id, &format!("{title} text."));
    article.media = images
        .iter()
        .enumerate()
        .map(|(n, bytes)| wiki_model::MediaAsset {
            source_url: format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/Img{n}.png"),
            mime_type: "image/png".into(),
            sha256: Some(sha(bytes)),
            license: "CC0".into(),
            creator: "Synthetic".into(),
            attribution: "Synthetic, CC0".into(),
            is_av_preview: false,
            derivation: None,
        })
        .collect();
    article
}

/// A directory holding `images` named by SHA-256, as the save flow's
/// downloads are.
fn image_dir(root: &Path, images: &[&[u8]]) -> PathBuf {
    let dir = root.join(format!("downloads-{}", images.len()));
    std::fs::create_dir_all(&dir).unwrap();
    for bytes in images {
        std::fs::write(dir.join(sha(bytes)), bytes).unwrap();
    }
    dir
}

fn key(page_id: u64) -> ArticleKey {
    ArticleKey {
        project: "enwiki".into(),
        page_id,
    }
}

fn saved_files(root: &Path) -> Vec<String> {
    let dir = root.join(super::SAVED_OBJECTS_DIR);
    let mut names = Vec::new();
    for prefix in std::fs::read_dir(&dir).unwrap() {
        for file in std::fs::read_dir(prefix.unwrap().path()).unwrap() {
            names.push(file.unwrap().file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    names
}

fn save(library: &Library, root: &Path, article: &Article, images: &[&[u8]], at: u64) {
    let dir = image_dir(root, images);
    library.save_article(article, &dir, at).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

/// A saved copy keeps what its pack left out, and why (REM-014.2).
#[test]
fn a_saved_article_keeps_its_recorded_omissions() {
    use wiki_model::{MediaOmission, OmissionCategory};
    let root = temp_root("saved-omissions");
    let library = open(&root);
    let shown = png(4, 1);
    let mut article = saved_with(1, "Alpha", 10, &[&shown]);
    article.omitted_media = vec![MediaOmission {
        file: "File:Unlicensed.png".into(),
        category: OmissionCategory::NoLicence,
    }];
    save(&library, &root, &article, &[&shown], 100);
    let reopened = library.open_saved_article(&key(1)).unwrap().unwrap();
    assert_eq!(reopened.omitted_media, article.omitted_media);
    assert_eq!(reopened, article);
}

#[test]
fn saves_share_bytes_and_the_last_owner_reclaims_them() {
    let root = temp_root("saved-share");
    let library = open(&root);
    let (shared, a_only, b_only) = (png(4, 1), png(5, 2), png(6, 3));
    let a = saved_with(1, "Alpha", 10, &[&shared, &a_only]);
    let b = saved_with(2, "Beta", 20, &[&shared, &b_only]);
    let dir = image_dir(&root, &[&shared, &a_only, &b_only]);
    let first = library.save_article(&a, &dir, 100).unwrap();
    assert_eq!(first.shared_image_bytes, 0);
    let second = library.save_article(&b, &dir, 200).unwrap();
    assert_eq!(second.shared_image_bytes, shared.len() as u64);
    std::fs::remove_dir_all(dir).unwrap();
    // Two frames and three images, the shared one stored once.
    assert_eq!(saved_files(&root).len(), 5);
    let listed = library.saved_articles().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!((listed[0].images, listed[0].saved_at), (2, 100));
    assert_eq!(listed[1].image_bytes, (shared.len() + b_only.len()) as u64);
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);

    assert!(library.remove_saved_article(&key(1)).unwrap());
    assert!(!library.remove_saved_article(&key(1)).unwrap());
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    assert_eq!(library.image(&sha(&a_only)).unwrap(), None);
    assert_eq!(saved_files(&root).len(), 3);
    assert!(library.remove_saved_article(&key(2)).unwrap());
    assert!(saved_files(&root).is_empty());
    assert_eq!(library.image(&sha(&shared)).unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_save_owns_its_images_whatever_happens_to_the_packs_holding_them() {
    let root = temp_root("saved-packs");
    let library = open(&root);
    let images = [("image/png", png(10, 1)), ("image/png", png(20, 2))];
    let pack = install(&library, &biology().bytes()).unwrap();
    let vol = install(&library, &volume("enwiki/images/biology/01", 1, &images)).unwrap();
    let held = images[0].1.clone();
    // Saved while a volume holds the image too: the save keeps its own copy.
    save(
        &library,
        &root,
        &saved_with(7, "Saved", 70, &[&held]),
        &[&held],
        1,
    );
    library.remove(&pack.digest).unwrap();
    library.remove(&vol.digest).unwrap();
    assert_eq!(library.image(&sha(&held)).unwrap().unwrap().1, held);

    // The other order: removing the save leaves a volume's copy readable.
    let vol = install(&library, &volume("enwiki/images/biology/01", 1, &images)).unwrap();
    assert!(library.remove_saved_article(&key(7)).unwrap());
    assert_eq!(library.image(&sha(&held)).unwrap().unwrap().1, held);
    assert!(saved_files(&root).is_empty());
    library.remove(&vol.digest).unwrap();
    assert_eq!(library.image(&sha(&held)).unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_newer_save_replaces_the_older_and_its_frame_is_reclaimed() {
    let root = temp_root("saved-replace");
    let library = open(&root);
    let image = png(4, 9);
    save(
        &library,
        &root,
        &saved_with(3, "Gamma", 1, &[&image]),
        &[&image],
        1,
    );
    let dir = image_dir(&root, &[&image]);
    let report = library
        .save_article(&saved_with(3, "Gamma", 2, &[&image]), &dir, 2)
        .unwrap();
    assert_eq!(report.replaced_revision, Some(1));
    assert_eq!(report.shared_image_bytes, image.len() as u64);
    // One frame (the new one) and the image.
    assert_eq!(saved_files(&root).len(), 2);
    let article = library.open_saved_article(&key(3)).unwrap().unwrap();
    assert_eq!(article.revision.revision_id, 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn files_a_crash_left_pending_or_released_are_settled_on_open() {
    let root = temp_root("saved-settle");
    let library = open(&root);
    let kept = png(4, 1);
    save(
        &library,
        &root,
        &saved_with(1, "Kept", 1, &[&kept]),
        &[&kept],
        1,
    );
    drop(library);
    // A save that wrote a file and crashed before listing it, and a
    // release whose file was not yet deleted (but listed again since).
    let orphan = png(9, 9);
    let orphan_sha = sha(&orphan);
    let orphan_path = root
        .join(super::SAVED_OBJECTS_DIR)
        .join(&orphan_sha[..2])
        .join(&orphan_sha);
    std::fs::create_dir_all(orphan_path.parent().unwrap()).unwrap();
    std::fs::write(&orphan_path, &orphan).unwrap();
    let conn = rusqlite::Connection::open(root.join("library.sqlite")).unwrap();
    let raw = |hex: &str| super::decode_sha(hex).unwrap().to_vec();
    conn.execute(
        "INSERT INTO saved_files (sha256, state) VALUES (?1, 'pending'), (?2, 'reclaim')",
        rusqlite::params![raw(&orphan_sha), raw(&sha(&kept))],
    )
    .unwrap();
    drop(conn);
    let library = open(&root);
    assert!(!orphan_path.exists());
    assert_eq!(library.image(&sha(&kept)).unwrap().unwrap().1, kept);
    let left: i64 = super::lock(&library.conn)
        .query_row("SELECT COUNT(*) FROM saved_files", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
    let _ = std::fs::remove_dir_all(&root);
}

/// A data directory with old-layout saves (earlier versions) and the
/// library inside it, as the apps lay them out.
fn old_saves(name: &str, saves: &[(&Article, &[&[u8]], u64)]) -> (PathBuf, PathBuf) {
    let data = temp_root(name);
    for (n, (article, images, at)) in saves.iter().enumerate() {
        let dir = data.join(format!("old-downloads-{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        for bytes in *images {
            std::fs::write(dir.join(sha(bytes)), bytes).unwrap();
        }
        crate::saved_articles::save_article(&data, article, &dir, *at).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
    let library = data.join("library");
    (data, library)
}

/// The other removal order of [`saves_share_bytes_and_the_last_owner_reclaims_them`]
/// (REM-008.4): the later save goes first, and the earlier one keeps the
/// shared bytes until it goes too.
#[test]
fn saves_sharing_bytes_give_them_up_only_with_the_last_owner_in_either_order() {
    let root = temp_root("saved-share-reverse");
    let library = open(&root);
    let (shared, a_only, b_only) = (png(4, 1), png(5, 2), png(6, 3));
    let a = saved_with(1, "Alpha", 10, &[&shared, &a_only]);
    let b = saved_with(2, "Beta", 20, &[&shared, &b_only]);
    save(&library, &root, &a, &[&shared, &a_only], 100);
    save(&library, &root, &b, &[&shared, &b_only], 200);
    assert!(library.remove_saved_article(&key(2)).unwrap());
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    assert_eq!(library.image(&sha(&b_only)).unwrap(), None);
    assert_eq!(saved_files(&root).len(), 3);
    assert!(library.remove_saved_article(&key(1)).unwrap());
    assert!(saved_files(&root).is_empty());
    assert_eq!(library.image(&sha(&shared)).unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

/// REM-008.4: a library holding an old save not yet moved in and a new
/// save that shares one of its images. In every order of removing one of
/// them and migrating, the survivor reads exactly as saved, its images
/// included, and the last owner's removal leaves nothing behind.
#[test]
fn mixed_old_and_new_saves_sharing_an_image_survive_removals_in_either_order() {
    let (shared, a_only, b_only) = (png(4, 1), png(5, 2), png(6, 3));
    let a = saved_with(1, "Alpha", 10, &[&shared, &a_only]);
    let b = saved_with(2, "Beta", 20, &[&shared, &b_only]);
    let old_files = |data: &Path| -> usize {
        let images: usize = std::fs::read_dir(data.join("shared-images"))
            .map(|dirs| {
                dirs.map(|d| std::fs::read_dir(d.unwrap().path()).unwrap().count())
                    .sum()
            })
            .unwrap_or(0);
        let saves = std::fs::read_dir(data.join("saved"))
            .map(|dirs| dirs.count())
            .unwrap_or(0);
        images + saves
    };
    // An old save (Alpha, not yet migrated) and a new one (Beta).
    let mixed = |name: &str| {
        let (data, root) = old_saves(name, &[(&a, &[&shared, &a_only], 100)]);
        let library = open(&root);
        library.use_old_saves(&data);
        save(&library, &root, &b, &[&shared, &b_only], 200);
        assert!(library.old_saves_remain().unwrap());
        assert_eq!(
            crate::saved_articles::open_saved_article(&data, &key(1)).unwrap(),
            Some(a.clone())
        );
        assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
        (data, root, library)
    };

    // 1. The new save goes first, then the old one moves in: it reads
    //    whole, and only its own objects remain.
    let (data, root, library) = mixed("saved-mixed-new-first");
    assert!(library.remove_saved_article(&key(2)).unwrap());
    assert_eq!(library.image(&sha(&b_only)).unwrap(), None);
    assert_eq!(
        crate::saved_articles::open_saved_article(&data, &key(1)).unwrap(),
        Some(a.clone())
    );
    let outcome = migrate(&library);
    assert_eq!((outcome.migrated, outcome.remaining), (1, false));
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    assert_eq!(library.image(&sha(&a_only)).unwrap().unwrap().1, a_only);
    assert_eq!(saved_files(&root).len(), 3);
    assert!(library.remove_saved_article(&key(1)).unwrap());
    assert!(saved_files(&root).is_empty());
    assert_eq!(old_files(&data), 0);
    drop(library);
    let _ = std::fs::remove_dir_all(&data);

    // 2. The old save moves in beside the new one (the shared image stored
    //    once), then goes first: the new save keeps the shared image.
    let (data, root, library) = mixed("saved-mixed-old-first");
    let outcome = migrate(&library);
    assert_eq!((outcome.migrated, outcome.remaining), (1, false));
    assert_eq!(saved_files(&root).len(), 5);
    assert_eq!(old_files(&data), 0);
    assert!(library.remove_saved_article(&key(1)).unwrap());
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    assert_eq!(library.image(&sha(&a_only)).unwrap(), None);
    assert_eq!(saved_files(&root).len(), 3);
    // Reopened, as after the app restarts: the same.
    drop(library);
    let library = open(&root);
    library.use_old_saves(&data);
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
    assert!(library.remove_saved_article(&key(2)).unwrap());
    assert!(saved_files(&root).is_empty());
    drop(library);
    let _ = std::fs::remove_dir_all(&data);

    // 3. The old save is removed before it moves in (the apps' old-save
    //    path): the new save is untouched and nothing is left to migrate.
    let (data, root, library) = mixed("saved-mixed-old-removed");
    assert!(crate::saved_articles::remove_saved_article(&data, &key(1)).unwrap());
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    let outcome = migrate(&library);
    assert_eq!(outcome.migrated, 0);
    assert!(!library.old_saves_remain().unwrap());
    assert_eq!(library.saved_articles().unwrap().len(), 1);
    assert_eq!(saved_files(&root).len(), 3);
    drop(library);
    let _ = std::fs::remove_dir_all(&data);
}

fn migrate(library: &Library) -> super::SavedMigration {
    library.migrate_saved(&|| false, &mut |_| {}).unwrap()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn old_saves_move_in_by_rename_keeping_every_detail_and_survive_a_move() {
    let (shared, own) = (png(4, 1), png(5, 2));
    let a = saved_with(1, "Alpha", 10, &[&shared, &own]);
    let b = saved_with(2, "Beta", 20, &[&shared]);
    let (data, root) = old_saves(
        "saved-migrate",
        &[(&a, &[&shared, &own], 111), (&b, &[&shared], 222)],
    );
    let before = crate::saved_articles::list_saved_articles(&data).unwrap();
    let library = open(&root);
    library.use_old_saves(&data);
    assert!(library.old_saves_remain().unwrap());
    let outcome = migrate(&library);
    assert_eq!((outcome.migrated, outcome.remaining), (2, false));
    assert!(outcome.damaged.is_empty());
    assert!(!library.old_saves_remain().unwrap());
    // Every detail as it was saved; the bytes moved, not copied.
    let after = library.saved_articles().unwrap();
    assert_eq!(after.len(), 2);
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(
            (
                &old.project,
                old.page_id,
                old.revision_id,
                &old.title,
                old.saved_at
            ),
            (
                &new.project,
                new.page_id,
                new.revision_id,
                &new.title,
                new.saved_at
            )
        );
        assert_eq!(
            (
                &old.record_sha256,
                old.record_bytes,
                old.images,
                old.image_bytes
            ),
            (
                &new.record_sha256,
                new.record_bytes,
                new.images,
                new.image_bytes
            )
        );
    }
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.image(&sha(&own)).unwrap().unwrap().1, own);
    assert_eq!(saved_files(&root).len(), 4);
    assert!(!data.join("saved").join("enwiki.1").exists());
    assert_eq!(
        std::fs::read_dir(data.join("shared-images"))
            .unwrap()
            .map(|p| std::fs::read_dir(p.unwrap().path()).unwrap().count())
            .sum::<usize>(),
        0
    );
    drop(library);

    // Moved elsewhere (the apps copy the whole data directory) and
    // reopened offline: everything reads.
    let moved = temp_root("saved-moved");
    copy_tree(&data, &moved);
    let library = open(&moved.join("library"));
    library.use_old_saves(&moved);
    assert_eq!(library.saved_articles().unwrap(), after);
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
    assert_eq!(library.image(&sha(&shared)).unwrap().unwrap().1, shared);
    let _ = std::fs::remove_dir_all(&data);
    let _ = std::fs::remove_dir_all(&moved);
}

/// REM-008.4: a process killed while the migration was deleting an old
/// folder whose save had already moved in (`remove_dir_all` takes its files
/// in no set order). Whichever of them are left, the rerun keeps the moved
/// save with every image and finishes the folder.
#[test]
fn a_half_removed_old_folder_never_costs_the_moved_save() {
    let (shared, own) = (png(4, 1), png(5, 2));
    let a = saved_with(1, "Alpha", 10, &[&shared, &own]);
    const DESCRIPTION: &str = "saved.json";
    const INDEX: &str = "media/index.json";
    for left in [&[DESCRIPTION, INDEX][..], &[DESCRIPTION], &[INDEX], &[]] {
        let (data, root) = old_saves("saved-half-removed", &[(&a, &[&shared, &own], 100)]);
        let folder = data.join("saved").join("enwiki.1");
        let kept: Vec<(&str, Vec<u8>)> = left
            .iter()
            .map(|name| (*name, std::fs::read(folder.join(name)).unwrap()))
            .collect();
        let library = open(&root);
        library.use_old_saves(&data);
        assert_eq!(migrate(&library).migrated, 1);
        std::fs::create_dir_all(folder.join("media")).unwrap();
        for (name, bytes) in &kept {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        drop(library);

        let library = open(&root);
        library.use_old_saves(&data);
        let outcome = migrate(&library);
        assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
        for image in [&shared, &own] {
            let found = library.image(&sha(image)).unwrap();
            assert_eq!(
                found.map(|(_, bytes)| bytes).as_ref(),
                Some(image),
                "left {left:?}: a saved image was lost"
            );
        }
        assert_eq!(saved_files(&root).len(), 3, "left {left:?}");
        assert!(outcome.damaged.is_empty(), "left {left:?}: {outcome:?}");
        assert!(
            !library.old_saves_remain().unwrap(),
            "left {left:?}: the folder stays"
        );
        drop(library);
        let _ = std::fs::remove_dir_all(&data);
    }
}

#[test]
fn a_migration_a_crash_interrupted_still_reads_and_finishes() {
    let image = png(4, 1);
    let a = saved_with(1, "Alpha", 10, &[&image]);
    let (data, root) = old_saves("saved-crash", &[(&a, &[&image], 5)]);
    // The state a kill between the commit and the moves leaves: rows in,
    // files and folder still at the old place.
    let backup = temp_root("saved-crash-backup");
    copy_tree(&data.join("saved"), &backup.join("saved"));
    copy_tree(&data.join("shared-images"), &backup.join("shared-images"));
    let library = open(&root);
    library.use_old_saves(&data);
    assert_eq!(migrate(&library).migrated, 1);
    drop(library);
    std::fs::remove_dir_all(root.join(super::SAVED_OBJECTS_DIR)).unwrap();
    copy_tree(&backup, &data);

    let library = open(&root);
    library.use_old_saves(&data);
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.image(&sha(&image)).unwrap().unwrap().1, image);
    let outcome = migrate(&library);
    assert_eq!((outcome.migrated, outcome.damaged.len()), (1, 0));
    assert_eq!(saved_files(&root).len(), 2);
    assert!(!data.join("saved").join("enwiki.1").exists());
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.image(&sha(&image)).unwrap().unwrap().1, image);
    let _ = std::fs::remove_dir_all(&data);
    let _ = std::fs::remove_dir_all(&backup);
}

#[test]
fn an_old_save_that_does_not_verify_is_left_untouched_and_reported() {
    let (good, bad_image) = (png(4, 1), png(5, 2));
    let a = saved_with(1, "Alpha", 10, &[&good]);
    let b = saved_with(2, "Beta", 20, &[&bad_image]);
    let (data, root) = old_saves(
        "saved-damaged",
        &[(&a, &[&good], 1), (&b, &[&bad_image], 2)],
    );
    let frame = data.join("saved").join("enwiki.2").join("article.rec");
    let mut bytes = std::fs::read(&frame).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&frame, &bytes).unwrap();
    let library = open(&root);
    library.use_old_saves(&data);
    let outcome = migrate(&library);
    assert_eq!(outcome.migrated, 1);
    assert_eq!(outcome.damaged, vec![key(2)]);
    assert_eq!(std::fs::read(&frame).unwrap(), bytes);
    assert!(library.old_saves_remain().unwrap());
    assert_eq!(library.saved_articles().unwrap().len(), 1);
    // Removable the old way.
    assert!(crate::saved_articles::remove_saved_article(&data, &key(2)).unwrap());
    assert!(!library.old_saves_remain().unwrap());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_stopped_migration_changes_nothing_and_a_stale_old_copy_gives_way() {
    let image = png(4, 1);
    let old = saved_with(1, "Alpha", 10, &[&image]);
    let (data, root) = old_saves("saved-stop", &[(&old, &[&image], 1)]);
    let library = open(&root);
    library.use_old_saves(&data);
    let stopped = library.migrate_saved(&|| true, &mut |_| {}).unwrap();
    assert_eq!((stopped.migrated, stopped.remaining), (0, true));
    assert!(data.join("saved").join("enwiki.1").exists());
    assert!(library.saved_articles().unwrap().is_empty());
    // Saved again (a newer revision) before the old copy moved in.
    let newer = saved_with(1, "Alpha", 11, &[&image]);
    save(&library, &root, &newer, &[&image], 2);
    assert_eq!(migrate(&library).migrated, 1);
    assert!(!data.join("saved").join("enwiki.1").exists());
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), newer);
    let _ = std::fs::remove_dir_all(&data);
}

/// REM-017: opening an unchanged library does not count search coverage
/// again. Any change to articles or packs clears the record, so the next
/// open counts and finds a gap; a deep check that finds damage clears it
/// too.
#[test]
fn search_coverage_is_counted_again_only_after_a_change() {
    use super::{SearchHealth, SearchProblem as P};
    let root = temp_root("search-verified");
    let verified = |root: &Path| -> i64 {
        rusqlite::Connection::open(root.join("library.sqlite"))
            .unwrap()
            .query_row(
                "SELECT value FROM search_meta WHERE key='verified'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    let library = open(&root);
    install(&library, &biology().bytes()).unwrap();
    // Installing changed articles: not counted since.
    drop(library);
    assert_eq!(verified(&root), 0);
    let library = open(&root);
    assert_eq!(health(&library), SearchHealth::Ready);
    drop(library);
    assert_eq!(verified(&root), 1);

    // A change outside any check clears it, and the next open finds it.
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute("UPDATE articles SET fts_rowid=NULL WHERE page_id=12", [])
        .unwrap();
    assert_eq!(verified(&root), 0);
    let library = open(&root);
    assert_eq!(health(&library), SearchHealth::NeedsRebuild(P::Incomplete));
    quiet_rebuild(&library);
    assert_eq!(health(&library), SearchHealth::Ready);
    drop(library);
    assert_eq!(verified(&root), 1);

    // Damage only a deep check sees clears it as well.
    rusqlite::Connection::open(root.join("library.sqlite"))
        .unwrap()
        .execute_batch("UPDATE article_fts_data SET block=zeroblob(length(block)) WHERE id > 10;")
        .unwrap();
    let library = open(&root);
    assert_eq!(
        library.check_search(true),
        SearchHealth::NeedsRebuild(P::Corrupt)
    );
    drop(library);
    assert_eq!(verified(&root), 0);
    // So the next open counts again (block damage is only ever visible to
    // the deep check, as before REM-017).
    let library = open(&root);
    let _ = health(&library);
    drop(library);
    assert_eq!(verified(&root), 1);
    let _ = std::fs::remove_dir_all(&root);
}

/// Saved-title search matches every word, Unicode-aware, in key order, up
/// to the limit, with each match's sizes (REM-017 made it scan titles only).
#[test]
fn saved_titles_match_every_word_unicode_aware_up_to_the_limit() {
    let root = temp_root("saved-titles");
    let library = open(&root);
    let image = png(4, 1);
    for (page, title) in [
        (1, "Électricité statique"),
        (2, "Static electricity"),
        (3, "ÉLECTRICITÉ du sol"),
        (4, "Magnetism"),
    ] {
        save(
            &library,
            &root,
            &saved_with(page, title, page * 10, &[&image]),
            &[&image],
            page,
        );
    }
    let words =
        |query: &str| -> Vec<String> { query.split_whitespace().map(str::to_lowercase).collect() };
    let titles = |found: Vec<crate::saved_articles::SavedArticle>| -> Vec<String> {
        found.into_iter().map(|saved| saved.title).collect()
    };
    assert_eq!(
        titles(
            library
                .saved_titles_matching(&words("électricité"), 10)
                .unwrap()
        ),
        vec!["Électricité statique", "ÉLECTRICITÉ du sol"]
    );
    assert_eq!(
        titles(
            library
                .saved_titles_matching(&words("static ELECTRIC"), 10)
                .unwrap()
        ),
        vec!["Static electricity"]
    );
    let first = library.saved_titles_matching(&words("é"), 1).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].page_id, first[0].images), (1, 1));
    assert!(library
        .saved_titles_matching(&words("gravity"), 10)
        .unwrap()
        .is_empty());
    assert!(library.saved_titles_matching(&[], 10).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// Leave the library's database no room to grow: SQLite then returns
/// SQLITE_FULL, as on a full disk, without filling the host filesystem.
/// The quota lasts as long as this connection (until the library reopens).
fn fill_database(library: &Library) {
    let conn = super::lock(&library.conn);
    conn.execute_batch("VACUUM").unwrap();
    let pages: u32 = conn
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    conn.pragma_update(None, "max_page_count", pages).unwrap();
}

fn is_disk_full(error: &LibraryError) -> bool {
    matches!(
        error,
        LibraryError::Sql(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::DiskFull
    )
}

/// Every file under `dir`, relative, with its bytes.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.push((path.strip_prefix(base).unwrap().to_path_buf(), bytes));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// REM-008.4: a save that runs out of room after its files are in place
/// fails as a whole. The earlier save of the page still reads, and no file
/// the failed save wrote is left behind. With room again it succeeds.
#[test]
fn a_save_the_full_disk_stops_keeps_the_earlier_save_and_leaves_no_files() {
    let root = temp_root("saved-disk-full");
    let (first, second) = (png(4, 1), png(5, 2));
    let library = open(&root);
    let earlier = saved_with(1, "Alpha", 10, &[&first]);
    save(&library, &root, &earlier, &[&first], 1);
    let files = saved_files(&root);
    assert_eq!(files.len(), 2);

    // A newer revision with a new image, and a title near the 4,096-byte
    // cap: its row needs an overflow page, which a full database lacks.
    let long_title = format!("Alpha {}", "x".repeat(4_084));
    let newer = saved_with(1, &long_title, 11, &[&second]);
    fill_database(&library);
    let dir = image_dir(&root, &[&second]);
    let error = library.save_article(&newer, &dir, 2).unwrap_err();
    assert!(is_disk_full(&error), "{error:?}");

    assert_eq!(saved_files(&root), files);
    assert_eq!(
        library.open_saved_article(&key(1)).unwrap().unwrap(),
        earlier
    );
    assert_eq!(library.image(&sha(&first)).unwrap().unwrap().1, first);
    assert!(library.image(&sha(&second)).unwrap().is_none());
    let incoming: Vec<_> = std::fs::read_dir(root.join("incoming"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(incoming.is_empty(), "{incoming:?}");
    drop(library);

    let library = open(&root);
    assert_eq!(
        library.open_saved_article(&key(1)).unwrap().unwrap(),
        earlier
    );
    let report = library.save_article(&newer, &dir, 2).unwrap();
    assert_eq!(report.replaced_revision, Some(10));
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), newer);
    // The earlier frame and image are reclaimed; the newer ones are stored.
    assert_eq!(saved_files(&root).len(), 2);
    assert!(library.image(&sha(&first)).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// REM-008.4: a migration batch that runs out of room changes nothing.
/// Every old save stays byte-for-byte where it was, and the next open with
/// room moves them all.
#[test]
fn a_migration_the_full_disk_stops_leaves_every_old_save_as_it_was() {
    let (first, second) = (png(4, 1), png(5, 2));
    // A title near the 4,096-byte cap needs an overflow page.
    let long_title = format!("Beta {}", "x".repeat(4_085));
    let a = saved_with(1, "Alpha", 10, &[&first]);
    let b = saved_with(2, &long_title, 20, &[&second, &first]);
    let (data, root) = old_saves(
        "saved-migrate-disk-full",
        &[(&a, &[&first], 1), (&b, &[&second, &first], 2)],
    );
    let before = tree(&data.join("saved"));
    let images = tree(&data.join("shared-images"));

    let library = open(&root);
    library.use_old_saves(&data);
    fill_database(&library);
    let error = library.migrate_saved(&|| false, &mut |_| {}).unwrap_err();
    assert!(is_disk_full(&error), "{error:?}");
    assert_eq!(tree(&data.join("saved")), before);
    assert_eq!(tree(&data.join("shared-images")), images);
    assert!(saved_files(&root).is_empty());
    assert!(library.saved_articles().unwrap().is_empty());
    assert!(library.old_saves_remain().unwrap());
    drop(library);

    let library = open(&root);
    library.use_old_saves(&data);
    let outcome = migrate(&library);
    assert_eq!((outcome.migrated, outcome.damaged.len()), (2, 0));
    assert!(!outcome.remaining);
    assert_eq!(library.open_saved_article(&key(1)).unwrap().unwrap(), a);
    assert_eq!(library.open_saved_article(&key(2)).unwrap().unwrap(), b);
    assert_eq!(library.image(&sha(&second)).unwrap().unwrap().1, second);
    assert!(!library.old_saves_remain().unwrap());
    let _ = std::fs::remove_dir_all(&data);
}

fn bounded_titles(library: &Library, query: &str, limit: usize, terms: TermMatch) -> Vec<String> {
    library
        .search_bounded(query, limit, terms)
        .unwrap()
        .into_iter()
        .map(|(hit, _)| hit.title)
        .collect()
}

/// REM-017.3 (owner decision 1): titles first. An article titled with
/// every word comes before articles that only mention the words, and
/// when titles fill the limit nothing else is needed. A redirect name,
/// which only the body holds, is still found when no title matches.
#[test]
fn bounded_search_answers_from_titles_first_and_still_finds_redirects() {
    let root = temp_root("bounded-titles");
    let library = open(&root);
    let mentions = (0..30)
        .map(|n| {
            (
                article(
                    500 + n,
                    &format!("Organelle {n}"),
                    1,
                    "cell cell cell membrane of the cell, cell biology cell",
                ),
                vec![],
            )
        })
        .collect();
    install(
        &library,
        &ArticlePack::new("enwiki/mentions/01", mentions).bytes(),
    )
    .unwrap();
    install(&library, &biology().bytes()).unwrap();

    assert_eq!(
        bounded_titles(&library, "cell", 1, TermMatch::All),
        vec!["Cell"]
    );
    let first = bounded_titles(&library, "cell", 5, TermMatch::All);
    assert_eq!(first[0], "Cell");
    assert_eq!(first.len(), 5);
    // Only a redirect holds this name; the body search finds it.
    assert_eq!(
        bounded_titles(&library, "powerhouse", 5, TermMatch::All),
        vec!["Mitochondrion"]
    );
    // Nothing repeats.
    let all = bounded_titles(&library, "cell", 40, TermMatch::All);
    let distinct: std::collections::BTreeSet<_> = all.iter().collect();
    assert_eq!(distinct.len(), all.len());
    assert_eq!(all.len(), 32, "{all:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// REM-017.3 (owner decision 1): in the any-word search, a word far more
/// common than the query's rarest one is left out, so it no longer widens
/// the search to the whole library; alone, it is still searched.
#[test]
fn bounded_search_leaves_out_far_more_common_words_but_keeps_the_rarest() {
    let root = temp_root("bounded-common");
    let library = open(&root);
    let count = super::COMMON_TERM_DOCS as u64 + 100;
    let articles = (0..count)
        .map(|n| {
            let text = if n % 500 == 0 {
                "the moon and the tide".to_string()
            } else {
                format!("the article number {n}")
            };
            (article(1_000 + n, &format!("Entry {n}"), 1, &text), vec![])
        })
        .collect();
    install(
        &library,
        &ArticlePack::new("enwiki/common/01", articles).bytes(),
    )
    .unwrap();
    let moons = (count + 499) / 500;

    // Any word: "the" would match every article; left out, only the moon
    // articles match.
    let any = bounded_titles(&library, "the moon", 100, TermMatch::Any);
    assert_eq!(any.len() as u64, moons, "{any:?}");
    assert_eq!(
        search_titles(&library, "the moon").len(),
        20,
        "unbounded any-word search"
    );
    // A word that matches nothing does not decide what is common.
    let nothing = bounded_titles(&library, "the zzzz", 7, TermMatch::Any);
    assert_eq!(nothing.len(), 7, "{nothing:?}");
    // Every word: the same articles as searching for the rare word alone.
    let mut all = bounded_titles(&library, "the moon", 100, TermMatch::All);
    let mut rare = bounded_titles(&library, "moon", 100, TermMatch::All);
    all.sort();
    rare.sort();
    assert_eq!(all, rare);
    // A common word on its own is still searched.
    assert_eq!(bounded_titles(&library, "the", 7, TermMatch::All).len(), 7);
    let _ = std::fs::remove_dir_all(&root);
}

/// REM-017.3 (A54, "speed of light" about 5 s cold): bm25 first counts
/// every article holding each query word, so a word in nearly every
/// article ("of") made the search read its whole index entry, about 22 MB
/// on the A54 library, twice. Such a word neither filters nor ranks (its
/// weight is near zero), so both searches leave it out, judged from a
/// sample of the index. A word in half the articles is kept, a query of
/// only such words is still searched, and the any-word search keeps the
/// word when nothing else matches.
#[test]
fn bounded_search_leaves_out_words_in_nearly_every_article() {
    let root = temp_root("bounded-ubiquitous");
    let library = open(&root);
    let articles = (0..800u64)
        .map(|n| {
            // "of" is in every article but one, "half" in every other.
            let mut text = String::from(if n == 7 { "a" } else { "of" });
            if n % 2 == 0 {
                text.push_str(" half");
            }
            if n % 100 == 7 {
                text.push_str(" light speed");
            }
            text.push_str(&format!(" item{n}"));
            (article(1_000 + n, &format!("Entry {n}"), 1, &text), vec![])
        })
        .collect();
    install(
        &library,
        &ArticlePack::new("enwiki/ubiquitous/01", articles).bytes(),
    )
    .unwrap();

    // Every word: "of" is left out, so the one light-speed article without
    // it is found too, exactly as searching without the word.
    let mut with_of = bounded_titles(&library, "speed of light", 50, TermMatch::All);
    let mut without = bounded_titles(&library, "speed light", 50, TermMatch::All);
    with_of.sort();
    without.sort();
    assert_eq!(with_of, without);
    assert_eq!(with_of.len(), 8, "{with_of:?}");
    assert!(with_of.contains(&"Entry 7".to_string()), "{with_of:?}");
    // A word in half the articles still has to be there.
    let half = bounded_titles(&library, "half light", 50, TermMatch::All);
    assert!(
        half.is_empty(),
        "odd pages hold light, even hold half: {half:?}"
    );
    // On their own, words in nearly every article are still searched.
    assert_eq!(bounded_titles(&library, "of", 9, TermMatch::All).len(), 9);
    // Any word: left out when another word matches...
    let any = bounded_titles(&library, "of speed", 50, TermMatch::Any);
    assert_eq!(any.len(), 8, "{any:?}");
    // ...but kept when nothing else does.
    assert_eq!(
        bounded_titles(&library, "of zzzz", 9, TermMatch::Any).len(),
        9
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The statement `ranked` used before REM-017.3 ranked first with the
/// joins: the reference for what the search must still return.
const JOINED_BEFORE_RANKING: &str = "SELECT a.project, a.page_id, a.revision_id, a.title,
                    bm25(article_fts, 8.0, 1.0) AS rank
             FROM article_fts JOIN articles a ON a.fts_rowid = article_fts.rowid
             JOIN packs p ON p.id = a.pack
             WHERE article_fts MATCH ?1 AND p.state = 'ready'
             ORDER BY rank, a.project, a.page_id LIMIT ?2";

/// REM-017.3 (first search after open): on a cold page cache every article
/// row a statement touches is a random read, and the first search after a
/// launch is always cold. The ranking statement must rank in the full-text
/// index alone and look up `articles` and `packs` only for the best
/// matches, not for every match, and must still return exactly what the
/// joined statement returns, ties at the cut included. (Statement steps
/// do not show the saving, which is page reads, so the plan is checked.)
#[test]
fn ranking_looks_up_article_rows_only_for_the_best_matches() {
    use rusqlite::params;

    let root = temp_root("rank-first");
    let library = open(&root);
    // 600 matches. Pages 0..14 rank apart, pages 14..24 are identical and
    // tie across the cut at 20, and the rest are weaker matches.
    let mut articles = Vec::new();
    for page in 0..600u64 {
        let text = if page < 14 {
            format!("{} cell", "enzyme ".repeat(20 - page as usize))
        } else if page < 24 {
            "enzyme enzyme enzyme cell".to_owned()
        } else {
            format!("enzyme {}", "filler ".repeat(30 + (page % 7) as usize))
        };
        articles.push((
            article(1000 + page, &format!("Entry {page}"), 1, &text),
            vec![],
        ));
    }
    install(
        &library,
        &ArticlePack::new("enwiki/enzymes/01", articles).bytes(),
    )
    .unwrap();

    let conn = library.conn.lock().unwrap();
    let run = |sql: &str| {
        let mut stmt = conn.prepare(sql).unwrap();
        let rows: Vec<(String, i64, i64, String, u64)> = stmt
            .query_map(params!["enzyme", 20], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get::<_, f64>(4)?.to_bits(),
                ))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows
    };
    let wanted = run(JOINED_BEFORE_RANKING);
    assert_eq!(wanted.len(), 20);
    assert_eq!(run(RANKED_SQL), wanted, "same hits, same order, same ranks");

    // The full-text scan must feed a materialised ranking that is joined
    // afterwards, not drive a join per match.
    let plan = |sql: &str| -> Vec<(i64, i64, String)> {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        stmt.query_map(params!["enzyme", 20], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(3)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    let ranks_before_joining = |sql: &str| {
        let plan = plan(sql);
        plan.iter()
            .find(|(_, _, detail)| detail.starts_with("SCAN article_fts"))
            .and_then(|(_, parent, _)| plan.iter().find(|(id, _, _)| id == parent))
            .is_some_and(|(_, _, detail)| detail.starts_with("MATERIALIZE"))
    };
    assert!(!ranks_before_joining(JOINED_BEFORE_RANKING));
    assert!(
        ranks_before_joining(RANKED_SQL),
        "rank in the index first and join the best matches after"
    );
}

/// REM-017.3: ranking reads every matching article's length record, one
/// random page each; on a phone's card the first search of a common pair of
/// words spent about a second on those reads. Warming reads the length
/// records (and the term index) once, in short steps, after the library
/// opens; it changes no answer and stops when asked.
#[test]
fn warming_search_reads_every_length_record_and_changes_no_answer() {
    let root = temp_root("warm-search");
    let library = open(&root);
    let articles = (0..800u64)
        .map(|n| {
            let text = if n % 3 == 0 {
                format!("light speed item{n}")
            } else {
                format!("light item{n}")
            };
            (article(1_000 + n, &format!("Entry {n}"), 1, &text), vec![])
        })
        .collect();
    install(
        &library,
        &ArticlePack::new("enwiki/warm/01", articles).bytes(),
    )
    .unwrap();
    let answers = |library: &Library| {
        [
            bounded_titles(library, "speed of light", 50, TermMatch::All),
            bounded_titles(library, "light", 20, TermMatch::All),
            bounded_titles(library, "speed zzzz", 20, TermMatch::Any),
        ]
    };
    let before = answers(&library);

    let stopped = library.warm_search(&|| true).unwrap();
    assert!(stopped.stopped);
    assert_eq!(stopped.length_rows, 0);

    let warmed = library.warm_search(&|| false).unwrap();
    assert!(!warmed.stopped);
    assert_eq!(warmed.length_rows, 800);
    assert!(warmed.index_rows > 0);
    assert_eq!(answers(&library), before);

    // An empty library has nothing to warm.
    let empty = open(&temp_root("warm-search-empty"));
    let nothing = empty.warm_search(&|| false).unwrap();
    assert_eq!((nothing.length_rows, nothing.stopped), (0, false));
}
