use std::collections::HashMap;
use std::sync::Mutex;

use wiki_model::{Article, ArticleKey, Block, BlockContent, Revision, ARTICLE_SCHEMA_VERSION};
use wiki_pack_builder::v2_pack::{article_pack, image_volume, PackLabel};
use wiki_pack_format::manifest::{Origin, SourceKind, SourceSnapshot};
use wiki_pack_format::publisher_catalog::CATALOG_FORMAT;
use wiki_pack_format::signature::public_key;

use super::*;
use crate::pack_download::tests::{fake_github, ok, ranged, redirect, Seen};
use crate::pack_download::{RELEASE_HOST, RELEASE_PATH_PREFIX};

/// Throwaway test key; never pinned in the app.
const SECRET: [u8; 32] = [7; 32];

pub(crate) fn keyring() -> Vec<TrustedKey> {
    vec![TrustedKey {
        publisher: "foundation",
        public_key: public_key(&SECRET),
        valid_from: "20260101",
        valid_until: None,
        revoked: false,
    }]
}

fn url(name: &str) -> String {
    format!("https://{RELEASE_HOST}{RELEASE_PATH_PREFIX}packs-20261101/{name}")
}

pub(crate) fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "official-packs-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(dir).unwrap()
}

fn label(lineage: &str, version: u64, signed: bool) -> PackLabel {
    PackLabel {
        pack_id: lineage.replace('/', "-"),
        project: "enwiki".into(),
        snapshot: "20261101".into(),
        origin: if signed {
            Origin::Official {
                publisher: "foundation".into(),
            }
        } else {
            Origin::Custom {
                definition_id: "science".into(),
            }
        },
        lineage: lineage.into(),
        version,
        source: SourceSnapshot {
            kind: SourceKind::PublicDump,
            snapshot_id: "enwiki-20261101".into(),
            manifest_sha256: "a".repeat(64),
        },
        definition_sha256: "b".repeat(64),
        text_spdx: "CC-BY-SA-4.0".into(),
    }
}

fn article(page_id: u64, revision_id: u64, text: &str) -> Article {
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
        title: "Atom".into(),
        display_title: "Atom".into(),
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

const ARTICLES: &str = "enwiki/science/01";
const IMAGES: &str = "enwiki/images/science/01";

/// The science article pack at `version` (signed unless `custom`).
pub(crate) fn science(version: u64, custom: bool) -> Vec<u8> {
    article_pack(
        &label(ARTICLES, version, !custom),
        vec![(
            article(
                10,
                100 + version,
                &format!("Atoms make up matter, v{version}."),
            ),
            vec![],
        )],
        vec![IMAGES.into()],
    )
    .unwrap()
    .bytes((!custom).then_some(&SECRET))
    .unwrap()
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10".to_vec();
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, 1]);
    bytes
}

pub(crate) fn science_images() -> Vec<u8> {
    image_volume(&label(IMAGES, 1, true), vec![("image/png".into(), png())])
        .unwrap()
        .bytes(Some(&SECRET))
        .unwrap()
}

/// The catalog entry for published pack bytes.
pub(crate) fn entry(bytes: &[u8]) -> CatalogPack {
    let header = wiki_pack_format::v2::container::read_header(&mut &bytes[..], u64::MAX).unwrap();
    let manifest = &header.manifest;
    CatalogPack {
        pack_id: manifest.pack_id.clone(),
        kind: manifest.kind.name().into(),
        project: manifest.project.clone(),
        snapshot: manifest.snapshot.clone(),
        lineage: manifest.lineage.clone(),
        version: manifest.version,
        title: "Science".into(),
        url: url(&format!("{}.wpack", manifest.pack_id)),
        bytes: bytes.len() as u64,
        digest: header.digest_hex(),
        image_volumes: manifest.image_volumes.clone(),
    }
}

/// What the fake release host serves.
pub(crate) struct Published {
    pub catalog: Vec<u8>,
    pub catalog_sig: Vec<u8>,
    /// Release files by name (`<pack_id>.wpack`).
    pub files: HashMap<String, Vec<u8>>,
}

impl Published {
    /// Publish `packs` (bytes) as catalog `sequence`, listing `entries`.
    pub(crate) fn new(sequence: u64, packs: &[Vec<u8>], entries: Vec<CatalogPack>) -> Self {
        let catalog = Catalog {
            format: CATALOG_FORMAT.into(),
            publisher: "foundation".into(),
            sequence,
            generated: "20261203".into(),
            packs: entries,
        }
        .to_bytes()
        .unwrap();
        let catalog_sig = publisher_catalog::sign(&catalog, &SECRET)
            .unwrap()
            .encode()
            .into_bytes();
        let files = packs
            .iter()
            .map(|bytes| {
                let entry = entry(bytes);
                (format!("{}.wpack", entry.pack_id), bytes.clone())
            })
            .collect();
        Self {
            catalog,
            catalog_sig,
            files,
        }
    }

