//! REM-014: image availability is its own fact, separate from text and
//! trust; each volume an article pack needs has a state of its own, and a
//! missing image names the volume that should hold it.

use super::*;
use crate::library::{volume_dependencies, MissingImage, VolumeDependency, VolumeStatus};
use wiki_pack_format::v2::image_volume_map::{self, IMAGE_VOLUME_MAP};

const V1: &str = "enwiki/images/biology/01";
const V2: &str = "enwiki/images/biology/02";
const V3: &str = "enwiki/images/biology/03";
const V4: &str = "enwiki/images/biology/04";
const V5: &str = "enwiki/images/biology/05";

fn raw(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// An article pack naming `volumes`, with an image-volume map from
/// `bindings` (image bytes, index into `volumes`) when there are any.
fn pack_naming(
    lineage: &'static str,
    volumes: &[&'static str],
    bindings: &[(&[u8], u16)],
) -> Vec<u8> {
    let mut pack = ArticlePack::new(lineage, vec![(article(70, "Leaf", 1, "a leaf"), vec![])]);
    pack.volumes = volumes.to_vec();
    let (mut manifest, mut contents) = pack.parts();
    if !bindings.is_empty() {
        let mut entries: Vec<([u8; 32], u16)> = bindings
            .iter()
            .map(|(bytes, volume)| (raw(bytes), *volume))
            .collect();
        let map = image_volume_map::encode(&mut entries, volumes.len()).unwrap();
        contents.push((IMAGE_VOLUME_MAP.to_string(), map));
        manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    }
    write(&manifest, &contents)
}

fn statuses(library: &Library, digest: &str) -> Vec<(String, VolumeStatus)> {
    let packs = library.packs().unwrap();
    let pack = packs.iter().find(|p| p.digest == digest).unwrap();
    volume_dependencies(pack, &packs)
        .into_iter()
        .map(|VolumeDependency { lineage, status }| (lineage, status))
        .collect()
}

#[test]
fn volume_dependencies_distinguish_present_not_installed_missing_damaged_and_other_authority() {
    let root = temp_root("availability-states");
    let articles = {
        let library = open(&root);
        let articles = install(
            &library,
            &pack_naming("enwiki/leaf/01", &[V1, V2, V3, V4, V5], &[]),
        )
        .unwrap();
        install(&library, &volume(V1, 1, &[("image/png", png(10, 1))])).unwrap();
        let gone = install(&library, &volume(V3, 1, &[("image/png", png(10, 3))])).unwrap();
        // Same lineage, another authority: never stands in (decision 6).
        install(
            &library,
            &official_volume(V4, 1, &[("image/png", png(10, 4))]),
        )
        .unwrap();
        let damaged = install(&library, &volume(V5, 1, &[("image/png", png(10, 5))])).unwrap();
        std::fs::remove_file(root.join("images").join(format!("{}.wpack", gone.digest))).unwrap();
        let path = root
            .join("images")
            .join(format!("{}.wpack", damaged.digest));
        let mut bytes = std::fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        std::fs::write(&path, bytes).unwrap();
        articles.digest
    };
    let library = open(&root);
    library.verify_files().unwrap();
    assert_eq!(
        statuses(&library, &articles),
        vec![
            (V1.to_string(), VolumeStatus::Present),
            (V2.to_string(), VolumeStatus::NotInstalled),
            (V3.to_string(), VolumeStatus::FileMissing),
            (V4.to_string(), VolumeStatus::OtherAuthority),
            (V5.to_string(), VolumeStatus::Damaged),
        ]
    );
    // Text and trust are separate facts: the article pack itself is ready,
    // custom and readable whatever its volumes' states.
    let packs = library.packs().unwrap();
    let pack = packs.iter().find(|p| p.digest == articles).unwrap();
    assert_eq!(pack.state, super::super::PackState::Ready);
    assert_eq!(pack.trust, InstalledTrust::Custom);
    assert!(library.lookup_title("enwiki", "Leaf").unwrap().is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_image_names_its_volume_and_clears_when_the_volume_arrives() {
    let root = temp_root("availability-missing");
    let library = open(&root);
    let (a, b, c) = (png(20, 1), png(20, 2), png(20, 3));
    let mapped = install(
        &library,
        &pack_naming("enwiki/leaf/01", &[V1, V2], &[(&a, 0), (&b, 1)]),
    )
    .unwrap();
    install(&library, &volume(V1, 1, &[("image/png", a.clone())])).unwrap();
    let wanted = [sha(&a), sha(&b), sha(&c), "not-a-digest".to_string()];
    assert_eq!(
        library.missing_images(&mapped.digest, &wanted).unwrap(),
        vec![
            MissingImage {
                sha256: sha(&b),
                volume: Some(V2.to_string()),
            },
            // Not in the map, and the pack names two volumes.
            MissingImage {
                sha256: sha(&c),
                volume: None,
            },
        ]
    );
    // A pack without a map that names one volume: that volume.
    let single = install(&library, &pack_naming("enwiki/leaf/02", &[V3], &[])).unwrap();
    assert_eq!(
        library.missing_images(&single.digest, &[sha(&c)]).unwrap(),
        vec![MissingImage {
            sha256: sha(&c),
            volume: Some(V3.to_string()),
        }]
    );
    // The volume arrives: the image shows, nothing else changes.
    install(&library, &volume(V2, 1, &[("image/png", b.clone())])).unwrap();
    assert_eq!(
        library
            .missing_images(&mapped.digest, &[sha(&a), sha(&b)])
            .unwrap(),
        vec![]
    );
    assert!(library.image(&sha(&b)).unwrap().is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_image_volume_map_naming_a_volume_the_pack_lacks_is_refused_and_leaves_nothing() {
    let root = temp_root("availability-bad-map");
    let library = open(&root);
    let (mut manifest, mut contents) = {
        let mut pack = ArticlePack::new(
            "enwiki/leaf/01",
            vec![(article(70, "Leaf", 1, "a leaf"), vec![])],
        );
        pack.volumes = vec![V1];
        pack.parts()
    };
    // Index 1 with one volume: well-formed bytes, wrong for this pack.
    let mut map = raw(b"x").to_vec();
    map.extend_from_slice(&1_u16.to_be_bytes());
    contents.push((IMAGE_VOLUME_MAP.to_string(), map));
    manifest.objects = contents.iter().map(|(p, b)| object(p, b)).collect();
    let refused = install(&library, &write(&manifest, &contents));
    assert!(
        matches!(refused, Err(LibraryError::Corrupt(_))),
        "{refused:?}"
    );
    assert!(library.packs().unwrap().is_empty());
    let articles = root.join("articles");
    assert!(!articles.exists() || files_in(&articles).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

/// A volume whose header no longer verifies under the keyring is reported
/// as failed verification, not as missing or absent, and the article pack's
/// own text and trust are untouched (REM-014).
#[test]
fn a_volume_that_no_longer_verifies_is_reported_as_failed_verification() {
    const LINEAGE: &str = "enwiki/images/biology/01";
    let root = temp_root("availability-untrusted-volume");
    let (good, _) = official_biology(&[SECRET]);
    let images = [("image/png", png(30, 3))];
    let (articles, volume) = {
        let library = open(&root);
        let volume = install(&library, &official_volume(LINEAGE, 1, &images)).unwrap();
        let articles = install(&library, &good).unwrap().digest;
        assert_eq!(
            statuses(&library, &articles),
            vec![(LINEAGE.to_string(), VolumeStatus::Present)]
        );
        (articles, volume.digest)
    };
    // The same volume, signed by a key the keyring does not hold.
    let (mut manifest, contents) = volume_parts(LINEAGE, 1, &images);
    manifest.origin = official();
    let mut forged = Vec::new();
    write_pack(
        &mut forged,
        &manifest,
        &[sign(&manifest, &[9; 32]).unwrap()],
        |object, writer| {
            writer.write_all(&contents.iter().find(|(p, _)| *p == object.path).unwrap().1)
        },
    )
    .unwrap();
    std::fs::write(root.join("images").join(format!("{volume}.wpack")), forged).unwrap();
    let library = open(&root);
    assert_eq!(
        library.pack(&volume).unwrap().unwrap().state,
        super::super::PackState::Untrusted
    );
    assert_eq!(
        statuses(&library, &articles),
        vec![(LINEAGE.to_string(), VolumeStatus::FailedVerification)]
    );
    let pack = library.pack(&articles).unwrap().unwrap();
    assert_eq!(pack.state, super::super::PackState::Ready);
    assert_eq!(pack.trust, InstalledTrust::VerifiedPublisher);
    let _ = std::fs::remove_dir_all(&root);
}