    /// The science pack and its image volume, as listed.
    pub(crate) fn science(sequence: u64, version: u64) -> Self {
        let packs = vec![science(version, false), science_images()];
        let entries = packs.iter().map(|bytes| entry(bytes)).collect();
        Self::new(sequence, &packs, entries)
    }
}

pub(crate) fn serve(published: Arc<Mutex<Published>>) -> (OfficialSource, Seen) {
    let server = fake_github(move |sni, head| {
        let published = published.lock().unwrap();
        let path = head.split(' ').nth(1).unwrap_or_default();
        if sni != RELEASE_HOST {
            let name = path
                .strip_prefix("/asset/")
                .and_then(|rest| rest.split('?').next())
                .unwrap_or_default();
            return match published.files.get(name) {
                Some(body) => ranged(body, head),
                None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
            };
        }
        let name = path.rsplit('/').next().unwrap_or_default();
        if published.files.contains_key(name) {
            redirect(&format!(
                "https://objects.githubusercontent.com/asset/{name}?sig=abc"
            ))
        } else if path.ends_with("/catalog.json") {
            ok(&published.catalog)
        } else if path.ends_with("/catalog.json.sig") {
            ok(&published.catalog_sig)
        } else {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec()
        }
    });
    (
        OfficialSource {
            connector: Arc::new(server.connector),
            keyring: keyring(),
            catalog_url: url("catalog.json").replace("packs-20261101", "catalog"),
            catalog_signature_url: url("catalog.json.sig").replace("packs-20261101", "catalog"),
        },
        server.seen,
    )
}

pub(crate) const NEVER: &dyn Fn() -> bool = &|| false;

/// A data directory with an open library.
pub(crate) fn root_and_library(dir: &Path) -> (PathBuf, Library) {
    let root = dir.join("data");
    fs::create_dir_all(root.join(HOLDING_DIR)).unwrap();
    let library = Library::open(&crate::android::library_dir(&root), &keyring()).unwrap();
    (root, library)
}

fn install(
    root: &Path,
    library: &Library,
    source: &OfficialSource,
    pack_id: &str,
) -> Result<Vec<store::InstalledPack>, OfficialError> {
    download_and_install(
        root,
        library,
        source,
        pack_id,
        NEVER,
        &|_, _| {},
        &mut |_| true,
    )
}

fn search(library: &Library, query: &str) -> Vec<String> {
    library
        .search(query, 10, wiki_store::search_index::TermMatch::All)
        .unwrap()
        .into_iter()
        .map(|(hit, _)| hit.title)
        .collect()
}

#[test]
fn a_catalog_pack_and_its_images_download_and_install_as_verified_publisher() {
    let dir = temp("install");
    let (root, library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(2, 1)));
    let (source, _) = serve(published.clone());

    assert!(stored_catalog(&root, &source.keyring).is_none());
    let catalog = refresh_catalog(&root, &source, NEVER).unwrap();
    assert_eq!(catalog.packs.len(), 2);
    assert_eq!(
        stored_catalog(&root, &source.keyring),
        Some(catalog.clone())
    );
    let planned: Vec<_> = plan(&library, &catalog, "enwiki-science-01")
        .unwrap()
        .into_iter()
        .map(|pack| pack.pack_id)
        .collect();
    assert_eq!(planned, ["enwiki-images-science-01", "enwiki-science-01"]);

    let mut reviewed = Vec::new();
    let progress = Mutex::new(Vec::new());
    let installed = download_and_install(
        &root,
        &library,
        &source,
        "enwiki-science-01",
        NEVER,
        &|done, total| progress.lock().unwrap().push((done, total)),
        &mut |summary| {
            reviewed.push((summary.pack_id.clone(), summary.trust.clone()));
            true
        },
    )
    .unwrap();
    assert_eq!(installed.len(), 2);
    assert!(installed
        .iter()
        .all(|pack| pack.publisher.as_deref() == Some("foundation")));
    assert!(reviewed
        .iter()
        .all(|(_, trust)| matches!(trust, Trust::Official { .. })));
    let total: u64 = catalog.packs.iter().map(|pack| pack.bytes).sum();
    assert_eq!(progress.lock().unwrap().last(), Some(&(total, total)));
    assert_eq!(search(&library, "atoms"), ["Atom"]);
    assert_eq!(partial_bytes(&root, "enwiki-science-01"), 0);
    // Nothing is left in the holding directory: the files were moved.
    assert_eq!(fs::read_dir(root.join(HOLDING_DIR)).unwrap().count(), 0);
    // Installed now; and its images are not fetched again for it.
    assert!(matches!(
        install(&root, &library, &source, "enwiki-science-01"),
        Err(OfficialError::Install(
            store::LibraryError::AlreadyInstalled
        ))
    ));
    fs::remove_dir_all(dir).ok();
}

#[test]
fn an_older_or_tampered_catalog_is_refused_and_the_stored_one_kept() {
    let dir = temp("rollback");
    let (root, _library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(5, 1)));
    let (source, _) = serve(published.clone());
    refresh_catalog(&root, &source, NEVER).unwrap();

    *published.lock().unwrap() = Published::science(4, 1);
    assert!(matches!(
        refresh_catalog(&root, &source, NEVER),
        Err(OfficialError::Catalog(CatalogError::Rollback {
            accepted: 5,
            offered: 4
        }))
    ));
    published.lock().unwrap().catalog.push(b' ');
    assert!(matches!(
        refresh_catalog(&root, &source, NEVER),
        Err(OfficialError::Catalog(CatalogError::DigestMismatch))
    ));
    assert_eq!(stored_catalog(&root, &source.keyring).unwrap().sequence, 5);
    // Under a keyring without the signing key nothing stored is trusted.
    assert!(stored_catalog(&root, &[]).is_none());
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_substituted_tampered_or_custom_pack_never_installs() {
    let dir = temp("tamper");
    let (root, library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(1, 1)));
    let (source, _) = serve(published.clone());
    refresh_catalog(&root, &source, NEVER).unwrap();
    let name = "enwiki-science-01.wpack".to_string();

    // Another validly signed pack under the listed name: not the digest
    // the catalog lists.
    let good = published.lock().unwrap().files[&name].clone();
    published
        .lock()
        .unwrap()
        .files
        .insert(name.clone(), science(9, false));
    let wrong_size = install(&root, &library, &source, "enwiki-science-01");
    assert!(wrong_size.is_err(), "{wrong_size:?}");

    // The same pack unsigned (a custom pack), same size and name.
    published
        .lock()
        .unwrap()
        .files
        .insert(name.clone(), science(1, true));
    let catalog_listed_custom = install(&root, &library, &source, "enwiki-science-01");
    assert!(catalog_listed_custom.is_err(), "{catalog_listed_custom:?}");

    // The right pack, one flipped byte.
    let mut flipped = good.clone();
    *flipped.last_mut().unwrap() ^= 1;
    published
        .lock()
        .unwrap()
        .files
        .insert(name.clone(), flipped);
    let result = install(&root, &library, &source, "enwiki-science-01");
    assert!(
        matches!(result, Err(OfficialError::Install(_))),
        "{result:?}"
    );
    assert_eq!(partial_bytes(&root, "enwiki-science-01"), 0, "bad bytes go");
    assert!(library
        .packs()
        .unwrap()
        .iter()
        .all(|pack| pack.pack_id != "enwiki-science-01"));

    // Unknown packs are refused without any request.
    assert!(matches!(
        install(&root, &library, &source, "missing"),
        Err(OfficialError::NotInCatalog)
    ));
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_declined_install_discards_the_download_and_an_interrupted_one_resumes() {
    let dir = temp("declined");
    let (root, library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(1, 1)));
    let (source, seen) = serve(published.clone());
    refresh_catalog(&root, &source, NEVER).unwrap();
    assert!(matches!(
        download_and_install(
            &root,
            &library,
            &source,
            "enwiki-images-science-01",
            NEVER,
            &|_, _| {},
            &mut |_| false,
        ),
        Err(OfficialError::Install(store::LibraryError::Declined))
    ));
    assert_eq!(partial_bytes(&root, "enwiki-images-science-01"), 0);

    // An interrupted download: what arrived is kept and resumed.
    let bytes = published.lock().unwrap().files["enwiki-images-science-01.wpack"].clone();
    let partial = root
        .join(HOLDING_DIR)
        .join("enwiki-images-science-01.download");
    fs::write(&partial, &bytes[..100]).unwrap();
    seen.lock().unwrap().clear();
    let installed = install(&root, &library, &source, "enwiki-images-science-01").unwrap();
    assert_eq!(installed[0].pack_id, "enwiki-images-science-01");
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|(_, head)| head.contains("Range: bytes=100-")));
    fs::remove_dir_all(dir).ok();
}

#[test]
fn a_newer_version_is_offered_as_an_update_and_replaces_the_installed_one() {
    let dir = temp("update");
    let (root, library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(1, 1)));
    let (source, _) = serve(published.clone());
    let catalog = refresh_catalog(&root, &source, NEVER).unwrap();
    install(&root, &library, &source, "enwiki-science-01").unwrap();
    assert!(available_updates(&library, &catalog).is_empty());

    *published.lock().unwrap() = Published::science(2, 2);
    let catalog = refresh_catalog(&root, &source, NEVER).unwrap();
    let updates = available_updates(&library, &catalog);
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].installed.version, 1);
    assert_eq!(updates[0].pack.version, 2);
    // The image volume is current, so only the article pack is fetched.
    assert_eq!(
        plan(&library, &catalog, "enwiki-science-01").unwrap().len(),
        1
    );
    install(&root, &library, &source, "enwiki-science-01").unwrap();
    let versions: Vec<_> = library
        .packs()
        .unwrap()
        .into_iter()
        .filter(|pack| pack.lineage == ARTICLES)
        .map(|pack| pack.version)
        .collect();
    assert_eq!(versions, [2]);
    assert_eq!(search(&library, "v2"), ["Atom"]);
    assert!(available_updates(&library, &catalog).is_empty());
    fs::remove_dir_all(dir).ok();
}

#[test]
fn custom_packs_are_never_updated_and_a_failed_update_keeps_the_old_version() {
    let dir = temp("custom-update");
    let (root, library) = root_and_library(&dir);
    let custom = science(1, true);
    library
        .install(&custom[..], custom.len() as u64, |_| true)
        .unwrap();
    let published = Arc::new(Mutex::new(Published::science(1, 2)));
    let (source, _) = serve(published.clone());
    let catalog = refresh_catalog(&root, &source, NEVER).unwrap();
    assert!(available_updates(&library, &catalog).is_empty());

    // An official v1 installed, then a v2 download that fails verification.
    let dir2 = temp("failed-update");
    let (root2, library2) = root_and_library(&dir2);
    *published.lock().unwrap() = Published::science(2, 1);
    refresh_catalog(&root2, &source, NEVER).unwrap();
    install(&root2, &library2, &source, "enwiki-science-01").unwrap();
    let mut newer = Published::science(3, 2);
    let name = "enwiki-science-01.wpack".to_string();
    let last = newer.files[&name].len() - 1;
    newer.files.get_mut(&name).unwrap()[last] ^= 1;
    *published.lock().unwrap() = newer;
    refresh_catalog(&root2, &source, NEVER).unwrap();
    assert!(install(&root2, &library2, &source, "enwiki-science-01").is_err());
    let versions: Vec<_> = library2
        .packs()
        .unwrap()
        .into_iter()
        .filter(|pack| pack.lineage == ARTICLES)
        .map(|pack| pack.version)
        .collect();
    assert_eq!(versions, [1]);
    assert_eq!(search(&library2, "v1"), ["Atom"]);
    fs::remove_dir_all(dir).ok();
    fs::remove_dir_all(dir2).ok();
}

/// REM-014 (owner decision 5): an installed official article pack whose
/// image volume's file went missing gets that volume back by downloading the
/// volume alone, found in the verified catalog by its lineage.
#[test]
fn a_missing_official_volume_is_downloaded_alone_by_its_lineage() {
    let dir = temp("volume-alone");
    let (root, library) = root_and_library(&dir);
    let published = Arc::new(Mutex::new(Published::science(2, 1)));
    let (source, _) = serve(published.clone());
    let catalog = refresh_catalog(&root, &source, NEVER).unwrap();
    let installed = install(&root, &library, &source, "enwiki-science-01").unwrap();
    let volume = installed
        .iter()
        .find(|pack| pack.kind == wiki_pack_format::v2::manifest::PackKind::Images)
        .unwrap()
        .clone();
    assert_eq!(
        volume_pack_id(&catalog, &volume.lineage),
        Some("enwiki-images-science-01")
    );
    assert_eq!(
        volume_pack_id(&catalog, "enwiki/science/01"),
        None,
        "an article pack"
    );
    assert_eq!(volume_pack_id(&catalog, "enwiki/images/other/01"), None);
    drop(library);
    fs::remove_file(
        crate::android::library_dir(&root)
            .join("images")
            .join(format!("{}.wpack", volume.digest)),
    )
    .unwrap();
    let library = Library::open(&crate::android::library_dir(&root), &keyring()).unwrap();
    let article = |library: &Library| {
        let packs = library.packs().unwrap();
        let pack = packs
            .iter()
            .find(|pack| pack.kind == wiki_pack_format::v2::manifest::PackKind::Articles)
            .unwrap();
        store::volume_dependencies(pack, &packs)
    };
    assert_eq!(
        article(&library)[0].status,
        store::VolumeStatus::FileMissing
    );
    let restored = install(&root, &library, &source, "enwiki-images-science-01").unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].digest, volume.digest);
    assert_eq!(article(&library)[0].status, store::VolumeStatus::Present);
    fs::remove_dir_all(dir).ok();
}
